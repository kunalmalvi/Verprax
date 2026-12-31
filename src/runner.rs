//! Runs a test or build command with a timeout and captured output.

use crate::git::GIT_ENV;
use crate::sandbox::{self, Sandbox};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Outcome {
    pub passed: bool,
    pub code: Option<i32>,
    pub timed_out: bool,
    /// Stopped by the time budget, not by the command's own limit.
    pub cut: bool,
    pub tail: String,
    pub duration: Duration,
}

impl Outcome {
    pub fn failed(tail: String) -> Self {
        Self {
            passed: false,
            code: None,
            timed_out: false,
            cut: false,
            tail,
            duration: Duration::ZERO,
        }
    }

    /// Not started because the budget was already spent.
    pub fn cut() -> Self {
        Self {
            timed_out: true,
            cut: true,
            ..Self::failed(String::new())
        }
    }
}

/// A command line for `--build` and `--setup`, which are single strings.
pub fn shell(line: &str) -> Vec<String> {
    let (sh, flag) = if cfg!(windows) {
        ("cmd", "/C")
    } else {
        ("sh", "-c")
    };
    vec![sh.to_string(), flag.to_string(), line.to_string()]
}

fn environment(command: &mut Command, sandbox: &Sandbox) {
    for var in GIT_ENV {
        command.env_remove(var);
    }
    // A shared Cargo target directory could hand one experiment another's build.
    command.env_remove("CARGO_TARGET_DIR");
    command.env_remove("CARGO_BUILD_TARGET_DIR");
    // Put the scratch copy ahead of any installed copy of the project, and do not
    // let Python reuse bytecode from an earlier experiment.
    let mut paths = sandbox.python_paths.clone();
    for base in [&sandbox.cwd, &sandbox.dir] {
        paths.push(base.clone());
        if base.join("src").is_dir() {
            paths.push(base.join("src"));
        }
    }
    paths.dedup();
    if let Some(existing) = std::env::var_os("PYTHONPATH") {
        paths.extend(std::env::split_paths(&existing));
    }
    if let Ok(joined) = std::env::join_paths(paths) {
        command.env("PYTHONPATH", joined);
    }
    command.env("PYTHONDONTWRITEBYTECODE", "1");
}

/// `(pid, parent pid)` of every process: from /proc on Linux, else from `ps`.
fn process_table() -> Vec<(u32, u32)> {
    if let Ok(entries) = std::fs::read_dir("/proc") {
        let table: Vec<(u32, u32)> = entries
            .filter_map(|e| {
                let pid: u32 = e.ok()?.file_name().to_str()?.parse().ok()?;
                let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
                // The name field may contain spaces, so parse from its closing paren.
                let parent = stat.rsplit_once(')')?.1.split_whitespace().nth(1)?;
                Some((pid, parent.parse().ok()?))
            })
            .collect();
        if !table.is_empty() {
            return table;
        }
    }
    let Ok(ps) = Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&ps.stdout)
        .lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}

/// Stops whatever is left of a command's process group, so that nothing a test
/// started outlives it.
#[cfg(unix)]
fn end_group(id: u32) {
    let _ = Command::new("sh")
        .args(["-c", "kill -s KILL -- \"-$1\" 2>/dev/null", "sh"])
        .arg(id.to_string())
        .stdin(Stdio::null())
        .status();
}

#[cfg(not(unix))]
fn end_group(_id: u32) {}

/// Kills the command and everything it started.
fn kill_tree(child: &mut Child) {
    let root = child.id();
    if cfg!(windows) {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &root.to_string()])
            .output();
    } else {
        let table = process_table();
        let mut family = vec![root];
        let mut i = 0;
        while i < family.len() {
            let parent = family[i];
            family.extend(table.iter().filter(|(_, p)| *p == parent).map(|(c, _)| *c));
            i += 1;
        }
        let _ = Command::new("kill")
            .arg("-KILL")
            .args(family.iter().map(u32::to_string))
            .output();
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn tail(sandbox: &Sandbox) -> String {
    let mut bytes = Vec::new();
    if let Ok(mut f) = File::open(&sandbox.log) {
        let len = f.seek(SeekFrom::End(0)).unwrap_or(0);
        let _ = f.seek(SeekFrom::Start(len.saturating_sub(3000)));
        let _ = f.read_to_end(&mut bytes);
    }
    // Report paths relative to the project, not to the scratch copy.
    String::from_utf8_lossy(&bytes).replace(&format!("{}/", sandbox.dir.display()), "")
}

pub fn run(argv: &[String], sandbox: &Sandbox, timeout: Duration) -> Result<Outcome, String> {
    let program = argv.first().ok_or("empty command")?;
    let spawn = |program: &str| -> std::io::Result<Child> {
        let log = File::create(&sandbox.log)?;
        let errors = log.try_clone()?;
        // `./run.sh` must mean the scratch copy's script, on every platform.
        let path = Path::new(program);
        let mut command = if path.is_relative() && path.components().count() > 1 {
            Command::new(sandbox.cwd.join(path))
        } else {
            Command::new(program)
        };
        command
            .args(&argv[1..])
            .current_dir(&sandbox.cwd)
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(errors);
        environment(&mut command, sandbox);
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        command.spawn()
    };
    let started = Instant::now();
    let mut child = match spawn(program) {
        // `npm`, `npx` and friends are batch files on Windows.
        Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::NotFound => {
            spawn(&format!("{program}.cmd"))
        }
        other => other,
    }
    .map_err(|e| format!("cannot run `{program}`: {e}"))?;
    let id = child.id();
    sandbox::track_group(id, true);
    let mut nap = Duration::from_millis(2);
    let (status, timed_out) = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break (Some(status), false);
        }
        if started.elapsed() >= timeout {
            kill_tree(&mut child);
            break (None, true);
        }
        std::thread::sleep(nap);
        nap = (nap * 2).min(Duration::from_millis(50));
    };
    end_group(id);
    sandbox::track_group(id, false);
    Ok(Outcome {
        passed: status.is_some_and(|s| s.success()),
        code: status.and_then(|s| s.code()),
        timed_out,
        cut: false,
        tail: tail(sandbox),
        duration: started.elapsed(),
    })
}
