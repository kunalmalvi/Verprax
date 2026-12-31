//! Verprax: break it to believe it.

mod change;
mod classify;
mod detect;
mod diff;
mod engine;
mod focus;
mod git;
mod harness;
mod hook;
mod install;
mod json;
mod layout;
mod mutate;
mod page;
mod report;
mod runner;
mod sandbox;
mod scan;

use engine::Options;
use report::Verdict;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const HELP: &str = "\
verprax: breaks your change on purpose to see whether your tests notice

USAGE
    verprax [OPTIONS] [-- <TEST COMMAND>]

    verprax                          finds your test command itself
    verprax -- pytest -q             or give one
    verprax --base main --html proof.html
    verprax init                     make your agents run it before they stop
    verprax init --list              every tool it plugs into

OPTIONS
    --base <REV>       compare against REV (default: everything since your branch
                       left main; on main, the uncommitted work)
    --html <FILE>      write the interactive proof map
    --md <FILE>        write a Markdown summary
    --json <FILE>      write the full result as JSON
    --head <REV>       judge that commit instead of the working tree
    --scan-only        apply the diff rules only; run nothing
    --mark             for agent session-start hooks: remember where it began
    --hook             for agent stop hooks: send unfinished work back
    --for <TOOL>       which agent is asking, so it is answered in its own words
    --min-score <PCT>  exit 0 for a PARTIAL result scoring at least PCT
    --allow-behaviour-change
                       the old tests are expected to fail against the new code
    --refactor         behaviour must not change: accept rewritten code that the
                       tests still pass and that they catch planted bugs in

TUNING (rarely needed)
    --budget <SECS>    stop probing after this long [900, hook mode 480]
    --fast             no repeat runs and no planted bugs
    --jobs <N>         experiments side by side (default: chosen for you)
    --timeout <SECS>   per command (default: 4x the first run plus 30s, min 60s)
    --build <CMD>      compiles your source (found for cargo and go)
    --setup <CMD>      run once in each scratch copy
    --link <PATH>      share an ignored file or folder with the scratch copy
    --tests <GLOB>     also treat matching paths as tests (repeatable)
    -C <DIR>           run in DIR
    -q, --quiet        no progress lines
    -h, --help         show this help
    -V, --version      show the version

EXIT CODES
    0 proven or nothing to prove    1 partial or unproven
    2 review or suspect             3 tests fail
    4 inconclusive                  64 usage or setup error
";

/// A run that never ends helps nobody; what was not reached is reported.
const BUDGET: Duration = Duration::from_secs(900);
/// Under Claude Code's default hook timeout of ten minutes.
const HOOK_BUDGET: Duration = Duration::from_secs(480);

#[derive(Debug, Default)]
struct Outputs {
    html: Option<PathBuf>,
    md: Option<PathBuf>,
    json: Option<PathBuf>,
    mark: bool,
    min_score: Option<u8>,
    hook: bool,
    agent: Option<&'static harness::Tool>,
}

impl Outputs {
    /// Claude Code's answers are the ones most tools understand.
    fn agent(&self) -> &'static harness::Tool {
        self.agent.unwrap_or(&harness::TOOLS[0])
    }
}

