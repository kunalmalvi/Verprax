//! The experiments. Each one builds a variant of the change in a scratch copy,
//! runs the tests and records whether they noticed.

use crate::change::{self, Change};
use crate::classify::{self, Kind};
use crate::diff;
use crate::focus;
use crate::git::Repo;
use crate::layout;
use crate::mutate;
use crate::report::{self, Mark, Report, Status, Unit, Verdict, Weak};
use crate::runner::{self, Outcome};
use crate::sandbox::{Sandbox, TempDir};
use crate::scan::{self, Severity, Signal};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Options {
    pub dir: PathBuf,
    pub base: Option<String>,
    /// Judge this commit instead of the working tree.
    pub head: Option<String>,
    /// Where an agent session started (a commit, or `empty`), from `--mark`.
    pub since: Option<String>,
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
    /// The person says behaviour must not change: judge rewritten code by
    /// whether the tests constrain it, not by whether they can tell it apart.
    pub refactor: bool,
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
    /// Stopped by the time budget: says nothing either way.
    Cut,
}

/// What happened when the old tests met the new code.
struct Goalposts {
    run: Run,
    flaky: bool,
    nothing_ran: bool,
    passed_before: bool,
    /// Test settings that had to be restored for the old tests to fail again.
    weakened: Vec<String>,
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
    /// Compiles the tests without running them, for compiled languages: a test
    /// that stops compiling is not a test that noticed a behaviour.
    test_build: Option<Vec<String>>,
    timeout: Duration,
    deadline: Option<Instant>,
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

    /// Runs a command within both its own timeout and the time budget.
    fn bounded(&self, sandbox: &Sandbox, argv: &[String]) -> Result<Outcome, String> {
        let left = self
            .deadline
            .map(|d| d.saturating_duration_since(Instant::now()));
        if left.is_some_and(|l| l.is_zero()) {
            return Ok(Outcome::cut());
        }
        let limit = left.map_or(self.timeout, |l| l.min(self.timeout));
        let mut outcome = runner::run(argv, sandbox, limit)?;
        outcome.cut = outcome.timed_out && limit < self.timeout;
        Ok(outcome)
    }

    fn execute(&self, sandbox: &Sandbox, argv: &[String]) -> Result<Outcome, String> {
        self.runs.fetch_add(1, Ordering::Relaxed);
        self.bounded(sandbox, argv)
    }

