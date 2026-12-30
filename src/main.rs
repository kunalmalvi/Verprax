//! Verprax: break it to believe it.

mod change;
mod classify;
mod diff;
mod engine;
mod git;
mod mutate;
mod report;
mod runner;
mod sandbox;
mod scan;

use engine::Options;
use report::Verdict;
use std::io::{IsTerminal, Read};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

const HELP: &str = "\
verprax: shows which parts of a change your tests actually depend on

USAGE
    verprax [OPTIONS] -- <TEST COMMAND>
    verprax --scan-only [OPTIONS]

    verprax -- pytest -q
    verprax --base main -- npm test
    verprax --build 'npx tsc --noEmit' --html proof.html -- npx vitest run

OPTIONS
    --base <REV>       compare against REV (default: uncommitted work, else the
                       branch's commits since main)
    --build <CMD>      compile or type-check; separates \"needed to build\" from
                       \"proven\" (detected for cargo test and go test)
    --setup <CMD>      run once in each scratch copy, e.g. 'npm ci'
    --link <PATH>      share an ignored file or folder with the scratch copy
                       (node_modules, .venv and venv are shared already)
    --tests <GLOB>     also treat matching paths as tests (repeatable)
    --jobs <N>         run N experiments at once, each in its own copy [1]
    --timeout <SECS>   per command (default: 4x the first run plus 30s, min 60s)
    --fast             no repeat runs and no planted bugs
    --max-probes <N>   blocks to probe [150]
    --max-mutants <N>  bugs to plant in proven lines [40]
    --min-score <PCT>  exit 0 for a PARTIAL result scoring at least PCT
    --allow-behaviour-change
                       the old tests are expected to fail against the new code
    --scan-only        apply the diff rules only; run nothing
    --slim <FILE>      write a patch removing changes the tests do not need
    --html <FILE>      write the proof map as a web page
    --md <FILE>        write a Markdown summary
    --json <FILE>      write the full result as JSON
    --hook             for agent stop hooks: exit 2 with findings on stderr
    -C <DIR>           run in DIR
    -q, --quiet        no progress lines
    -h, --help         show this help
    -V, --version      show the version

EXIT CODES
    0 proven or nothing to prove    1 partial or unproven
    2 review or suspect             3 tests fail
    4 inconclusive                  64 usage or setup error
";

#[derive(Debug, Default)]
struct Outputs {
    html: Option<PathBuf>,
    md: Option<PathBuf>,
    json: Option<PathBuf>,
    slim: Option<PathBuf>,
    min_score: Option<u8>,
    hook: bool,
}

enum Parsed {
    Run(Box<Options>, Outputs),
    Print(String),
}

fn parse(args: &[String]) -> Result<Parsed, String> {
    let mut o = Options {
        dir: PathBuf::from("."),
        base: None,
        command: Vec::new(),
        build: None,
        setup: None,
        links: Vec::new(),
        test_globs: Vec::new(),
        jobs: 1,
        timeout: None,
        fast: false,
        max_probes: 150,
        max_mutants: 40,
        allow_behaviour_change: false,
        scan_only: false,
        slim: false,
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
            "--build" => o.build = Some(value()?),
            "--setup" => o.setup = Some(value()?),
            "--link" => o.links.push(value()?),
            "--tests" => o.test_globs.push(value()?),
            "--jobs" => o.jobs = number(name, &value()?)?,
            "--timeout" => o.timeout = Some(Duration::from_secs(number(name, &value()?)?)),
            "--max-probes" => o.max_probes = number(name, &value()?)?,
            "--max-mutants" => o.max_mutants = number(name, &value()?)?,
            "--min-score" => out.min_score = Some(number(name, &value()?)?),
            "--fast" => o.fast = true,
            "--allow-behaviour-change" => o.allow_behaviour_change = true,
            "--scan-only" => o.scan_only = true,
            "--slim" => {
                out.slim = Some(PathBuf::from(value()?));
                o.slim = true;
            }
            "--html" => out.html = Some(PathBuf::from(value()?)),
            "--md" => out.md = Some(PathBuf::from(value()?)),
            "--json" => out.json = Some(PathBuf::from(value()?)),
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
    if o.command.is_empty() && !o.scan_only {
        return Err("no test command given; try `verprax -- pytest -q` or `verprax --help`".into());
    }
    Ok(Parsed::Run(Box::new(o), out))
}

/// Claude Code sets this when a stop hook has already sent the agent back once.
fn already_continued(payload: &str) -> bool {
    let compact: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("\"stop_hook_active\":true")
}

fn save(path: &PathBuf, content: &[u8]) -> Result<(), String> {
    std::fs::write(path, content).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn run(args: &[String]) -> Result<u8, String> {
    let (options, outputs) = match parse(args)? {
        Parsed::Print(text) => {
            print!("{text}");
            return Ok(0);
        }
        Parsed::Run(options, outputs) => (options, outputs),
    };
    if outputs.hook && !std::io::stdin().is_terminal() {
        let mut payload = String::new();
        let _ = std::io::stdin().take(1 << 20).read_to_string(&mut payload);
        if already_continued(&payload) {
            return Ok(0);
        }
    }
    let (report, patch) = engine::prove(&options)?;
    if let Some(path) = &outputs.html {
        save(path, report.html().as_bytes())?;
    }
    if let Some(path) = &outputs.md {
        save(path, report.markdown().as_bytes())?;
    }
    if let Some(path) = &outputs.json {
        save(path, report.json().as_bytes())?;
    }

    let good_enough = report.verdict == Verdict::Partial
        && matches!((report.score(), outputs.min_score), (Some(s), Some(min)) if s >= min);
    let code = if good_enough {
        0
    } else {
        report.verdict.exit_code()
    };

    if outputs.hook {
        if code == 0 {
            return Ok(0);
        }
        eprintln!("Verprax does not accept this change as done yet.");
        eprintln!("{}", report.terminal(false));
        return Ok(2);
    }
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    print!("{}", report.terminal(color));
    if let Some(path) = &outputs.slim {
        match &patch {
            Some(patch) => {
                save(path, patch)?;
                println!(
                    "\n  {} block(s) are not needed. Review {}, then run `git apply` on it\n  from the repository root.",
                    report.slimmed,
                    path.display()
                );
            }
            None => println!("\n  No slim patch written."),
        }
    }
    Ok(code)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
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
        assert_eq!((o.base.as_deref(), o.jobs), (Some("main"), 4));
        assert_eq!(out.md, Some(PathBuf::from("r.md")));
    }

    #[test]
    fn refuses_bad_input() {
        assert!(parse(&args("--nope -- x")).is_err());
        assert!(parse(&args("--jobs two -- x")).is_err());
        assert!(parse(&[]).is_err());
    }

    #[test]
    fn reads_the_stop_hook_flag() {
        assert!(already_continued("{ \"stop_hook_active\" : true }"));
        assert!(!already_continued("{\"stop_hook_active\":false}"));
    }
}