enum Parsed {
    Run(Box<Options>, Outputs),
    Print(String),
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut o = Options {
        dir: PathBuf::from("."),
        base: None,
        head: None,
        since: None,
        command: Vec::new(),
        build: None,
        setup: None,
        links: Vec::new(),
        test_globs: Vec::new(),
        jobs: None,
        timeout: None,
        budget: None,
        fast: false,
        allow_behaviour_change: false,
        refactor: false,
        scan_only: false,
        quiet: false,
        last_commit: true,
    };
    let mut out = Outputs::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let (name, inline) = match arg.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or_else(|| format!("{name} needs a value"))
        };
        fn number<T: std::str::FromStr>(name: &str, v: &str) -> Result<T, String> {
            v.parse()
                .map_err(|_| format!("{name}: `{v}` is not a valid number"))
        }
        match name {
            "--" => {
                o.command = it.cloned().collect();
                break;
            }
            "-h" | "--help" => return Ok(Parsed::Print(HELP.to_string())),
            "-V" | "--version" => {
                return Ok(Parsed::Print(format!(
                    "verprax {}\n",
                    env!("CARGO_PKG_VERSION")
                )));
            }
            "--base" => o.base = Some(value()?),
            "--head" => o.head = Some(value()?),
            "--for" => {
                let tool = value()?;
                out.agent =
                    Some(harness::tool(&tool).ok_or_else(|| {
                        format!("unknown tool `{tool}`; see `verprax init --list`")
                    })?);
            }
            "--build" => o.build = Some(value()?),
            "--setup" => o.setup = Some(value()?),
            "--link" => o.links.push(value()?),
            "--tests" => o.test_globs.push(value()?),
            "--jobs" => o.jobs = Some(number(name, &value()?)?),
            "--timeout" => o.timeout = Some(Duration::from_secs(number(name, &value()?)?)),
            "--budget" => o.budget = Some(Duration::from_secs(number(name, &value()?)?)),
            "--min-score" => out.min_score = Some(number(name, &value()?)?),
            "--fast" => o.fast = true,
            "--allow-behaviour-change" => o.allow_behaviour_change = true,
            "--refactor" => o.refactor = true,
            "--scan-only" => o.scan_only = true,
            "--html" => out.html = Some(PathBuf::from(value()?)),
            "--md" => out.md = Some(PathBuf::from(value()?)),
            "--json" => out.json = Some(PathBuf::from(value()?)),
            "--mark" => out.mark = true,
            "--hook" => {
                out.hook = true;
                o.quiet = true;
                o.last_commit = false;
            }
            "-C" => o.dir = PathBuf::from(value()?),
            "-q" | "--quiet" => o.quiet = true,
            other => {
                return Err(format!(
                    "unknown argument `{other}` (put the test command after `--`)"
                ));
            }
        }
    }
    if o.budget.is_none() {
        o.budget = Some(if out.hook { HOOK_BUDGET } else { BUDGET });
    }
    Ok(Parsed::Run(Box::new(o), out))
}

fn save(path: &PathBuf, content: &[u8]) -> Result<(), String> {
    std::fs::write(path, content).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// The hook event an agent tool writes to stdin.
fn stdin_text() -> String {
    let mut text = String::new();
    if !std::io::stdin().is_terminal() {
        let _ = std::io::stdin().take(1 << 20).read_to_string(&mut text);
    }
    text
}

/// Fills in the test command, moving to the folder it belongs to.
fn detect_command(options: &mut Options) -> Result<(), String> {
    let (folder, command) = engine::command_of_commit(options)
        .or_else(|| detect::test_command(&options.dir))
        .ok_or("no test command found; pass one after `--`, for example `verprax -- pytest -q`")?;
    if !options.quiet {
        eprintln!(
            "  · test command: {} (detected; pass your own after `--`)",
            command.join(" ")
        );
    }
    options.dir = folder;
    options.command = command;
    Ok(())
}

/// Some tools open a workspace that holds the repository one level down. With
/// several there is no telling which was worked on, and a home folder is not a
/// workspace.
fn only_repository_in(folder: &Path) -> Option<PathBuf> {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    if home.is_some_and(|h| real(Path::new(&h)) == real(folder)) {
        return None;
    }
    let mut found = std::fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.join(".git").exists());
    let first = found.next()?;
    found.next().is_none().then_some(first)
}

/// A hook can be started from the home folder, a tool's own folder or above the
/// repository. This finds the project from there and from what the tool sent.
/// `false` when there is none.
fn find_project(options: &mut Options, payload: &harness::Payload) -> bool {
    let repo = git::Repo::discover(&options.dir)
        .ok()
        .or_else(|| {
            options.dir = payload.workspace()?;
            git::Repo::discover(&options.dir).ok()
        })
        .or_else(|| {
            options.dir = only_repository_in(&options.dir)?;
            git::Repo::discover(&options.dir).ok()
        });
    let Some(repo) = repo else {
        return false;
    };
    // Antigravity starts hooks in `.agents/`; tests run from the project.
    if repo.prefix.to_string_lossy().starts_with('.') {
        options.dir = repo.root;
    }
    true
}

