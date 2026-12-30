//! The experiments. Each one builds a variant of the change in a scratch copy,
//! runs the tests and records whether they noticed.

use crate::change::{self, Change};
use crate::classify::{self, Kind};
use crate::diff;
use crate::git::Repo;
use crate::mutate;
use crate::report::{self, Mark, Report, Status, Unit, Verdict, Weak};
use crate::runner::{self, Outcome};
use crate::sandbox::{Sandbox, TempDir};
use crate::scan::{self, Severity};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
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
    pub jobs: usize,
    pub timeout: Option<Duration>,
    pub fast: bool,
    pub max_probes: usize,
    pub max_mutants: usize,
    pub allow_behaviour_change: bool,
    pub scan_only: bool,
    pub slim: bool,
    pub quiet: bool,
    /// On a clean default branch, verify the last commit.
    pub last_commit: bool,
}

/// Content that is not valid code in any language we know of.
const CANARY: &[u8] = b")]}>verprax-canary<{[( @@@ \"\"\" ''' */ ``` \n";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Run {
    Pass,
    Fail,
    BuildFail,
}

/// Which units are applied, plus at most one file replaced outright.
struct Variant<'a> {
    applied: &'a dyn Fn(usize, usize) -> bool,
    replace: Option<(usize, &'a [u8])>,
}

impl<'a> Variant<'a> {
    fn of(applied: &'a dyn Fn(usize, usize) -> bool) -> Self {
        Self {
            applied,
            replace: None,
        }
    }
}

struct Lab<'a> {
    changes: &'a [Change],
    command: Vec<String>,
    build: Option<Vec<String>>,
    timeout: Duration,
    runs: AtomicUsize,
}

