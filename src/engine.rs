//! The experiments. Each one builds a variant of the change in a scratch copy,
//! runs the tests and records whether they noticed.

use crate::change::{self, Change};
use crate::classify::{self, Kind};
use crate::diff;
use crate::focus;
use crate::git::Repo;
use crate::mutate;
use crate::report::{self, Mark, Report, Status, Unit, Verdict, Weak};
use crate::runner::{self, Outcome};
use crate::sandbox::{Sandbox, TempDir};
use crate::scan::{self, Severity};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Options {
    pub dir: PathBuf,
    pub base: Option<String>,
    pub command: Vec<String>,
    pub build: Option<String>,
    pub setup: Option<String>,
    pub links: Vec<String>,
    pub test_globs: Vec<String>,
    /// `None` picks a number and falls back to one if the tests clash.
    pub jobs: Option<usize>,
    pub timeout: Option<Duration>,
    /// Stop probing after this long. `None` means no limit.
    pub budget: Option<Duration>,
    pub fast: bool,
    pub allow_behaviour_change: bool,
    pub scan_only: bool,
    pub quiet: bool,
    /// On a clean default branch, verify the last commit.
    pub last_commit: bool,
}

/// Content that is not valid code in any language we know of.
const CANARY: &[u8] = b")]}>verprax-canary<{[( @@@ \"\"\" ''' */ ``` \n";

/// From this many changed blocks, a slow suite first tries the file as a whole.
const SHORTCUT_BLOCKS: usize = 6;

/// Enough to cover a large change without letting one run forever.
const MOST_PLANTED_BUGS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Pass,
    Fail,
    BuildFail,
}

/// What happened when the old tests met the new code.
struct Goalposts {
    run: Run,
    flaky: bool,
    nothing_ran: bool,
    passed_before: bool,
    output: String,
}

/// Which units are applied, plus files replaced outright.
struct Variant<'a> {
    applied: &'a dyn Fn(usize, usize) -> bool,
    replace: Vec<(usize, &'a [u8])>,
}

impl<'a> Variant<'a> {
    fn of(applied: &'a dyn Fn(usize, usize) -> bool) -> Self {
        Self {
            applied,
            replace: Vec::new(),
        }
    }
}

struct Lab<'a> {
    changes: &'a [Change],
    command: Vec<String>,
    /// The relevant tests only, run first when the runner allows it.
    first: Option<Vec<String>>,
    build: Option<Vec<String>>,
    timeout: Duration,
    runs: AtomicUsize,
    /// Probes share the machine; a confirmation gets it to itself.
    gate: RwLock<()>,
}

impl Lab<'_> {
    /// Builds a variant. Returns `false` when it cannot exist on disk, such as a
    /// file together with a folder of the same name.
    fn materialize(&self, sandbox: &Sandbox, v: &Variant) -> Result<bool, String> {
        sandbox.reset()?;
        let mut files = Vec::new();
        for (c, change) in self.changes.iter().enumerate() {
            let replaced = v.replace.iter().find(|(target, _)| *target == c);
            let (content, mode) = match replaced {
                Some((_, bytes)) => (Some(bytes.to_vec()), change.entry.new_mode.as_str()),
                None => change.content(|u| (v.applied)(c, u)),
            };
            files.push((change.path(), content, mode));
        }
        let present: HashSet<&str> = files
            .iter()
            .filter(|(_, content, _)| content.is_some())
            .map(|(path, _, _)| *path)
            .collect();
        let clash = present
            .iter()
            .any(|p| p.match_indices('/').any(|(i, _)| present.contains(&p[..i])));
        if clash {
            return Ok(false);
        }
        // Removals first, so that a path can change between file and directory.
        files.sort_by_key(|(_, content, _)| content.is_some());
        for (path, content, mode) in files {
            sandbox.write(path, content.as_deref(), mode)?;
        }
        Ok(true)
    }

    fn execute(&self, sandbox: &Sandbox, argv: &[String]) -> Result<Outcome, String> {
        self.runs.fetch_add(1, Ordering::Relaxed);
        runner::run(argv, sandbox, self.timeout)
    }

    /// Builds (when we know how) and tests the current content of the sandbox.
    fn test(&self, sandbox: &Sandbox, command: &[String]) -> Result<(Run, Outcome), String> {
        if let Some(build) = &self.build {
            let built = runner::run(build, sandbox, self.timeout)?;
            if !built.passed && !built.timed_out {
                return Ok((Run::BuildFail, built));
            }
        }
        let outcome = match self.execute(sandbox, command) {
            // A runner script inside the project can stop being runnable in a
            // variant. That is a failing run, not an error.
            Err(e) if command[0].contains('/') => Outcome::failed(e),
            other => other?,
        };
        let run = if outcome.passed { Run::Pass } else { Run::Fail };
        Ok((run, outcome))
    }

    fn probe_with(
        &self,
        sandbox: &Sandbox,
        v: &Variant,
        command: &[String],
    ) -> Result<(Run, Outcome), String> {
        if !self.materialize(sandbox, v)? {
            return Ok((Run::BuildFail, Outcome::failed(String::new())));
        }
        self.test(sandbox, command)
    }

    /// The relevant tests first; the whole command only if they see nothing.
    fn quickest(&self, sandbox: &Sandbox, v: &Variant) -> Result<(Run, Outcome), String> {
        if let Some(narrow) = &self.first {
            let result = self.probe_with(sandbox, v, narrow)?;
            if result.0 != Run::Pass {
                return Ok(result);
            }
        }
        self.probe_with(sandbox, v, &self.command)
    }

    fn probe(&self, sandbox: &Sandbox, v: &Variant) -> Result<(Run, Outcome), String> {
        let _shared = self.gate.read().map_err(|_| "a worker panicked")?;
        self.quickest(sandbox, v)
    }

    /// Repeats a failure with nothing else running, so that neither a flaky test
    /// nor a clash between parallel runs can pass for proof.
    fn fails_again(&self, sandbox: &Sandbox, v: &Variant) -> Result<bool, String> {
        let _alone = self.gate.write().map_err(|_| "a worker panicked")?;
        Ok(self.quickest(sandbox, v)?.0 != Run::Pass)
    }
}