/// The stop hook: check the work and send it back if something is missing.
fn stop_hook(mut options: Options, outputs: &Outputs) -> Result<u8, String> {
    let agent = outputs.agent();
    let payload = harness::Payload::new(&stdin_text());
    let quiet = || {
        print!("{}", agent.quiet());
        Ok(0)
    };
    // Hooks set up for a whole machine also run where there is nothing to check.
    if payload.cut_short(agent) || !find_project(&mut options, &payload) {
        return quiet();
    }
    if options.command.is_empty()
        && let Err(why) = detect_command(&mut options)
    {
        // Deleting the tests must not be a way out: the diff rules still apply.
        eprintln!("verprax: {why}");
        options.scan_only = true;
    }
    let id = payload.session();
    options.since = hook::since(&options.dir, &id);
    let (folder, state) = engine::fingerprint(&options)?;
    let session = hook::Session::new(folder, id, payload.continued());
    let Some(_lock) = session.lock() else {
        return quiet();
    };
    if session.settled(&state).is_some() {
        return quiet();
    }
    let report = engine::prove(&options)?;
    write_reports(&report, outputs)?;
    if report.only_unfinished() {
        eprintln!("Verprax ran out of time before checking everything; run `verprax` to finish.");
        session.accept(&state);
    } else if accepted(&report, outputs) {
        session.accept(&state);
    } else if session.send_back(&state) {
        let (answer, code) = agent.send_back(&report.instructions());
        print!("{answer}");
        return Ok(code);
    } else {
        eprintln!("Verprax still has findings; letting the agent stop after repeated attempts.");
    }
    quiet()
}

/// The session-start hook. It must never delay or disturb a session.
fn start_hook(mut options: Options, outputs: &Outputs) -> u8 {
    let payload = harness::Payload::new(&stdin_text());
    if find_project(&mut options, &payload) {
        let _ = hook::mark(&options.dir, &payload.session());
    }
    print!("{}", outputs.agent().quiet());
    0
}

fn write_reports(report: &report::Report, outputs: &Outputs) -> Result<(), String> {
    if let Some(path) = &outputs.html {
        save(path, report.html().as_bytes())?;
    }
    if let Some(path) = &outputs.md {
        save(path, report.markdown().as_bytes())?;
    }
    if let Some(path) = &outputs.json {
        save(path, report.json().as_bytes())?;
    }
    Ok(())
}

fn accepted(report: &report::Report, outputs: &Outputs) -> bool {
    report.verdict.exit_code() == 0
        || report.verdict == Verdict::Partial
            && matches!((report.score(), outputs.min_score), (Some(s), Some(min)) if s >= min)
}

fn run(args: &[String]) -> Result<u8, String> {
    if args.first().is_some_and(|a| a == "init") {
        print!("{}", install::run(&PathBuf::from("."), &args[1..])?);
        return Ok(0);
    }
    let (mut options, outputs) = match parse(args)? {
        Parsed::Print(text) => {
            print!("{text}");
            return Ok(0);
        }
        Parsed::Run(options, outputs) => (options, outputs),
    };
    if outputs.mark {
        return Ok(start_hook(*options, &outputs));
    }
    if outputs.hook {
        return stop_hook(*options, &outputs);
    }
    let mut missing = None;
    if options.command.is_empty()
        && !options.scan_only
        && let Err(why) = detect_command(&mut options)
    {
        options.scan_only = true;
        missing = Some(why);
    }
    let report = engine::prove(&options)?;
    // Without tests to run, only the diff rules can still refuse the change.
    if let Some(why) = missing
        && report.verdict != Verdict::Suspect
    {
        return Err(why);
    }
    write_reports(&report, &outputs)?;
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    print!("{}", report.terminal(color));
    Ok(if accepted(&report, &outputs) {
        0
    } else {
        report.verdict.exit_code()
    })
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = run(&args);
    sandbox::cleanup();
    match result {
        Ok(code) => ExitCode::from(code),
        Err(message) => {
            eprintln!("verprax: {message}");
            ExitCode::from(64)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn everything_after_the_separator_is_the_command() {
        let Ok(Parsed::Run(o, out)) =
            parse(&args("--base=main --jobs 4 --md r.md -- pytest --jobs=2"))
        else {
            panic!("should parse");
        };
        assert_eq!(o.command, args("pytest --jobs=2"));
        assert_eq!((o.base.as_deref(), o.jobs), (Some("main"), Some(4)));
        assert_eq!(out.md, Some(PathBuf::from("r.md")));
    }

    #[test]
    fn refuses_bad_input() {
        assert!(parse(&args("--nope -- x")).is_err());
        assert!(parse(&args("--jobs two -- x")).is_err());
        assert!(parse(&args("--budget -- x")).is_err());
    }
}