impl Lab<'_> {
    /// Builds a variant. Returns `false` when it cannot exist on disk, such as a
    /// file together with a folder of the same name.
    fn materialize(&self, sandbox: &Sandbox, v: &Variant) -> Result<bool, String> {
        sandbox.reset()?;
        let mut files = Vec::new();
        for (c, change) in self.changes.iter().enumerate() {
            let (content, mode) = match v.replace {
                Some((target, bytes)) if target == c => {
                    (Some(bytes.to_vec()), change.entry.new_mode.as_str())
                }
                _ => change.content(|u| (v.applied)(c, u)),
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
    fn test(&self, sandbox: &Sandbox) -> Result<(Run, Outcome), String> {
        if let Some(build) = &self.build {
            let built = runner::run(build, sandbox, self.timeout)?;
            if !built.passed && !built.timed_out {
                return Ok((Run::BuildFail, built));
            }
        }
        let outcome = match self.execute(sandbox, &self.command) {
            // A runner script inside the project can stop being runnable in a
            // variant. That is a failing run, not an error.
            Err(e) if self.command[0].contains('/') => Outcome::failed(e),
            other => other?,
        };
        let run = if outcome.passed { Run::Pass } else { Run::Fail };
        Ok((run, outcome))
    }

    fn probe(&self, sandbox: &Sandbox, v: &Variant) -> Result<(Run, Outcome), String> {
        if !self.materialize(sandbox, v)? {
            return Ok((Run::BuildFail, Outcome::failed(String::new())));
        }
        self.test(sandbox)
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
    let relative = repo.prefix.join(script.trim_start_matches("./"));
    let relative = relative.to_str()?.replace('\\', "/");
    repo.root.join(&relative).is_file().then_some(relative)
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

fn kind_of(changes: &[Change], c: usize, u: usize) -> Kind {
    changes[c].kinds[u]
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
            unit.status = Status::Comment;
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
        unit.status = Status::Comment;
        unit.note = "comments or blank lines".into();
    }
    unit
}

fn say(quiet: bool, message: &str) {
    if !quiet {
        eprintln!("  · {}", report::clean(message));
    }
}

pub fn prove(options: &Options) -> Result<(Report, Option<Vec<u8>>), String> {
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
                unit.status = Status::Comment;
                unit.note = "moved to another file".into();
            }
            unit
        })
        .collect();
    let needs_runs = has_tests || report.units.iter().any(|u| u.status != Status::Comment);

    if options.scan_only || changes.is_empty() || !needs_runs {
        report.verdict = if report.signals.iter().any(|s| s.severity == Severity::High) {
            Verdict::Suspect
        } else if options.scan_only && !sources.is_empty() {
            Verdict::Scanned
        } else {
            Verdict::Nothing
        };
        report.seconds = started.elapsed().as_secs_f64();
        return Ok((report, None));
    }
    if options.command.is_empty() {
        return Err("no test command given; use: verprax -- <command>".into());
    }

    let mut automatic = repo.ignored_dependency_dirs();
    automatic.retain(|d| !options.links.contains(d));

    let mut lab = Lab {
        changes: &changes,
        command: options.command.clone(),
        build: options
            .build
            .as_deref()
            .map(runner::shell)
            .or_else(|| detect_build(&options.command)),
        timeout: options.timeout.unwrap_or(Duration::from_secs(1800)),
        runs: AtomicUsize::new(0),
    };

    let jobs = options.jobs.clamp(1, 32);
    let mut sandboxes = Vec::new();
    for _ in 0..jobs {
        let sandbox = Sandbox::create(&repo, &head, &options.links, &automatic)?;
        if let Some(setup) = &options.setup {
            say(options.quiet, &format!("setup: {setup}"));
            let out = runner::run(&runner::shell(setup), &sandbox, lab.timeout)?;
            if !out.passed {
                return Err(format!("--setup failed:\n{}", out.tail));
            }
            // Keep whatever setup produced when the scratch copy is reset.
            sandbox.git(&["add", "-A"])?;
            sandbox.git(&[
                "-c",
                "user.name=verprax",
                "-c",
                "user.email=verprax@localhost",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-q",
                "--allow-empty",
                "--no-verify",
                "-m",
                "setup",
            ])?;
        }
        sandboxes.push(sandbox);
    }
    let first = &sandboxes[0];
    let all = |_: usize, _: usize| true;

    // Experiment 1: the change as written must pass, and pass again.
    say(options.quiet, "running your tests on the change as written");
    lab.materialize(first, &Variant::of(&all))?;
    let baseline = lab.execute(first, &lab.command)?;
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
        report.hint = Some(
            "If they pass in your own checkout, the scratch copy lacks something git ignores. \
             Share it with --link, or create it with --setup."
                .into(),
        );
        report.verdict = Verdict::Broken;
        return finish(report, &lab, started, None);
    }
    if options.timeout.is_none() {
        lab.timeout =
            (baseline.duration * 4 + Duration::from_secs(30)).max(Duration::from_secs(60));
    }
    if !options.fast {
        lab.materialize(first, &Variant::of(&all))?;
        let again = lab.execute(first, &lab.command)?;
        if !again.passed {
            report.experiment(
                "baseline",
                Mark::Bad,
                "flaky: the same code passed once and failed once, so no result can be trusted",
            );
            report.failure_output = Some(again.tail);
            report.verdict = Verdict::Inconclusive;
            return finish(report, &lab, started, None);
        }
    }
    if let Some(build) = lab.build.clone() {
        lab.materialize(first, &Variant::of(&all))?;
        let built = runner::run(&build, first, lab.timeout)?;
        if !built.passed {
            if options.build.is_some() {
                report.experiment("baseline", Mark::Bad, "--build fails on your change");
                report.failure_output = Some(built.tail);
                report.verdict = Verdict::Broken;
                return finish(report, &lab, started, None);
            }
            lab.build = None;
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

    // Experiment 2, the control: destroy each changed file and expect a failure.
    let targets: Vec<usize> = (0..changes.len())
        .filter(|&c| {
            !changes[c].entry.deleted()
                && !changes[c].is_binary()
                && sources
                    .iter()
                    .zip(&report.units)
                    .any(|(&(uc, _), unit)| uc == c && unit.status != Status::Comment)
        })
        .collect();
    say(
        options.quiet,
        &format!(
            "control: breaking {} changed file(s) on purpose",
            targets.len()
        ),
    );
    let noticed = parallel(&sandboxes, &targets, |sandbox, &c| {
        let v = Variant {
            applied: &all,
            replace: Some((c, CANARY)),
        };
        Ok(lab.probe(sandbox, &v)?.0 != Run::Pass)
    })?;
    let blind: Vec<usize> = targets
        .iter()
        .zip(&noticed)
        .filter(|(_, seen)| !**seen)
        .map(|(&c, _)| c)
        .collect();

    if !targets.is_empty() && blind.len() == targets.len() {
        // Are the files untested, or is the command not running this copy at all?
        lab.materialize(first, &Variant::of(&all))?;
        for (mode, _, path) in repo.tree_entries(&head)? {
            if mode.starts_with("100") && classify::classify(&path, &test_globs) == Kind::Source {
                first.write(&path, Some(CANARY), &mode)?;
            }
        }
        if lab.test(first)?.0 == Run::Pass {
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
            return finish(report, &lab, started, None);
        }
    }
    if blind.is_empty() {
        if !targets.is_empty() {
            report.experiment(
                "control",
                Mark::Good,
                "breaking each changed file makes the tests fail, so they can see your code",
            );
        }
    } else {
        for &c in &blind {
            report.experiment(
                "control",
                Mark::Bad,
                &format!("no test notices when {} is destroyed", changes[c].path()),
            );
        }
    }

    // Experiment 3: the new tests against the old code.
    if has_tests && !sources.is_empty() {
        say(options.quiet, "old code + new tests");
        let only_tests = |c: usize, u: usize| kind_of(&changes, c, u) != Kind::Source;
        match lab.probe(first, &Variant::of(&only_tests))?.0 {
            Run::Pass => {
                report.theater = true;
                report.experiment(
                    "old code, new tests",
                    Mark::Warn,
                    "PASS: your new or edited tests do not need your change",
                );
            }
            Run::Fail => report.experiment(
                "old code, new tests",
                Mark::Good,
                "fail: the tests detect what you changed",
            ),
            Run::BuildFail => report.experiment(
                "old code, new tests",
                Mark::Info,
                "does not build without the change (weaker evidence than a failing assertion)",
            ),
        }
    } else if !sources.is_empty() {
        report.experiment(
            "new tests",
            Mark::Info,
            "this change adds or edits no tests",
        );
    }

    // Experiment 4: the new code against the old tests.
    if has_tests {
        say(options.quiet, "new code + old tests");
        let only_code = |c: usize, u: usize| kind_of(&changes, c, u) != Kind::Test;
        let (mut run, outcome) = lab.probe(first, &Variant::of(&only_code))?;
        if run == Run::Fail
            && !options.fast
            && lab.probe(first, &Variant::of(&only_code))?.0 == Run::Pass
        {
            run = Run::Pass;
            report.experiment(
                "flaky",
                Mark::Warn,
                "the old tests failed once and then passed",
            );
        }
        if run == Run::Pass {
            report.experiment(
                "new code, old tests",
                Mark::Good,
                "pass: existing behaviour is intact",
            );
        } else {
            let none = |_: usize, _: usize| false;
            let passed_before = lab.probe(first, &Variant::of(&none))?.0 == Run::Pass;
            // Did the edit remove or rewrite anything the old tests said?
            let rewritten = changes.iter().any(|ch| {
                ch.kinds.iter().enumerate().any(|(u, k)| {
                    *k == Kind::Test
                        && (ch.entry.deleted() || ch.hunks.get(u).is_none_or(|h| h.old_len > 0))
                        && !ch.entry.added()
                })
            });
            let detail = if passed_before {
                "FAIL: behaviour changed and the tests were edited to match; confirm that is intended"
            } else if rewritten {
                "FAIL: the old tests still fail on your code; they pass only because they were edited"
            } else {
                "skipped: the old tests already failed on the old code"
            };
            if passed_before || rewritten {
                report.behaviour_changed = !options.allow_behaviour_change;
                let mark = if options.allow_behaviour_change {
                    Mark::Info
                } else {
                    Mark::Bad
                };
                report.experiment("new code, old tests", mark, detail);
                report.failure_output = Some(outcome.tail);
            } else {
                report.experiment("new code, old tests", Mark::Info, detail);
            }
        }
    }

    // Experiment 5: withhold each unit of the change on its own.
    let mut queue = Vec::new();
    for (i, &(c, _)) in sources.iter().enumerate() {
        if report.units[i].status == Status::Comment {
            continue;
        }
        if blind.contains(&c) {
            report.units[i].status = Status::Unproven;
            report.units[i].note = "no test notices even when the whole file is destroyed".into();
        } else if queue.len() < options.max_probes {
            queue.push(i);
        } else {
            report.units[i].note = "over the --max-probes limit".into();
        }
    }
    let total = queue.len();
    let counter = AtomicUsize::new(0);
    let results = parallel(&sandboxes, &queue, |sandbox, &i| {
        let (c, u) = sources[i];
        let without = |oc: usize, ou: usize| (oc, ou) != (c, u);
        let variant = Variant::of(&without);
        let (mut run, outcome) = lab.probe(sandbox, &variant)?;
        let mut flaky = false;
        if run == Run::Fail && !options.fast && !outcome.timed_out {
            // A failure that does not repeat would be a false proof.
            if lab.probe(sandbox, &variant)?.0 == Run::Pass {
                run = Run::Pass;
                flaky = true;
            }
        }
        let n = counter.fetch_add(1, Ordering::Relaxed) + 1;
        say(
            options.quiet,
            &format!(
                "[{n}/{total}] without {} {}: {}",
                changes[c].path(),
                report.units[i].label,
                match run {
                    Run::Pass => "tests still pass",
                    Run::Fail => "tests fail",
                    Run::BuildFail => "does not build",
                }
            ),
        );
        Ok((run, flaky, outcome.timed_out))
    })?;
    for (&i, (run, flaky, timed_out)) in queue.iter().zip(results) {
        let unit = &mut report.units[i];
        (unit.status, unit.note) = match run {
            _ if flaky => (Status::Flaky, "failed once, then passed: flaky test".into()),
            Run::Fail if timed_out => (Status::Proven, "tests hang without it".into()),
            Run::Fail => (Status::Proven, "tests fail without it".into()),
            Run::BuildFail => (
                Status::Structural,
                "needed to build; says nothing about behaviour".into(),
            ),
            Run::Pass if unit.added.is_empty() => (
                Status::Removal,
                "removed code: no test notices if it comes back".into(),
            ),
            Run::Pass => (Status::Unproven, "tests still pass without it".into()),
        };
    }

    // Experiment 6: plant small bugs. In compiled languages this is often the only
    // way to learn about behaviour, since removing a block just breaks the build.
    if !options.fast && options.max_mutants > 0 {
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
            let found = mutate::mutants(&change.new, &tokens, h.new_index(), h.new_len);
            per_unit.push((i, found.into_iter()));
        }
        // Take turns between units so one large block cannot use up the budget.
        let mut mutants = Vec::new();
        let mut more = true;
        while more && mutants.len() < options.max_mutants {
            more = false;
            for (i, iter) in &mut per_unit {
                if mutants.len() < options.max_mutants
                    && let Some(m) = iter.next()
                {
                    mutants.push((*i, m));
                    more = true;
                }
            }
        }
        if !mutants.is_empty() {
            say(
                options.quiet,
                &format!("planting {} small bug(s) in changed lines", mutants.len()),
            );
            let survived = parallel(&sandboxes, &mutants, |sandbox, (i, m)| {
                let c = sources[*i].0;
                let content = m.apply(&changes[c].new);
                let v = Variant {
                    applied: &all,
                    replace: Some((c, &content)),
                };
                let run = lab.probe(sandbox, &v)?.0;
                // This failure would turn "needed to build" into "proven": repeat it.
                if run == Run::Fail
                    && report.units[*i].status == Status::Structural
                    && lab.probe(sandbox, &v)?.0 == Run::Pass
                {
                    return Ok(Run::Pass);
                }
                Ok(run)
            })?;
            // Per unit: bugs noticed, and bugs that slipped through.
            let mut tally = vec![(0usize, Vec::new()); sources.len()];
            for ((i, m), run) in mutants.iter().zip(survived) {
                match run {
                    Run::BuildFail => continue,
                    Run::Fail => tally[*i].0 += 1,
                    Run::Pass => tally[*i].1.push(Weak {
                        path: changes[sources[*i].0].path().to_string(),
                        line: m.line,
                        from: m.from.clone(),
                        to: m.to.clone(),
                    }),
                }
                report.mutants += 1;
            }
            for (i, (noticed, weak)) in tally.into_iter().enumerate() {
                let unit = &mut report.units[i];
                if unit.status == Status::Structural {
                    if noticed > 0 {
                        unit.status = Status::Proven;
                        unit.note = "tests notice bugs planted in it".into();
                    } else if weak.len() > 1 {
                        unit.status = Status::Unproven;
                        unit.note = format!(
                            "compiles in, but none of {} planted bugs was noticed",
                            weak.len()
                        );
                        continue;
                    }
                }
                report.weak.extend(weak);
            }
            report
                .weak
                .sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        }
    }

    // Optional: drop everything the tests can do without.
    let mut patch = None;
    if options.slim {
        // Slimming treats the tests as the contract, so they have to be trustworthy.
        let distrusted = report.theater
            || report.behaviour_changed
            || report.signals.iter().any(|s| s.severity == Severity::High);
        if distrusted {
            report.hint = Some(
                "No slim patch: the tests in this change cannot be trusted to say what is needed."
                    .into(),
            );
        } else {
            patch = slim(&lab, first, &sources, &mut report, options.quiet)?;
        }
    }

    finish(report, &lab, started, patch)
}