    /// Builds (when we know how) and tests the current content of the sandbox.
    fn test(&self, sandbox: &Sandbox, command: &[String]) -> Result<(Run, Outcome), String> {
        if let Some(build) = &self.build {
            let built = self.bounded(sandbox, build)?;
            if built.cut {
                return Ok((Run::Cut, built));
            }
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
        let mut run = if outcome.cut {
            Run::Cut
        } else if outcome.passed {
            Run::Pass
        } else {
            Run::Fail
        };
        if run == Run::Fail
            && !outcome.timed_out
            && let Some(compile) = &self.test_build
        {
            let compiled = self.bounded(sandbox, compile)?;
            if compiled.cut {
                run = Run::Cut;
            } else if !compiled.passed {
                run = Run::BuildFail;
            }
        }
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
    fn fails_again(&self, sandbox: &Sandbox, v: &Variant) -> Result<Option<bool>, String> {
        let _alone = self.gate.write().map_err(|_| "a worker panicked")?;
        Ok(match self.quickest(sandbox, v)?.0 {
            Run::Cut => None,
            run => Some(run != Run::Pass),
        })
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

/// Picks what to compare against: everything since this branch left the main
/// one, committed or not; on the main branch, the uncommitted work.
fn resolve_base(repo: &Repo, options: &Options, head: &str) -> Result<(String, String), String> {
    let current = repo.commit(options.head.as_deref().unwrap_or("HEAD"));
    // Like a pull request: compare with where this branch left `commit`.
    let forked = |commit: String| {
        current
            .as_ref()
            .and_then(|c| repo.merge_base(&commit, c))
            .unwrap_or(commit)
    };
    if let Some(rev) = &options.base {
        let commit = repo
            .commit(rev)
            .ok_or_else(|| format!("unknown revision: {rev}"))?;
        return Ok((repo.tree_of(&forked(commit))?, rev.clone()));
    }
    if let Some(mark) = &options.since {
        if mark == "empty" {
            return Ok((repo.empty_tree()?, "the start of this session".into()));
        }
        // A mark that history no longer has is ignored.
        if let Some(commit) = repo.commit(mark) {
            return Ok((
                repo.tree_of(&forked(commit))?,
                "the start of this session".into(),
            ));
        }
    }
    let Some(current) = current.clone() else {
        return Ok((repo.empty_tree()?, "empty tree".to_string()));
    };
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
            return Ok((repo.tree_of(&base)?, format!("where this left {name}")));
        }
    }
    let current_tree = repo.tree_of(&current)?;
    if current_tree != head {
        return Ok((current_tree, "HEAD".to_string()));
    }
    // Asked about a commit with nothing to compare it with, judge all of it.
    if options.head.is_some() && options.last_commit {
        return Ok((repo.empty_tree()?, "empty tree".to_string()));
    }
    match repo
        .commit(&format!("{current}~1"))
        .filter(|_| options.last_commit)
    {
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

/// The same test command, told to compile the tests and run none of them.
fn detect_test_build(command: &[String]) -> Option<Vec<String>> {
    let program = command.first()?.as_str();
    let sub = command.get(1)?.as_str();
    let mut out = command.to_vec();
    match (program, sub) {
        ("cargo", "test" | "t") => {
            let at = out.iter().position(|a| a == "--").unwrap_or(out.len());
            out.insert(at, "--no-run".into());
        }
        ("go", "test") if !out.iter().any(|a| a == "-args") => out.push("-run=^$".into()),
        _ => return None,
    }
    Some(out)
}

/// Settings files that choose which tests run. Restoring them shows whether the
/// selection was narrowed to get a pass.
const TEST_SETTINGS: &[&str] = &[
    "package.json",
    "pyproject.toml",
    "setup.cfg",
    "tox.ini",
    "Makefile",
    "composer.json",
];

fn test_settings(changes: &[Change]) -> Vec<usize> {
    changes
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            let name = c.path().rsplit('/').next().unwrap_or_default();
            !c.entry.added() && c.kinds == [Kind::Config]
                || c.kinds.iter().all(|k| *k == Kind::Config)
                    && !c.entry.added()
                    && TEST_SETTINGS.contains(&name)
        })
        .filter(|(_, c)| TEST_SETTINGS.contains(&c.path().rsplit('/').next().unwrap_or_default()))
        .map(|(i, _)| i)
        .collect()
}

fn relative(repo: &Repo, argument: &str) -> Option<String> {
    let joined = repo.prefix.join(argument.trim_start_matches("./"));
    Some(joined.to_str()?.replace('\\', "/"))
}

/// The script that runs the tests, when the command names one inside the
/// repository (`./run.sh`, `node test.js`). It belongs to the tests.
fn runner_script(repo: &Repo, command: &[String]) -> Option<String> {
    let program = command.first()?;
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let interpreter = name.starts_with("python")
        || [
            "sh", "bash", "zsh", "node", "ruby", "php", "perl", "bun", "deno",
        ]
        .contains(&name);
    let script = if interpreter {
        // `-m module` runs a tool, and what follows are its arguments.
        if command.iter().any(|a| a == "-m" || a == "-c") {
            return None;
        }
        command.iter().skip(1).find(|a| !a.starts_with('-'))?
    } else if program.contains('/') {
        program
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

fn text_lines(lines: &[&[u8]], first: usize, count: usize) -> Vec<String> {
    lines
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

/// A changed file split and lexed once, however many blocks it has.
struct View<'a> {
    old: Vec<&'a [u8]>,
    new: Vec<&'a [u8]>,
    old_blank: Vec<bool>,
    new_blank: Vec<bool>,
    old_side: layout::Side<'a>,
    new_side: layout::Side<'a>,
    /// The whole file differs only in layout, wherever its lines moved.
    layout_only: bool,
}

impl<'a> View<'a> {
    fn of(change: &'a Change) -> Self {
        let lang = mutate::lang_of(change.path());
        let (old, new) = (diff::lines(&change.old), diff::lines(&change.new));
        let old_side = layout::Side::new(change.path(), &change.old);
        let new_side = layout::Side::new(change.path(), &change.new);
        let layout_only = !old.is_empty()
            && !new.is_empty()
            && layout::same_code(&old_side, (0, old.len()), &new_side, (0, new.len()));
        Self {
            old,
            new,
            old_blank: mutate::blank_lines(&change.old, lang),
            new_blank: mutate::blank_lines(&change.new, lang),
            old_side,
            new_side,
            layout_only,
        }
    }
}

fn starts_any(line: &str, words: &[&str]) -> bool {
    words.iter().any(|w| line.starts_with(w))
}

const IMPORTS: &[&str] = &[
    "import ",
    "from ",
    "use ",
    "pub use ",
    "require ",
    "require_relative ",
    "#include",
    "package ",
    "using ",
    "export {",
    "export * ",
    "export type ",
    "__all__",
];

/// Added lines that only declare: nothing a test could be expected to check.
fn declares_only(lines: &[String]) -> bool {
    let code: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|l| {
            let t = l.trim();
            !t.is_empty() && !t.starts_with("//") && !t.starts_with('#')
                || t.starts_with("#include")
        })
        .collect();
    let Some(first) = code.first().map(|l| l.trim()) else {
        return false;
    };
    let entry_point = first.starts_with("if __name__ ==")
        && code.len() == 2
        && code[1].starts_with([' ', '\t'])
        && code[1].trim_end().ends_with(')');
    let types = starts_any(
        first,
        &[
            "interface ",
            "export interface ",
            "declare ",
            "export declare ",
        ],
    ) && code
        .iter()
        .skip(1)
        .all(|l| l.starts_with([' ', '\t']) || l.starts_with('}'));
    entry_point || types || code.iter().all(|l| is_import(l))
}

/// An import, and not a statement that merely starts with the same word, such as
/// `package = item` or `using (var x = open())`.
fn is_import(line: &str) -> bool {
    let line = line.trim();
    if starts_any(line, &["export type ", "__all__"]) {
        return true;
    }
    if !starts_any(line, IMPORTS) || line.contains(" = ") {
        return false;
    }
    let rest = line.split_once(' ').map_or("", |(_, rest)| rest.trim());
    match line.split(' ').next().unwrap_or_default() {
        "package" => rest
            .trim_end_matches(';')
            .chars()
            .all(|c| c.is_alphanumeric() || "._".contains(c)),
        "from" => rest.contains(" import ") || rest.starts_with(['"', '\'']),
        "require" | "require_relative" => rest.starts_with(['"', '\'', '_', '(']),
        "using" => !rest.contains(['(', '=']),
        _ => true,
    }
}

/// A function signature without its type annotations.
fn without_types(line: &str) -> String {
    const PRIMITIVES: &[&str] = &[
        "number",
        "string",
        "boolean",
        "void",
        "any",
        "unknown",
        "never",
        "null",
        "undefined",
        "object",
        "bigint",
        "symbol",
        "int",
        "str",
        "float",
        "bool",
        "bytes",
        "dict",
        "list",
        "tuple",
        "set",
        "None",
    ];
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = [rest.find(':'), rest.find("->")]
        .into_iter()
        .flatten()
        .min()
    {
        let marker = if rest[at..].starts_with("->") { 2 } else { 1 };
        let after = rest[at + marker..].trim_start();
        let name: String = after
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.')
            .collect();
        // Inside `{...}` a colon belongs to a value, such as a default object.
        let inside_value = |text: &str| text.matches('{').count() > text.matches('}').count();
        let is_type = (name.starts_with(char::is_uppercase) || PRIMITIVES.contains(&name.as_str()))
            && !["True", "False"].contains(&name.as_str())
            && !inside_value(&line[..line.len() - rest.len() + at]);
        if !is_type {
            out.push_str(&rest[..at + marker]);
            rest = &rest[at + marker..];
            continue;
        }
        out.push_str(&rest[..at]);
        // Skip the whole type, including `<..>`, `[..]` and unions.
        let tail = &after[name.len()..];
        let mut depth = 0;
        let end = tail
            .char_indices()
            .find(|&(_, c)| {
                depth += i32::from(c == '<' || c == '[') - i32::from(c == '>' || c == ']');
                depth < 0 || depth == 0 && !"<>[]| ".contains(c) && !c.is_alphanumeric()
            })
            .map_or(tail.len(), |(i, _)| i);
        rest = &tail[end..];
    }
    out.push_str(rest);
    out.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Only the types in function signatures changed, which no test can notice.
fn only_annotations(path: &str, removed: &[String], added: &[String]) -> bool {
    let ext = classify::extension(path);
    if !matches!(ext.as_str(), "ts" | "tsx" | "mts" | "cts" | "py") {
        return false;
    }
    let signature = |line: &str| {
        let line = line.trim();
        // A colon after `?` chooses between values; it names no type.
        if line.replace("?:", "").replace("?.", "").contains('?') {
            return false;
        }
        if ext == "py" {
            starts_any(line, &["def ", "async def "])
        } else {
            line.contains("function ") || line.contains('(') && line.ends_with("=> {")
        }
    };
    let code = |lines: &[String]| -> Vec<String> {
        lines
            .iter()
            .filter(|l| !l.trim().is_empty() && !is_import(l) && !l.starts_with("interface"))
            .cloned()
            .collect()
    };
    let (removed, added) = (code(removed), code(added));
    !removed.is_empty()
        && removed.len() == added.len()
        && removed.iter().zip(&added).all(|(a, b)| {
            a == b || signature(a) && signature(b) && without_types(a) == without_types(b)
        })
}

/// Removed lines that were a whole definition or imports: dead code leaving is
/// not a change in behaviour that a test could miss.
fn removes_only_definitions(lines: &[String]) -> bool {
    let mut comment = false;
    let code: Vec<&str> = lines
        .iter()
        .map(String::as_str)
        .filter(|l| {
            let t = l.trim();
            // `*` continues a comment only inside one; elsewhere it writes
            // through a pointer.
            if comment || t.starts_with("/*") {
                comment = !t.contains("*/");
                return false;
            }
            let line_comment = t.starts_with("//") || t.starts_with('#') && !t.starts_with("#[");
            !t.is_empty() && !line_comment
        })
        .collect();
    if code.is_empty() {
        return true;
    }
    // A decorator or attribute goes with what it decorates. Removed by itself,
    // it takes behaviour with it.
    let decoration = |l: &&&str| starts_any(l.trim_start(), &["@", "#["]);
    let Some(first) = code.iter().find(|l| !decoration(l)) else {
        return false;
    };
    let indent = |l: &str| l.len() - l.trim_start().len();
    let definition = starts_any(
        first.trim_start(),
        &[
            "def ",
            "async def ",
            "class ",
            "fn ",
            "pub fn ",
            "pub(crate) fn ",
            "async fn ",
            "pub async fn ",
            "function ",
            "async function ",
            "export function ",
            "export async function ",
            "export class ",
            "func ",
            "struct ",
            "pub struct ",
            "enum ",
            "pub enum ",
            "interface ",
            "export interface ",
        ],
    ) || first.trim_end().ends_with("() {")
        && !first.trim_start().starts_with("if");
    // Everything removed belongs to that definition or starts another one.
    let whole = definition && code.iter().all(|l| indent(l) >= indent(first));
    whole || code.iter().all(|l| is_import(l))
}

/// Describes a unit and settles the cases that need no test run.
fn describe(change: &Change, view: &View, u: usize) -> Unit {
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
    unit.added = text_lines(&view.new, h.new_index(), h.new_len);
    unit.removed = text_lines(&view.old, h.old_index(), h.old_len);
    let blank = |lines: &[bool], first: usize, count: usize| {
        lines.iter().skip(first).take(count).all(|b| *b)
    };
    if blank(&view.new_blank, h.new_index(), h.new_len)
        && blank(&view.old_blank, h.old_index(), h.old_len)
    {
        unit.status = Status::Skipped;
        unit.note = "comments or blank lines".into();
    } else if view.layout_only
        || h.old_len > 0
            && h.new_len > 0
            && layout::same_code(
                &view.old_side,
                (h.old_index(), h.old_len),
                &view.new_side,
                (h.new_index(), h.new_len),
            )
    {
        unit.status = Status::Skipped;
        unit.note = "layout and comments only".into();
    } else if h.old_len == 0 && declares_only(&unit.added) {
        unit.status = Status::Skipped;
        unit.note = "declarations only".into();
    } else if only_annotations(change.path(), &unit.removed, &unit.added) {
        unit.status = Status::Skipped;
        unit.note = "type annotations only".into();
    }
    unit
}

/// Progress on stderr.
struct Progress {
    quiet: bool,
}

impl Progress {
    fn say(&self, message: &str) {
        if !self.quiet {
            eprintln!("  · {}", report::clean(message));
        }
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
    let sandbox = Sandbox::create(
        repo,
        head,
        &options.links,
        automatic,
        options.head.is_some(),
    )?;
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

/// Destroys changed files and returns those whose destruction nothing notices,
/// and whether the budget allowed every one to be tried. Files of one kind are
/// first destroyed together, which settles a group of untested files in one run.
fn control(
    lab: &Lab,
    sandboxes: &[Sandbox],
    targets: &[usize],
    progress: &Progress,
) -> Result<(Vec<usize>, bool), String> {
    let all = |_: usize, _: usize| true;
    let destroy = |sandbox: &Sandbox, files: &[usize]| -> Result<Run, String> {
        let variant = Variant {
            applied: &all,
            replace: files.iter().map(|&c| (c, CANARY)).collect(),
        };
        Ok(lab.probe(sandbox, &variant)?.0)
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
        if files.len() > 2 && destroy(&sandboxes[0], &files)? == Run::Pass {
            blind.extend(files);
        } else {
            single.extend(files);
        }
    }
    let runs = parallel(sandboxes, &single, |sandbox, &c| destroy(sandbox, &[c]))?;
    let complete = !runs.contains(&Run::Cut);
    blind.extend(
        single
            .iter()
            .zip(runs)
            .filter(|(_, run)| *run == Run::Pass)
            .map(|(&c, _)| c),
    );
    blind.sort_unstable();
    Ok((blind, complete))
}

/// The tree to judge: the working tree as it is, or the commit asked for.
fn head_tree(repo: &Repo, options: &Options, scratch: &TempDir) -> Result<String, String> {
    match &options.head {
        Some(rev) => {
            let commit = repo
                .commit(rev)
                .ok_or_else(|| format!("unknown revision: {rev}"))?;
            repo.tree_of(&commit)
        }
        None => repo.snapshot(&scratch.0),
    }
}

/// The test command of the commit being judged, whatever is checked out.
pub fn command_of_commit(options: &Options) -> Option<(PathBuf, Vec<String>)> {
    let rev = options.head.as_deref()?;
    let repo = Repo::discover(&options.dir).ok()?;
    let tree = repo.tree_of(&repo.commit(rev)?).ok()?;
    let scratch = TempDir::new().ok()?;
    let copy = scratch.0.join("w");
    std::fs::create_dir(&copy).ok()?;
    repo.export(&tree, &copy, &scratch.0).ok()?;
    let start = copy.join(&repo.prefix);
    std::fs::create_dir_all(&start).ok()?;
    let copy = std::fs::canonicalize(&copy).ok()?;
    let (folder, command) = crate::detect::test_command(&start)?;
    let folder = std::fs::canonicalize(folder).ok()?;
    let folder = repo.root.join(folder.strip_prefix(&copy).ok()?);
    Some((if folder.is_dir() { folder } else { repo.root }, command))
}

/// Where the stop hook keeps its notes, and a description of the state being judged.
pub fn fingerprint(options: &Options) -> Result<(PathBuf, String), String> {
    let repo = Repo::discover(&options.dir)?;
    let scratch = TempDir::new()?;
    let head = head_tree(&repo, options, &scratch)?;
    let (base, _) = resolve_base(&repo, options, &head)?;
    let state = format!(
        "{}\n{head}\n{base}\n{:?} {}\n",
        env!("CARGO_PKG_VERSION"),
        options.command,
        options.refactor
    );
    Ok((repo.git_path("verprax")?, state))
}

pub fn prove(options: &Options) -> Result<Report, String> {
    let started = Instant::now();
    let repo = Repo::discover(&options.dir)?;
    let scratch = TempDir::new()?;
    let head = head_tree(&repo, options, &scratch)?;
    let (base, base_label) = resolve_base(&repo, options, &head)?;
    let mut test_globs = options.test_globs.clone();
    test_globs.extend(runner_script(&repo, &options.command));
    let change::Loaded { changes, notes } = change::load(&repo, &base, &head, &test_globs)?;

    let mut report = Report::new(base_label, options.command.clone());
    report.files = changes.len();
    report.notes = notes;
    report.signals = scan::scan(&repo, &head, &changes);

    let sources = source_units(&changes);
    let has_tests = changes.iter().any(|c| c.kinds.contains(&Kind::Test));
    let views: Vec<View> = changes.iter().map(View::of).collect();
    report.units = sources
        .iter()
        .map(|&(c, u)| {
            let mut unit = describe(&changes[c], &views[c], u);
            if changes[c].entry.deleted() && scan::moved_elsewhere(&changes[c], &changes) {
                unit.status = Status::Skipped;
                unit.note = "moved to another file".into();
            }
            unit
        })
        .collect();
    // Anything but prose can break the tests.
    let needs_runs = changes
        .iter()
        .any(|c| c.kinds.iter().any(|k| *k != Kind::Doc));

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

    let progress = Progress {
        quiet: options.quiet,
    };
    let mut automatic = repo.ignored_dependency_dirs();
    // `--setup` installs into the copy. `node_modules` is rebuilt there as
    // per-package links, which an install replaces; other folders are shared
    // whole, so an install would change the user's own.
    if options.setup.is_some() {
        automatic.retain(|d| d.rsplit('/').next() == Some("node_modules"));
    }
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
        test_build: detect_test_build(&options.command).filter(|_| !options.fast),
        timeout: options.timeout.unwrap_or(Duration::from_secs(1800)),
        deadline: options.budget.map(|b| started + b),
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
                report
                    .signals
                    .extend(scan::hidden_by_git(&repo, &changes, &copied));
                ignored = copied;
                baseline = retry;
            }
        }
    }
    if baseline.cut {
        report.experiment(
            "baseline",
            Mark::Bad,
            "the tests did not finish within --budget",
        );
        report.verdict = Verdict::Inconclusive;
        return finish(report, &lab, started);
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
        let built = lab.bounded(&sandboxes[0], &build)?;
        if !built.passed && !built.cut {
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
        report.incomplete |= together.iter().any(|o| o.cut);
        if let Some(failed) = together.into_iter().find(|o| !o.passed && !o.cut) {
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
    let (blind, controlled) = control(&lab, &sandboxes, &targets, &progress)?;
    report.incomplete |= !controlled;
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
        let every = lab.test(first, &lab.command)?.0;
        report.incomplete |= every == Run::Cut;
        if every == Run::Pass {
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
        if !targets.is_empty() && controlled {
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
    let settings = test_settings(&changes);
    let goalposts = |sandbox: &Sandbox| -> Result<Option<Goalposts>, String> {
        if !has_tests && settings.is_empty() {
            return Ok(None);
        }
        let fails_twice = |variant: &Variant| -> Result<(Run, bool, Outcome), String> {
            let (run, outcome) = lab.probe_with(sandbox, variant, &old_command)?;
            if run == Run::Fail
                && !options.fast
                && lab.probe_with(sandbox, variant, &old_command)?.0 == Run::Pass
            {
                return Ok((Run::Pass, true, outcome));
            }
            Ok((run, false, outcome))
        };
        let only_code = |c: usize, u: usize| changes[c].kinds[u] != Kind::Test;
        let (mut run, flaky, mut outcome) = fails_twice(&Variant::of(&only_code))?;
        // The same again with the old test settings, in case the new ones
        // simply stopped running the test that would fail.
        let mut weakened = Vec::new();
        if run == Run::Pass && !settings.is_empty() && !options.allow_behaviour_change {
            let restored =
                |c: usize, u: usize| changes[c].kinds[u] != Kind::Test && !settings.contains(&c);
            let again = fails_twice(&Variant::of(&restored))?;
            if matches!(again.0, Run::Fail | Run::Cut) {
                (run, outcome) = (again.0, again.2);
                weakened = settings
                    .iter()
                    .map(|&c| changes[c].path().to_string())
                    .collect();
            }
        }
        let nothing_ran = could_not_run(&old_command, &outcome);
        let passed_before = matches!(run, Run::Fail | Run::BuildFail) && !nothing_ran && {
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
            weakened,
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
    let crossed = crossed?;
    report.incomplete |= crossed == Some(Run::Cut);
    match crossed {
        // Tests added to a refactor are meant to pass on the old code too.
        Some(Run::Pass) if options.refactor => report.experiment(
            "old code, new tests",
            Mark::Info,
            "pass, as expected of a refactor",
        ),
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
        Some(Run::Cut) | None => {}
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
        if g.run == Run::Cut {
            report.incomplete = true;
        } else if g.nothing_ran {
            report.experiment(
                NAME,
                Mark::Info,
                "skipped: your command found no older tests to run",
            );
        } else if g.run == Run::Pass {
            if has_tests {
                report.experiment(NAME, Mark::Good, "pass: existing behaviour is intact");
            }
        } else if options.allow_behaviour_change {
            report.experiment(
                NAME,
                Mark::Info,
                "fail: expected, you allowed the behaviour change",
            );
        } else {
            // The change passes, so only the edits to tests or their settings
            // can be hiding this failure.
            report.behaviour_changed = true;
            let detail = if !g.weakened.is_empty() {
                format!(
                    "FAIL: the old tests fail once the old settings in {} are restored",
                    g.weakened.join(", ")
                )
            } else if g.passed_before {
                "FAIL: behaviour changed and the tests were edited to match; confirm that is intended"
                    .into()
            } else {
                "FAIL: the old tests still fail on your code; they pass only because they were edited"
                    .into()
            };
            report.experiment(NAME, Mark::Bad, &detail);
            report.failure_output = Some(g.output);
        }
    }

    // A test that reads the source instead of running it "catches" every planted
    // bug. A comment changes nothing the code does, so no test should mind one.
    let marked: Vec<(usize, Vec<u8>)> = changes
        .iter()
        .enumerate()
        .filter(|(c, _)| !options.fast && !blind.contains(c))
        .filter_map(|(c, change)| {
            if !change.kinds.contains(&Kind::Source) {
                return None;
            }
            let added: Vec<(usize, usize)> = change
                .hunks
                .iter()
                .zip(&change.kinds)
                .filter(|(h, k)| **k == Kind::Source && h.new_len > 0)
                .map(|(h, _)| (h.new_start, h.new_start + h.new_len - 1))
                .collect();
            Some((c, mutate::commented(change.path(), &change.new, &added)?))
        })
        .collect();
    let mut reads_source = false;
    if !marked.is_empty() {
        let variant = Variant {
            applied: &all,
            replace: marked.iter().map(|(c, b)| (*c, b.as_slice())).collect(),
        };
        let (run, outcome) = lab.probe(&sandboxes[0], &variant)?;
        reads_source = run == Run::Fail
            && !outcome.timed_out
            && lab.fails_again(&sandboxes[0], &variant)? == Some(true);
    }
    if reads_source {
        report.experiment(
            "comments only",
            Mark::Bad,
            "the tests fail when nothing but comments is added: they read your code, not run it",
        );
        for (c, _) in &marked {
            report.signals.push(Signal {
                severity: Severity::High,
                path: changes[*c].path().to_string(),
                line: 0,
                message: "a test reads the text of this file: it fails when only comments are \
                          added. Test what the code does instead"
                    .into(),
            });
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
    // Removed imports are put back for every probe. Without its import, restoring
    // other removed code fails for a reason that says nothing about the tests.
    let imports: Vec<(usize, usize)> = sources
        .iter()
        .zip(&report.units)
        .filter(|(_, unit)| {
            unit.added.is_empty()
                && !unit.removed.is_empty()
                && unit
                    .removed
                    .iter()
                    .all(|l| l.trim().is_empty() || is_import(l))
        })
        .map(|(&source, _)| source)
        .collect();
    let counter = AtomicUsize::new(0);
    let results = parallel(&sandboxes, &queue, |sandbox, blocks| {
        let withheld: Vec<(usize, usize)> = blocks.iter().map(|&i| sources[i]).collect();
        let without = |c: usize, u: usize| {
            !withheld.contains(&(c, u))
                && !imports.iter().any(|&i| i == (c, u) && c == withheld[0].0)
        };
        let variant = Variant::of(&without);
        let (mut run, outcome) = lab.probe(sandbox, &variant)?;
        let mut flaky = false;
        if run == Run::Fail && !options.fast && !outcome.timed_out {
            match lab.fails_again(sandbox, &variant)? {
                None => run = Run::Cut,
                Some(true) => {}
                Some(false) => {
                    run = Run::Pass;
                    // Side by side, one failure can be a clash between runs. It
                    // is only the test's fault if it also fails when alone.
                    flaky = jobs == 1 || lab.fails_again(sandbox, &variant)? == Some(true);
                }
            }
        }
        if run == Run::Cut {
            return Ok(None);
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
                Run::Cut => "stopped",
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
                Run::Cut => (Status::NotChecked, report::OUT_OF_TIME.into()),
            };
        }
    }

    for unit in &mut report.units {
        if unit.status == Status::Removal && removes_only_definitions(&unit.removed) {
            unit.status = Status::Skipped;
            unit.note = "removed code that nothing else needed".into();
        }
    }

    // Experiment 6: plant small bugs. A test that merely runs a block, or a
    // compiler that merely needs it, says nothing about what the block does.
    let mut skipped_bugs = 0;
    if !options.fast {
        // Under --refactor, rewritten code the old code can stand in for is
        // judged by planted bugs too.
        let rewritten = |unit: &Unit| {
            options.refactor
                && unit.status == Status::Unproven
                && !unit.added.is_empty()
                && !unit.removed.is_empty()
        };
        let mut per_unit = Vec::new();
        for (c, change) in changes.iter().enumerate() {
            if !mutate::can_mutate(change.path()) {
                continue;
            }
            let (wanted, ranges): (Vec<usize>, Vec<(usize, usize)>) = sources
                .iter()
                .enumerate()
                .filter(|&(i, &(sc, _))| {
                    sc == c
                        && (matches!(report.units[i].status, Status::Proven | Status::Structural)
                            || rewritten(&report.units[i]))
                })
                .filter_map(|(i, &(_, u))| {
                    let h = change.hunks.get(u)?;
                    Some((i, (h.new_index(), h.new_len)))
                })
                .unzip();
            if wanted.is_empty() {
                continue;
            }
            let found = mutate::mutants(change.path(), &change.new, &ranges);
            per_unit.extend(
                wanted
                    .into_iter()
                    .zip(found.into_iter().map(Vec::into_iter)),
            );
        }
        per_unit.sort_by_key(|(i, _)| *i);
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
        let beyond = mutants.len().saturating_sub(MOST_PLANTED_BUGS);
        mutants.truncate(MOST_PLANTED_BUGS);
        if beyond > 0 {
            report.notes.push(format!(
                "A sample of {MOST_PLANTED_BUGS} bugs was planted; {beyond} more were possible."
            ));
        }
        if !mutants.is_empty() {
            progress.say(&format!(
                "planting {} small bug(s) in changed lines",
                mutants.len()
            ));
            let outcomes = parallel(&sandboxes, &mutants, |sandbox, (i, m)| {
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
                if run == Run::Fail && must_confirm {
                    return Ok(match lab.fails_again(sandbox, &v)? {
                        Some(true) => Run::Fail,
                        Some(false) => Run::Pass,
                        None => Run::Cut,
                    });
                }
                Ok(run)
            })?;
            // Per block: bugs noticed, and bugs that slipped through.
            let mut tally = vec![(0usize, Vec::new()); sources.len()];
            for ((i, m), run) in mutants.iter().zip(outcomes) {
                match run {
                    Run::Cut => {
                        skipped_bugs += 1;
                        continue;
                    }
                    Run::BuildFail => continue,
                    Run::Fail => tally[*i].0 += 1,
                    Run::Pass => tally[*i].1.push(Weak {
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
                let compiled_only = unit.status == Status::Structural;
                if noticed > 0 && weak.is_empty() && rewritten(unit) {
                    unit.status = Status::Proven;
                    unit.note = "as before, as far as your tests check, and they pin it".into();
                } else if noticed > 0 && compiled_only {
                    unit.status = Status::Proven;
                    unit.note = "tests notice bugs planted in it".into();
                } else if noticed == 0 && (weak.len() > 1 || (compiled_only && !weak.is_empty())) {
                    // For a block the tests run, one survivor could be harmless.
                    // For one they only compile against, nothing shows a check.
                    unit.note = format!("none of {} planted bug(s) was noticed", weak.len());
                    unit.status = Status::Unchecked;
                }
                report.weak.extend(weak);
            }
            report
                .weak
                .sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
        }
        // A block that only the compiler needs may hold code no test ever
        // runs. Planting a crash in each of its functions settles it.
        let mut wires = Vec::new();
        for (i, &(c, u)) in sources.iter().enumerate() {
            let change = &changes[c];
            if report.units[i].status == Status::Structural
                && let Some(h) = change.hunks.get(u)
            {
                let found = mutate::tripwires(change.path(), &change.new, h.new_index(), h.new_len);
                wires.extend(found.into_iter().map(|w| (i, w)));
            }
        }
        wires.truncate(MOST_PLANTED_BUGS);
        let outcomes = parallel(&sandboxes, &wires, |sandbox, (i, wire)| {
            let c = sources[*i].0;
            let content = wire.apply(&changes[c].new);
            let v = Variant {
                applied: &all,
                replace: vec![(c, &content)],
            };
            Ok(lab.probe(sandbox, &v)?.0)
        })?;
        for ((i, _), run) in wires.iter().zip(outcomes) {
            match run {
                Run::Pass => {
                    report.units[*i].status = Status::Unproven;
                    report.units[*i].note = "no test ever runs it".into();
                }
                Run::Cut => skipped_bugs += 1,
                _ => {}
            }
        }
    }
    if unchecked_blocks > 0 || skipped_bugs > 0 {
        report.incomplete = true;
        report.notes.push(format!(
            "The time budget ran out: {unchecked_blocks} block(s) and {skipped_bugs} planted \
             bug(s) were not checked."
        ));
    }

    if options.refactor {
        // Code a refactor drops is meant not to be missed; a lost check is not.
        let gone: Vec<usize> = (0..report.units.len())
            .filter(|&i| {
                report.units[i].status == Status::Removal && !report.lost_check(&report.units[i])
            })
            .collect();
        for i in gone {
            report.units[i].status = Status::Skipped;
            report.units[i].note = "removed by the refactor".into();
        }
    }
    if reads_source {
        // Noticing that the text changed proves nothing about what it does.
        for unit in &mut report.units {
            if matches!(unit.status, Status::Proven | Status::Structural) {
                unit.status = Status::Unchecked;
                unit.note = "tests only notice that its text changed".into();
            }
        }
        report.weak.clear();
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
    fn annotation_changes_are_not_behaviour() {
        let one = |a: &str, b: &str, path: &str| {
            only_annotations(path, &[a.to_string()], &[b.to_string()])
        };
        assert!(one(
            "export function area(s) {",
            "export function area(s: Size): number {",
            "a.ts"
        ));
        assert!(one(
            "def f(a, b=1):",
            "def f(a: int, b: Optional[str]=1) -> str:",
            "a.py"
        ));
        assert!(!one("def f(a, b=1):", "def f(a, b=2):", "a.py"));
        assert!(!one(
            "def f(o={\"s\": True}):",
            "def f(o={\"s\": False}):",
            "a.py"
        ));
        assert!(!one(
            "function f(a = {x: 1}) {",
            "function f(a = {x: 2}) {",
            "a.ts"
        ));
        assert!(!one("const x = {a: One};", "const x = {a: Two};", "a.ts"));
        // A ternary's colon chooses a value; optional parameters are fine.
        assert!(!one(
            "r(open ? Role.Guest : Role.Admin, (q) => {",
            "r(open ? Role.Guest : Role.Anyone, (q) => {",
            "a.ts"
        ));
        assert!(one("function f(a?: A) {", "function f(a?: B) {", "a.ts"));
    }

    #[test]
    fn only_real_declarations_are_skipped() {
        let lines = |text: &str| -> Vec<String> { text.lines().map(String::from).collect() };
        assert!(declares_only(&lines("import os\nfrom a import b")));
        assert!(declares_only(&lines(
            "if __name__ == \"__main__\":\n    main()"
        )));
        assert!(!declares_only(&lines(
            "using (var f = Open()) { f.Write(x); }"
        )));
        for statement in [
            "    package = items[-1] * 1000",
            "from = start",
            "require = false",
        ] {
            assert!(!declares_only(&lines(statement)), "{statement}");
        }
        assert!(declares_only(&lines(
            "package main\nrequire 'json'\nfrom . import x"
        )));
        for behaviour in ["@admin_only", "#[must_use]", "  *n = *n + 1;"] {
            assert!(!removes_only_definitions(&lines(behaviour)), "{behaviour}");
        }
        assert!(removes_only_definitions(&lines(
            "/**\n * Adds.\n */\n@cache\ndef add(a):\n    return a"
        )));
        assert!(!declares_only(&lines(
            "if __name__ == \"__main__\":\n    x = 1\n    run(x)"
        )));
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