/// Runs `f` over `items`, one worker per sandbox, keeping the input order.
fn parallel<T: Sync, R: Send>(
    sandboxes: &[Sandbox],
    items: &[T],
    f: impl Fn(&Sandbox, &T) -> Result<R, String> + Sync,
) -> Result<Vec<R>, String> {
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(usize, Result<R, String>)>> = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for sandbox in sandboxes {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(i) else { break };
                    let result = f(sandbox, item);
                    let failed = result.is_err();
                    if let Ok(mut d) = done.lock() {
                        d.push((i, result));
                    }
                    if failed {
                        break;
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().map_err(|_| "a worker panicked")?;
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

/// Picks what to compare against: uncommitted work, else the branch's own commits.
fn resolve_base(
    repo: &Repo,
    explicit: Option<&str>,
    head: &str,
    last_commit: bool,
) -> Result<(String, String), String> {
    if let Some(rev) = explicit {
        let mut commit = repo
            .commit(rev)
            .ok_or_else(|| format!("unknown revision: {rev}"))?;
        // Like a pull request: compare with where this branch left `rev`.
        if let Some(fork) = repo
            .commit("HEAD")
            .and_then(|current| repo.merge_base(&commit, &current))
        {
            commit = fork;
        }
        return Ok((repo.tree_of(&commit)?, rev.to_string()));
    }
    let Some(current) = repo.commit("HEAD") else {
        return Ok((repo.empty_tree()?, "empty tree".to_string()));
    };
    let current_tree = repo.tree_of(&current)?;
    if current_tree != head {
        return Ok((current_tree, "HEAD".to_string()));
    }
    for name in [
        "origin/HEAD",
        "origin/main",
        "origin/master",
        "main",
        "master",
    ] {
        if let Some(base) = repo
            .commit(name)
            .and_then(|c| repo.merge_base(&c, &current))
            && base != current
        {
            return Ok((repo.tree_of(&base)?, format!("merge-base with {name}")));
        }
    }
    match repo.commit("HEAD~1").filter(|_| last_commit) {
        Some(previous) => Ok((repo.tree_of(&previous)?, "HEAD~1".to_string())),
        None => Ok((current_tree, "HEAD".to_string())),
    }
}

/// Test runners for which we know how to compile the source without the tests.
/// Compiling the tests too would report every function a test calls as merely
/// "needed to build".
fn detect_build(command: &[String]) -> Option<Vec<String>> {
    let program = command.first()?.as_str();
    let sub = command.get(1)?.as_str();
    match (program, sub) {
        ("cargo", "test" | "t") => {
            let mut build = vec!["cargo".to_string(), "build".to_string()];
            let mut args = command[2..].iter().take_while(|a| *a != "--");
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--workspace"
                    | "--offline"
                    | "--locked"
                    | "--frozen"
                    | "--release"
                    | "--all-features"
                    | "--no-default-features" => build.push(arg.clone()),
                    "-p" | "--package" | "--features" | "-F" | "--manifest-path" => {
                        build.push(arg.clone());
                        build.extend(args.next().cloned());
                    }
                    _ => {}
                }
            }
            Some(build)
        }
        ("go", "test") => Some(["go", "build", "./..."].map(String::from).to_vec()),
        _ => None,
    }
}

fn relative(repo: &Repo, argument: &str) -> Option<String> {
    let joined = repo.prefix.join(argument.trim_start_matches("./"));
    Some(joined.to_str()?.replace('\\', "/"))
}

/// The script that runs the tests, when the command names one inside the
/// repository. It belongs to the tests, not to the code they check.
fn runner_script(repo: &Repo, command: &[String]) -> Option<String> {
    let program = command.first()?;
    let script = if program.contains('/') {
        program
    } else if ["sh", "bash", "zsh"].contains(&program.as_str()) {
        command.get(1).filter(|a| !a.starts_with('-'))?
    } else {
        return None;
    };
    let path = relative(repo, script)?;
    repo.root.join(&path).is_file().then_some(path)
}

/// The command for a variant without the new test files: each one it names is
/// swapped for its folder, so that the older tests there still run.
fn without_new_tests(repo: &Repo, command: &[String], changes: &[Change]) -> Vec<String> {
    let added: HashSet<&str> = changes
        .iter()
        .filter(|c| c.entry.added() && c.kinds.iter().all(|k| *k == Kind::Test))
        .map(Change::path)
        .collect();
    let mut out: Vec<String> = Vec::new();
    for (i, argument) in command.iter().enumerate() {
        let file = argument.split("::").next().unwrap_or(argument);
        let new = i > 0 && relative(repo, file).is_some_and(|p| added.contains(p.as_str()));
        if !new {
            out.push(argument.clone());
        } else if let Some((folder, _)) = file.rsplit_once('/')
            && !out.iter().any(|a| a == folder)
        {
            out.push(folder.to_string());
        }
    }
    out
}

/// pytest's "nothing could be run", which says nothing about the code.
fn could_not_run(command: &[String], outcome: &Outcome) -> bool {
    command.iter().any(|a| a.contains("pytest")) && matches!(outcome.code, Some(4 | 5))
}

/// Test files that were changed, or that mention a changed file by name.
fn relevant_tests(
    repo: &Repo,
    head: &str,
    changes: &[Change],
    test_globs: &[String],
) -> Vec<String> {
    let is_test = |path: &str| classify::classify(path, test_globs) == Kind::Test;
    let mut found: Vec<String> = changes
        .iter()
        .filter(|c| !c.entry.deleted() && is_test(c.path()))
        .map(|c| c.path().to_string())
        .collect();
    for change in changes.iter().filter(|c| c.kinds.contains(&Kind::Source)) {
        let name = change.path().rsplit('/').next().unwrap_or_default();
        let stem = name.split('.').next().unwrap_or_default();
        // Names like `__init__` or `index` point nowhere in particular.
        if stem.len() > 2 && !["__init__", "index", "main", "mod", "lib", "app"].contains(&stem) {
            found.extend(
                repo.files_containing(head, stem)
                    .into_iter()
                    .filter(|p| is_test(p) && !classify::is_harness(p)),
            );
        }
    }
    found.sort();
    found.dedup();
    found.truncate(40);
    // Relative to where the command runs.
    let prefix = repo.prefix.to_string_lossy().replace('\\', "/");
    found
        .iter()
        .filter_map(|p| p.strip_prefix(prefix.as_str()).map(String::from))
        .collect()
}

fn source_units(changes: &[Change]) -> Vec<(usize, usize)> {
    changes
        .iter()
        .enumerate()
        .flat_map(|(c, ch)| {
            ch.kinds
                .iter()
                .enumerate()
                .filter(|(_, k)| **k == Kind::Source)
                .map(move |(u, _)| (c, u))
        })
        .collect()
}

fn text_lines(bytes: &[u8], first: usize, count: usize) -> Vec<String> {
    diff::lines(bytes)
        .iter()
        .skip(first)
        .take(count.min(200))
        .map(|l| {
            String::from_utf8_lossy(l)
                .trim_end_matches(['\n', '\r'])
                .to_string()
        })
        .collect()
}

/// Describes a unit and settles the cases that need no test run.
fn describe(change: &Change, u: usize) -> Unit {
    let mut unit = Unit {
        path: change.path().to_string(),
        label: "whole file".into(),
        status: Status::NotChecked,
        note: String::new(),
        start: 0,
        added: Vec::new(),
        removed: Vec::new(),
    };
    let Some(h) = change.hunks.get(u) else {
        if change.old == change.new || (change.old.is_empty() && change.new.trim_ascii().is_empty())
        {
            unit.status = Status::Skipped;
            unit.note = "empty file or mode change".into();
        }
        return unit;
    };
    unit.label = h.label();
    unit.start = h.new_start;
    unit.added = text_lines(&change.new, h.new_index(), h.new_len);
    unit.removed = text_lines(&change.old, h.old_index(), h.old_len);
    let lang = mutate::lang_of(change.path());
    let blank = |bytes: &[u8], first: usize, count: usize| {
        count == 0 || mutate::only_comments(bytes, &mutate::tokenize(bytes, lang), first, count)
    };
    if blank(&change.new, h.new_index(), h.new_len) && blank(&change.old, h.old_index(), h.old_len)
    {
        unit.status = Status::Skipped;
        unit.note = "comments or blank lines".into();
    }
    unit
}

/// Progress on stderr, with the time budget.
struct Progress {
    quiet: bool,
    deadline: Option<Instant>,
}

impl Progress {
    fn say(&self, message: &str) {
        if !self.quiet {
            eprintln!("  · {}", report::clean(message));
        }
    }

    fn out_of_time(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }
}

fn automatic_jobs() -> usize {
    std::thread::available_parallelism().map_or(1, |n| (n.get() / 2).clamp(1, 4))
}

/// A scratch copy with `--setup` already run in it.
fn prepare(
    repo: &Repo,
    head: &str,
    options: &Options,
    automatic: &[String],
    ignored: &[String],
    timeout: Duration,
) -> Result<Sandbox, String> {
    let sandbox = Sandbox::create(repo, head, &options.links, automatic)?;
    sandbox.adopt(&repo.root, ignored)?;
    if let Some(setup) = &options.setup {
        let out = runner::run(&runner::shell(setup), &sandbox, timeout)?;
        if !out.passed {
            return Err(format!("--setup failed:\n{}", out.tail));
        }
        sandbox.commit_all()?;
    }
    Ok(sandbox)
}

/// Destroys changed files and returns those whose destruction nothing notices.
/// Files of one kind are first destroyed together, which settles a whole group
/// of untested files with one run.
fn control(
    lab: &Lab,
    sandboxes: &[Sandbox],
    targets: &[usize],
    progress: &Progress,
) -> Result<Vec<usize>, String> {
    let all = |_: usize, _: usize| true;
    let destroy = |sandbox: &Sandbox, files: &[usize]| -> Result<bool, String> {
        let variant = Variant {
            applied: &all,
            replace: files.iter().map(|&c| (c, CANARY)).collect(),
        };
        Ok(lab.probe(sandbox, &variant)?.0 == Run::Pass)
    };
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &c in targets {
        groups
            .entry(classify::extension(lab.changes[c].path()))
            .or_default()
            .push(c);
    }
    progress.say(&format!(
        "control: breaking {} changed file(s) on purpose",
        targets.len()
    ));
    let mut blind = Vec::new();
    let mut single = Vec::new();
    for files in groups.into_values() {
        if files.len() > 2 && destroy(&sandboxes[0], &files)? {
            blind.extend(files);
        } else {
            single.extend(files);
        }
    }
    let unnoticed = parallel(sandboxes, &single, |sandbox, &c| destroy(sandbox, &[c]))?;
    blind.extend(
        single
            .iter()
            .zip(unnoticed)
            .filter(|(_, passed)| *passed)
            .map(|(&c, _)| c),
    );
    blind.sort_unstable();
    Ok(blind)
}

/// Where the stop hook remembers what it accepted, and the state being judged.
pub fn fingerprint(options: &Options) -> Result<(PathBuf, String), String> {
    let repo = Repo::discover(&options.dir)?;
    let scratch = TempDir::new()?;
    let head = repo.snapshot(&scratch.0)?;
    let (base, _) = resolve_base(&repo, options.base.as_deref(), &head, options.last_commit)?;
    let state = format!(
        "{}\n{head}\n{base}\n{:?}\n",
        env!("CARGO_PKG_VERSION"),
        options.command
    );
    Ok((repo.git_path("verprax-accepted")?, state))
}

pub fn prove(options: &Options) -> Result<Report, String> {
    let started = Instant::now();
    let repo = Repo::discover(&options.dir)?;
    let scratch = TempDir::new()?;
    let head = repo.snapshot(&scratch.0)?;
    let (base, base_label) =
        resolve_base(&repo, options.base.as_deref(), &head, options.last_commit)?;
    let mut test_globs = options.test_globs.clone();
    test_globs.extend(runner_script(&repo, &options.command));
    let changes = change::load(&repo, &base, &head, &test_globs)?;

    let mut report = Report::new(base_label, options.command.clone());
    report.files = changes.len();
    report.signals = scan::scan(&repo, &head, &changes);

    let sources = source_units(&changes);
    let has_tests = changes.iter().any(|c| c.kinds.contains(&Kind::Test));
    report.units = sources
        .iter()
        .map(|&(c, u)| {
            let mut unit = describe(&changes[c], u);
            if changes[c].entry.deleted() && scan::moved_elsewhere(&changes[c], &changes) {
                unit.status = Status::Skipped;
                unit.note = "moved to another file".into();
            }
            unit
        })
        .collect();
    let needs_runs = has_tests || report.units.iter().any(|u| u.status != Status::Skipped);

    if options.scan_only || changes.is_empty() || !needs_runs {
        report.verdict = if report.signals.iter().any(|s| s.severity == Severity::High) {
            Verdict::Suspect
        } else if options.scan_only && !sources.is_empty() {
            Verdict::Scanned
        } else {
            Verdict::Nothing
        };
        report.seconds = started.elapsed().as_secs_f64();
        return Ok(report);
    }
    if options.command.is_empty() {
        return Err("no test command given; use: verprax -- <command>".into());
    }

    let mut progress = Progress {
        quiet: options.quiet,
        deadline: None,
    };
    let mut automatic = repo.ignored_dependency_dirs();
    automatic.retain(|d| !options.links.contains(d));

    let mut lab = Lab {
        changes: &changes,
        command: options.command.clone(),
        first: None,
        build: options
            .build
            .as_deref()
            .map(runner::shell)
            .or_else(|| detect_build(&options.command)),
        timeout: options.timeout.unwrap_or(Duration::from_secs(1800)),
        runs: AtomicUsize::new(0),
        gate: RwLock::new(()),
    };
    let all = |_: usize, _: usize| true;

    // Experiment 1: the change as written must pass, and pass again.
    let mut ignored: Vec<String> = Vec::new();
    let mut sandboxes = vec![prepare(
        &repo,
        &head,
        options,
        &automatic,
        &ignored,
        lab.timeout,
    )?];
    progress.say("running your tests on the change as written");
    lab.materialize(&sandboxes[0], &Variant::of(&all))?;
    let mut baseline = lab.execute(&sandboxes[0], &lab.command)?;
    if !baseline.passed && !baseline.timed_out {
        // The tests may rely on files git ignores, such as a local `.env`.
        let wanted = repo.ignored_extras();
        let copied = sandboxes[0].adopt(&repo.root, &wanted)?;
        if !copied.is_empty() {
            progress.say("retrying with copies of your git-ignored files");
            lab.materialize(&sandboxes[0], &Variant::of(&all))?;
            let retry = lab.execute(&sandboxes[0], &lab.command)?;
            if retry.passed {
                report.notes.push(format!(
                    "The tests need files that git ignores, so copies were used: {}",
                    copied.join(", ")
                ));
                ignored = copied;
                baseline = retry;
            }
        }
    }
    if !baseline.passed {
        report.experiment(
            "baseline",
            Mark::Bad,
            if baseline.timed_out {
                "the tests timed out on your change"
            } else {
                "the tests FAIL on your change as written"
            },
        );
        report.failure_output = Some(baseline.tail);
        report.verdict = Verdict::Broken;
        return finish(report, &lab, started);
    }
    let flaky = |report: &mut Report, tail: String| {
        report.experiment(
            "baseline",
            Mark::Bad,
            "flaky: the same code passed once and failed once, so no result can be trusted",
        );
        report.failure_output = Some(tail);
        report.verdict = Verdict::Inconclusive;
    };
    if let Some(build) = lab.build.clone() {
        lab.materialize(&sandboxes[0], &Variant::of(&all))?;
        let built = runner::run(&build, &sandboxes[0], lab.timeout)?;
        if !built.passed {
            if options.build.is_some() {
                report.experiment("baseline", Mark::Bad, "--build fails on your change");
                report.failure_output = Some(built.tail);
                report.verdict = Verdict::Broken;
                return finish(report, &lab, started);
            }
            lab.build = None;
        }
    }
    // Probes may stop at the first failure and try the relevant tests first.
    lab.command = focus::fail_fast(&options.command);
    let cwd = sandboxes[0].cwd.clone();
    let tests = relevant_tests(&repo, &head, &changes, &test_globs);
    if let Some(narrow) = focus::narrow(&lab.command, &cwd, &tests) {
        lab.materialize(&sandboxes[0], &Variant::of(&all))?;
        if lab.execute(&sandboxes[0], &narrow)?.passed {
            lab.first = Some(narrow);
        }
    }
    report.experiment(
        "baseline",
        Mark::Good,
        &format!(
            "your tests pass on the change ({:.1}s)",
            baseline.duration.as_secs_f64()
        ),
    );
    if options.timeout.is_none() {
        lab.timeout =
            (baseline.duration * 4 + Duration::from_secs(30)).max(Duration::from_secs(60));
    }

    // Run experiments side by side, if the tests can stand it. The first round
    // on every copy is also the repeat that exposes flaky tests.
    // Extra copies cost setup time, which only a slow suite earns back.
    let jobs = options
        .jobs
        .unwrap_or_else(|| {
            if baseline.duration < Duration::from_secs(1) {
                1
            } else {
                automatic_jobs()
            }
        })
        .clamp(1, 32);
    let more: Vec<Result<Sandbox, String>> = std::thread::scope(|scope| {
        let workers: Vec<_> = (1..jobs)
            .map(|_| {
                scope.spawn(|| prepare(&repo, &head, options, &automatic, &ignored, lab.timeout))
            })
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().unwrap_or_else(|_| Err("a worker panicked".into())))
            .collect()
    });
    for sandbox in more {
        sandboxes.push(sandbox?);
    }
    if sandboxes.len() > 1 || !options.fast {
        let copies: Vec<usize> = (0..sandboxes.len()).collect();
        let together = parallel(&sandboxes, &copies, |sandbox, _| {
            lab.materialize(sandbox, &Variant::of(&all))?;
            lab.execute(sandbox, &options.command)
        })?;
        if let Some(failed) = together.into_iter().find(|o| !o.passed) {
            lab.materialize(&sandboxes[0], &Variant::of(&all))?;
            let alone = lab.execute(&sandboxes[0], &options.command)?;
            if sandboxes.len() == 1 || !alone.passed {
                flaky(&mut report, failed.tail);
                return finish(report, &lab, started);
            }
            report.notes.push(
                "Your tests clash when run side by side, so experiments ran one at a time.".into(),
            );
            sandboxes.truncate(1);
        }
    }
    let jobs = sandboxes.len();
    progress.deadline = options.budget.map(|b| started + b);
    let first = &sandboxes[0];

    // Experiment 2, the control: destroy each changed file and expect a failure.
    let targets: Vec<usize> = (0..changes.len())
        .filter(|&c| {
            !changes[c].entry.deleted()
                && !changes[c].is_binary()
                && sources
                    .iter()
                    .zip(&report.units)
                    .any(|(&(uc, _), unit)| uc == c && unit.status != Status::Skipped)
        })
        .collect();
    let blind = control(&lab, &sandboxes, &targets, &progress)?;
    let code: Vec<usize> = targets
        .iter()
        .copied()
        .filter(|&c| !classify::is_markup(changes[c].path()))
        .collect();
    if !code.is_empty() && code.iter().all(|c| blind.contains(c)) {
        // Are the files untested, or is the command not running this copy at all?
        lab.materialize(first, &Variant::of(&all))?;
        for (mode, _, path) in repo.tree_entries(&head)? {
            if mode.starts_with("100") && classify::classify(&path, &test_globs) == Kind::Source {
                first.write(&path, Some(CANARY), &mode)?;
            }
        }
        if lab.test(first, &lab.command)?.0 == Run::Pass {
            report.experiment(
                "control",
                Mark::Bad,
                "the tests still pass with EVERY source file destroyed: the command does not use this code",
            );
            report.hint = Some(
                "Check that the command tests this repository, not an installed copy, a cached \
                 result or a container built earlier. Use --setup to install into the scratch copy."
                    .into(),
            );
            report.verdict = Verdict::Inconclusive;
            return finish(report, &lab, started);
        }
    }
    let untested: Vec<&str> = blind
        .iter()
        .map(|&c| changes[c].path())
        .filter(|p| !classify::is_markup(p))
        .collect();
    if untested.is_empty() {
        if !targets.is_empty() {
            report.experiment(
                "control",
                Mark::Good,
                "breaking a changed file makes the tests fail, so they can see your code",
            );
        }
    } else {
        report.experiment(
            "control",
            Mark::Bad,
            &format!(
                "no test notices when {} of {} changed file(s) are destroyed",
                untested.len(),
                code.len()
            ),
        );
    }

    // Experiments 3 and 4 cross old and new: the new tests against the old
    // code, and the new code against the old tests.
    let adds_code = report.units.iter().any(|u| {
        u.status != Status::Skipped && !u.added.is_empty() && !classify::is_markup(&u.path)
    });
    let old_command = without_new_tests(&repo, &lab.command, &changes);
    let theater = |sandbox: &Sandbox| -> Result<Option<Run>, String> {
        if !(has_tests && adds_code) {
            return Ok(None);
        }
        let only_tests = |c: usize, u: usize| changes[c].kinds[u] != Kind::Source;
        Ok(Some(lab.probe(sandbox, &Variant::of(&only_tests))?.0))
    };
    let goalposts = |sandbox: &Sandbox| -> Result<Option<Goalposts>, String> {
        if !has_tests {
            return Ok(None);
        }
        let only_code = |c: usize, u: usize| changes[c].kinds[u] != Kind::Test;
        let variant = Variant::of(&only_code);
        let (mut run, outcome) = lab.probe_with(sandbox, &variant, &old_command)?;
        let mut flaky = false;
        if run == Run::Fail
            && !options.fast
            && lab.probe_with(sandbox, &variant, &old_command)?.0 == Run::Pass
        {
            run = Run::Pass;
            flaky = true;
        }
        let nothing_ran = could_not_run(&old_command, &outcome);
        let passed_before = run != Run::Pass && !nothing_ran && {
            let none = |_: usize, _: usize| false;
            lab.probe_with(sandbox, &Variant::of(&none), &old_command)?
                .0
                == Run::Pass
        };
        Ok(Some(Goalposts {
            run,
            flaky,
            nothing_ran,
            passed_before,
            output: outcome.tail,
        }))
    };
    if has_tests {
        progress.say("old code with new tests, new code with old tests");
    }
    let (crossed, held) = if sandboxes.len() > 1 {
        std::thread::scope(|scope| {
            let other = scope.spawn(|| theater(&sandboxes[1]));
            let held = goalposts(&sandboxes[0]);
            (
                other
                    .join()
                    .unwrap_or_else(|_| Err("a worker panicked".into())),
                held,
            )
        })
    } else {
        (theater(first), goalposts(first))
    };
    match crossed? {
        Some(Run::Pass) => {
            report.theater = true;
            report.experiment(
                "old code, new tests",
                Mark::Warn,
                "PASS: your new or edited tests do not need your change",
            );
        }
        Some(Run::Fail) => report.experiment(
            "old code, new tests",
            Mark::Good,
            "fail: the tests detect what you changed",
        ),
        Some(Run::BuildFail) => report.experiment(
            "old code, new tests",
            Mark::Info,
            "does not build without the change (weaker evidence than a failing assertion)",
        ),
        None if adds_code => report.experiment(
            "new tests",
            Mark::Info,
            "this change adds or edits no tests",
        ),
        None => {}
    }
    if let Some(g) = held? {
        const NAME: &str = "new code, old tests";
        if g.flaky {
            report.experiment(
                "flaky",
                Mark::Warn,
                "the old tests failed once and then passed",
            );
        }
        // Did the edit remove or rewrite anything the old tests said?
        let rewritten = changes.iter().any(|ch| {
            ch.kinds.iter().enumerate().any(|(u, k)| {
                *k == Kind::Test
                    && (ch.entry.deleted() || ch.hunks.get(u).is_none_or(|h| h.old_len > 0))
                    && !ch.entry.added()
            })
        });
        if g.nothing_ran {
            report.experiment(
                NAME,
                Mark::Info,
                "skipped: your command found no older tests to run",
            );
        } else if g.run == Run::Pass {
            report.experiment(NAME, Mark::Good, "pass: existing behaviour is intact");
        } else if options.allow_behaviour_change {
            report.experiment(
                NAME,
                Mark::Info,
                "fail: expected, you allowed the behaviour change",
            );
        } else if g.passed_before || rewritten {
            report.behaviour_changed = true;
            let detail = if g.passed_before {
                "FAIL: behaviour changed and the tests were edited to match; confirm that is intended"
            } else {
                "FAIL: the old tests still fail on your code; they pass only because they were edited"
            };
            report.experiment(NAME, Mark::Bad, detail);
            report.failure_output = Some(g.output);
        } else {
            report.experiment(
                NAME,
                Mark::Info,
                "skipped: the old tests already failed on the old code",
            );
        }
    }

    // Experiment 5: withhold each block of the change on its own. A markup file
    // is withheld as a whole, since its blocks rarely mean anything alone.
    let mut queue: Vec<Vec<usize>> = Vec::new();
    for (i, &(c, _)) in sources.iter().enumerate() {
        let unit = &mut report.units[i];
        if unit.status == Status::Skipped {
            continue;
        }
        if blind.contains(&c) {
            (unit.status, unit.note) = if classify::is_markup(&unit.path) {
                (Status::Skipped, "no test reads this markup".into())
            } else {
                (Status::Untested, "no test reaches this file".into())
            };
            continue;
        }
        match queue.last_mut() {
            Some(last) if classify::is_markup(&unit.path) && sources[last[0]].0 == c => {
                last.push(i)
            }
            _ => queue.push(vec![i]),
        }
    }
    // With a slow suite and a heavily changed file, try its whole change first:
    // if the tests pass without it, one run settles all of its blocks. Otherwise
    // blocks are taken one by one, which also tells planted bugs where to go.
    let slow = baseline.duration > Duration::from_secs(5);
    let mut by_file: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for blocks in &queue {
        by_file
            .entry(sources[blocks[0]].0)
            .or_default()
            .extend(blocks);
    }
    let large: Vec<(usize, Vec<usize>)> = by_file
        .into_iter()
        .filter(|(_, blocks)| slow && blocks.len() >= SHORTCUT_BLOCKS)
        .collect();
    let unneeded = parallel(&sandboxes, &large, |sandbox, (file, _)| {
        if progress.out_of_time() {
            return Ok(false);
        }
        let without = |c: usize, u: usize| c != *file || changes[c].kinds[u] != Kind::Source;
        Ok(lab.probe(sandbox, &Variant::of(&without))?.0 == Run::Pass)
    })?;
    for ((file, blocks), passed) in large.iter().zip(unneeded) {
        if !passed {
            continue;
        }
        queue.retain(|probe| sources[probe[0]].0 != *file);
        for &i in blocks {
            let unit = &mut report.units[i];
            (unit.status, unit.note) = if classify::is_markup(&unit.path) {
                (
                    Status::Skipped,
                    "markup or style the tests do not check".into(),
                )
            } else if unit.added.is_empty() {
                (
                    Status::Removal,
                    "removed code: no test notices if it comes back".into(),
                )
            } else {
                (Status::Unproven, report::WHOLE_FILE.into())
            };
        }
    }

    // Largest first, so that a time budget is spent where it matters.
    queue.sort_by_key(|blocks| {
        std::cmp::Reverse(
            blocks
                .iter()
                .map(|&i| report.units[i].added.len())
                .sum::<usize>(),
        )
    });
    let total = queue.len();
    if baseline.duration > Duration::from_secs(10) && total > 0 {
        progress.say(&format!(
            "{total} block(s) to prove, {jobs} at a time; a full test run takes {:.0}s",
            baseline.duration.as_secs_f64()
        ));
    }
    let counter = AtomicUsize::new(0);
    let results = parallel(&sandboxes, &queue, |sandbox, blocks| {
        if progress.out_of_time() {
            return Ok(None);
        }
        let withheld: Vec<(usize, usize)> = blocks.iter().map(|&i| sources[i]).collect();
        let without = |c: usize, u: usize| !withheld.contains(&(c, u));
        let variant = Variant::of(&without);
        let (mut run, outcome) = lab.probe(sandbox, &variant)?;
        let mut flaky = false;
        if run == Run::Fail
            && !options.fast
            && !outcome.timed_out
            && !lab.fails_again(sandbox, &variant)?
        {
            run = Run::Pass;
            // Side by side, one failure can be a clash between runs. It is only
            // the test's fault if it also fails some of the time when alone.
            flaky = jobs == 1 || lab.fails_again(sandbox, &variant)?;
        }
        let n = counter.fetch_add(1, Ordering::Relaxed) + 1;
        progress.say(&format!(
            "[{n}/{total}] without {} {}: {}",
            changes[withheld[0].0].path(),
            report.units[blocks[0]].label,
            match run {
                Run::Pass => "tests still pass",
                Run::Fail => "tests fail",
                Run::BuildFail => "does not build",
            }
        ));
        Ok(Some((run, flaky, outcome.timed_out)))
    })?;
    let mut unchecked_blocks = 0;
    for (blocks, result) in queue.iter().zip(results) {
        for &i in blocks {
            let unit = &mut report.units[i];
            let Some((run, flaky, timed_out)) = result else {
                unit.note = report::OUT_OF_TIME.into();
                unchecked_blocks += 1;
                continue;
            };
            (unit.status, unit.note) = match run {
                _ if flaky => (Status::Flaky, "failed once, then passed: flaky test".into()),
                Run::Fail if timed_out => (Status::Proven, "tests hang without it".into()),
                Run::Fail => (Status::Proven, "tests fail without it".into()),
                Run::BuildFail => (
                    Status::Structural,
                    "needed to build; says nothing about behaviour".into(),
                ),
                Run::Pass if classify::is_markup(&unit.path) => (
                    Status::Skipped,
                    "markup or style the tests do not check".into(),
                ),
                Run::Pass if unit.added.is_empty() => (
                    Status::Removal,
                    "removed code: no test notices if it comes back".into(),
                ),
                Run::Pass => (Status::Unproven, "tests still pass without it".into()),
            };
        }
    }

    // Experiment 6: plant small bugs. A test that merely runs a block, or a
    // compiler that merely needs it, says nothing about what the block does.
    let mut skipped_bugs = 0;
    if !options.fast {
        let mut beyond_limit = 0;
        let mut per_unit = Vec::new();
        for (i, &(c, u)) in sources.iter().enumerate() {
            let change = &changes[c];
            if !matches!(report.units[i].status, Status::Proven | Status::Structural)
                || !mutate::can_mutate(change.path())
            {
                continue;
            }
            let Some(h) = change.hunks.get(u) else {
                continue;
            };
            let tokens = mutate::tokenize(&change.new, mutate::lang_of(change.path()));
            let found = mutate::mutants(
                change.path(),
                &change.new,
                &tokens,
                h.new_index(),
                h.new_len,
            );
            per_unit.push((i, found.into_iter()));
        }
        // Take turns between blocks so one large block cannot use up the budget.
        let mut mutants = Vec::new();
        let mut more = true;
        while more {
            more = false;
            for (i, iter) in &mut per_unit {
                if let Some(m) = iter.next() {
                    mutants.push((*i, m));
                    more = true;
                }
            }
        }
        beyond_limit += mutants.len().saturating_sub(MOST_PLANTED_BUGS);
        mutants.truncate(MOST_PLANTED_BUGS);
        if beyond_limit > 0 {
            report.notes.push(format!(
                "A sample of {MOST_PLANTED_BUGS} bugs was planted; {beyond_limit} more were possible."
            ));
        }
        if !mutants.is_empty() {
            progress.say(&format!(
                "planting {} small bug(s) in changed lines",
                mutants.len()
            ));
            let outcomes = parallel(&sandboxes, &mutants, |sandbox, (i, m)| {
                if progress.out_of_time() {
                    return Ok(None);
                }
                let c = sources[*i].0;
                let content = m.apply(&changes[c].new);
                let v = Variant {
                    applied: &all,
                    replace: vec![(c, &content)],
                };
                let run = lab.probe(sandbox, &v)?.0;
                // A "caught" bug is a claim of proof. Repeat it when another run
                // could have caused the failure, or when it upgrades a block.
                let must_confirm = jobs > 1 || report.units[*i].status == Status::Structural;
                if run == Run::Fail && must_confirm && !lab.fails_again(sandbox, &v)? {
                    return Ok(Some(Run::Pass));
                }
                Ok(Some(run))
            })?;
            // Per block: bugs noticed, and bugs that slipped through.
            let mut tally = vec![(0usize, Vec::new()); sources.len()];
            for ((i, m), run) in mutants.iter().zip(outcomes) {
                match run {
                    None => {
                        skipped_bugs += 1;
                        continue;
                    }
                    Some(Run::BuildFail) => continue,
                    Some(Run::Fail) => tally[*i].0 += 1,
                    Some(Run::Pass) => tally[*i].1.push(Weak {
                        path: changes[sources[*i].0].path().to_string(),
                        line: m.line,
                        from: m.from.clone(),
                        to: m.to.clone(),
                        fault: m.fault,
                    }),
                }
                report.mutants += 1;
            }
            for (i, (noticed, weak)) in tally.into_iter().enumerate() {
                let unit = &mut report.units[i];
                if noticed > 0 && unit.status == Status::Structural {
                    unit.status = Status::Proven;
                    unit.note = "tests notice bugs planted in it".into();
                } else if noticed == 0 && weak.len() > 1 {
                    // One survivor could be harmless; several mean nothing is checked.
                    unit.note = format!("none of {} planted bugs was noticed", weak.len());
                    unit.status = if unit.status == Status::Proven {
                        Status::Unchecked
                    } else {
                        Status::Unproven
                    };
                }
                report.weak.extend(weak);
            }
            report
                .weak
                .sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        }
    }
    if unchecked_blocks > 0 || skipped_bugs > 0 {
        report.notes.push(format!(
            "The time budget ran out: {unchecked_blocks} block(s) and {skipped_bugs} planted \
             bug(s) were not checked."
        ));
    }

    finish(report, &lab, started)
}

fn finish(mut report: Report, lab: &Lab, started: Instant) -> Result<Report, String> {
    report.runs = lab.runs.load(Ordering::Relaxed);
    report.seconds = started.elapsed().as_secs_f64();
    report.judge();
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn knows_how_to_compile_without_testing() {
        assert_eq!(
            detect_build(&argv("cargo test -q --offline -p core -- --nocapture")),
            Some(argv("cargo build --offline -p core"))
        );
        assert_eq!(
            detect_build(&argv("go test -v ./...")),
            Some(argv("go build ./..."))
        );
        assert_eq!(detect_build(&argv("pytest -q")), None);
    }
}