/// Removes unneeded units one after another, keeping each removal only if the
/// tests still pass, until nothing else can go.
fn slim(
    lab: &Lab,
    sandbox: &Sandbox,
    sources: &[(usize, usize)],
    report: &mut Report,
    quiet: bool,
) -> Result<Option<Vec<u8>>, String> {
    let candidates: Vec<usize> = (0..sources.len())
        .filter(|&i| {
            matches!(
                report.units[i].status,
                Status::Unproven | Status::Structural
            )
        })
        .collect();
    if candidates.is_empty() {
        return Ok(None);
    }
    say(quiet, "looking for the smallest change that still passes");
    let mut dropped: Vec<(usize, usize)> = Vec::new();
    loop {
        let before = dropped.len();
        for &i in &candidates {
            let unit = sources[i];
            if dropped.contains(&unit) {
                continue;
            }
            let keep = |c: usize, u: usize| (c, u) != unit && !dropped.contains(&(c, u));
            if lab.probe(sandbox, &Variant::of(&keep))?.0 == Run::Pass {
                dropped.push(unit);
            }
        }
        if dropped.len() == before {
            break;
        }
    }
    if dropped.is_empty() {
        return Ok(None);
    }
    let keep = |c: usize, u: usize| !dropped.contains(&(c, u));
    lab.materialize(sandbox, &Variant::of(&keep))?;
    sandbox.git(&["add", "-A"])?;
    report.slimmed = dropped.len();
    Ok(Some(sandbox.git(&[
        "diff",
        "--cached",
        "--binary",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "HEAD",
    ])?))
}

fn finish(
    mut report: Report,
    lab: &Lab,
    started: Instant,
    patch: Option<Vec<u8>>,
) -> Result<(Report, Option<Vec<u8>>), String> {
    report.runs = lab.runs.load(Ordering::Relaxed);
    report.seconds = started.elapsed().as_secs_f64();
    report.judge();
    Ok((report, patch))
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
