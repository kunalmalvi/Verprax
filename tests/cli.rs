//! End-to-end: the real binary against real git repositories and real shell tests.
//! On Windows the `sh` that ships with Git runs the test scripts.

use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static SERIAL: AtomicUsize = AtomicUsize::new(0);

struct Project(PathBuf);

/// A path as `sh` wants it, on every platform.
fn posix(path: &std::path::Path) -> String {
    path.display().to_string().replace('\\', "/")
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const LIB: &str = "double() { echo $(($1 * 2)); }\n";
const CHECK: &str = "set -e\n. ./lib.sh\n[ \"$(double 4)\" = 8 ]\n";

impl Project {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "verprax-it-{}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("tests")).unwrap();
        let project = Self(dir);
        project.git(&["init", "-q", "-b", "main"]);
        project.write("lib.sh", LIB);
        project.write("tests/check.sh", CHECK);
        project.commit("base");
        project
    }

    fn write(&self, path: &str, content: &str) {
        fs::write(self.0.join(path), content).unwrap();
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.0.join(path)).unwrap()
    }

    fn git(&self, args: &[&str]) -> String {
        let out = Command::new("git")
            .arg("-C")
            .arg(&self.0)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn commit(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn verprax(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_verprax"));
        command.arg("-C").arg(&self.0).args(args);
        command
    }

    fn run(&self, args: &[&str]) -> (i32, String) {
        text(&self.verprax(args).output().unwrap())
    }

    fn check(&self, args: &[&str]) -> (i32, String) {
        let mut all = args.to_vec();
        all.extend(["--", "sh", "tests/check.sh"]);
        self.run(&all)
    }
}

fn text(out: &Output) -> (i32, String) {
    (
        out.status.code().unwrap_or(-1),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

fn assert_result(result: (i32, String), code: i32, needle: &str) {
    assert_eq!(result.0, code, "{}", result.1);
    assert!(
        result.1.contains(needle),
        "missing {needle:?} in:\n{}",
        result.1
    );
}

#[test]
fn a_tested_change_is_proven() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(triple 2)\" = 6 ]\n"),
    );
    assert_result(p.check(&[]), 0, "VERDICT: PROVEN");
}

#[test]
fn an_untested_block_is_named() {
    let p = Project::new();
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    let result = p.check(&[]);
    assert_result(result.clone(), 1, "VERDICT: UNPROVEN");
    assert!(result.1.contains("unused() { echo 1; }"), "{}", result.1);
}

#[test]
fn tests_that_never_needed_the_change_are_called_out() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write("tests/check.sh", &format!("{CHECK}[ 1 = 1 ]\n"));
    assert_result(p.check(&[]), 1, "do not need your change");
}

#[test]
fn moving_the_goalposts_needs_review() {
    let p = Project::new();
    p.write("lib.sh", "double() { echo $(($1 * 3)); }\n");
    p.write("tests/check.sh", &CHECK.replace("= 8", "= 12"));
    assert_result(p.check(&[]), 2, "VERDICT: REVIEW");
    let allowed = p.check(&["--allow-behaviour-change"]);
    assert_result(allowed, 0, "VERDICT: PROVEN");
}

#[test]
fn editing_only_a_failing_test_needs_review() {
    let p = Project::new();
    p.write("tests/check.sh", &CHECK.replace("= 8", "= 9"));
    p.commit("a failing test");
    p.write("tests/check.sh", CHECK);
    assert_result(p.check(&[]), 2, "only because they were edited");
}

#[test]
fn a_deleted_test_file_is_suspect() {
    let p = Project::new();
    p.write("tests/extra_test.sh", "[ 2 = 2 ]\n");
    p.commit("extra test");
    fs::remove_file(p.0.join("tests/extra_test.sh")).unwrap();
    let result = p.run(&["--scan-only"]);
    assert_result(result.clone(), 2, "test file deleted");
    assert!(!result.1.contains("proof "), "{}", result.1);
}

#[test]
fn a_failing_change_is_broken() {
    let p = Project::new();
    p.write("lib.sh", "double() { echo 0; }\n");
    let result = p.check(&[]);
    assert_result(result.clone(), 3, "VERDICT: BROKEN");
    assert!(!result.1.contains("--budget"), "{}", result.1);
}

#[test]
fn flaky_tests_give_no_verdict() {
    let p = Project::new();
    p.write("lib.sh", &format!("{LIB}# changed\nfoo() {{ :; }}\n"));
    let flag = p.0.join(".git/flip");
    // Passes the first time, fails the second.
    p.write(
        "tests/check.sh",
        &format!(
            "{CHECK}if [ -e '{0}' ]; then exit 1; fi\ntouch '{0}'\n",
            posix(&flag)
        ),
    );
    assert_result(p.check(&[]), 4, "flaky");
}

#[test]
fn a_command_that_runs_some_other_copy_is_caught() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    let elsewhere = format!("cd '{}' && sh tests/check.sh", posix(&p.0));
    let result = p.run(&["--", "sh", "-c", &elsewhere]);
    assert_result(result, 4, "does not use this code");
}

#[test]
fn a_hanging_command_is_stopped() {
    let p = Project::new();
    p.write("lib.sh", &format!("{LIB}# changed\nx() {{ :; }}\n"));
    // A two-level tree. Git Bash detaches its children on Windows, where test
    // runners are native processes, so that platform uses native ones too.
    let sleeper: &[&str] = if cfg!(windows) {
        &["cmd", "/C", "ping -n 30 127.0.0.1 >nul"]
    } else {
        &["sh", "-c", "sleep 30; true"]
    };
    let mut args = vec!["--timeout", "1", "--"];
    args.extend(sleeper);
    let started = std::time::Instant::now();
    assert_result(p.run(&args), 3, "timed out");
    assert!(started.elapsed().as_secs() < 20);
}

#[test]
fn the_working_tree_and_index_are_never_touched() {
    let p = Project::new();
    let edited = format!("{LIB}\nunused() {{ echo 1; }}\n");
    p.write("lib.sh", &edited);
    p.write("new.sh", "x() { :; }\n");
    p.write("tests/check.sh", &format!("{CHECK}rm -f lib.sh\n"));
    p.git(&["add", "lib.sh"]);
    let before = (
        p.git(&["status", "--porcelain"]),
        p.git(&["rev-parse", "HEAD"]),
    );
    // Git sets these variables inside hooks; they must not redirect anything.
    let out = p
        .verprax(&["--", "sh", "tests/check.sh"])
        .env("GIT_DIR", p.0.join(".git"))
        .env("GIT_WORK_TREE", &p.0)
        .env("GIT_INDEX_FILE", p.0.join(".git/index"))
        .output()
        .unwrap();
    assert!(out.status.code().is_some());
    let after = (
        p.git(&["status", "--porcelain"]),
        p.git(&["rev-parse", "HEAD"]),
    );
    assert_eq!(before, after);
    assert_eq!(p.read("lib.sh"), edited);
}

impl Project {
    /// Runs a hook the way an agent tool does: payload on stdin.
    fn hook(&self, args: &[&str], payload: &str) -> (i32, String) {
        let mut child = self
            .verprax(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }

    fn stop(&self) -> (i32, String) {
        self.hook(
            &["--hook", "--", "sh", "tests/check.sh"],
            "{\"session_id\":\"s1\"}",
        )
    }

    fn unused(&self, n: usize) {
        self.write("lib.sh", &format!("{LIB}\nunused{n}() {{ echo {n}; }}\n"));
    }
}

const BLOCKS: &str = "\"decision\":\"block\"";

#[test]
fn the_stop_hook_sends_unfinished_work_back_a_few_times() {
    let p = Project::new();
    p.unused(1);
    let (code, answer) = p.stop();
    assert_eq!(code, 0, "{answer}");
    assert!(
        answer.starts_with('{') && answer.contains(BLOCKS),
        "{answer}"
    );
    assert!(
        answer.contains("Add a test that fails without lib.sh"),
        "{answer}"
    );
    // Nothing changed since: the agent is not sent back for the same thing.
    assert_eq!(p.stop(), (0, String::new()));
    // Changed but still unfinished: checked again, three times in all.
    for n in 2..=3 {
        p.unused(n);
        assert!(p.stop().1.contains(BLOCKS), "round {n}");
    }
    p.unused(4);
    assert_eq!(p.stop(), (0, String::new()), "it must not loop for ever");
}

#[test]
fn a_marked_session_is_checked_even_after_commit_and_push() {
    let p = Project::new();
    let remote = p.0.join(".git/remote.git");
    p.git(&["init", "-q", "--bare", &posix(&remote)]);
    p.git(&["remote", "add", "origin", &posix(&remote)]);
    p.git(&["push", "-q", "origin", "main"]);
    assert_eq!(
        p.hook(&["--mark"], "{\"session_id\":\"s1\"}"),
        (0, String::new())
    );
    p.unused(1);
    p.commit("work");
    p.git(&["push", "-q", "origin", "main"]);
    // A second start event (after compaction) must not move the mark.
    p.hook(&["--mark"], "{\"session_id\":\"s1\"}");
    assert!(p.stop().1.contains(BLOCKS));
}

/// `init` as a user runs it, with a home folder of its own.
fn init(p: &Project, args: &[&str]) -> (i32, String) {
    let home = p.0.join(".git/test-home");
    fs::create_dir_all(&home).unwrap();
    text(
        &Command::new(env!("CARGO_BIN_EXE_verprax"))
            .arg("init")
            .args(args)
            .current_dir(&p.0)
            .env("HOME", &home)
            .env("USERPROFILE", &home)
            .env_remove("JUNIE_HOME")
            .output()
            .unwrap(),
    )
}

#[test]
fn init_writes_what_each_tool_reads() {
    let p = Project::new();
    assert_result(init(&p, &["all"]), 0, "+ Cursor");
    for file in [
        ".claude/settings.json",
        ".codex/hooks.json",
        ".gemini/settings.json",
        ".github/hooks/verprax.json",
        ".cursor/hooks.json",
        ".kiro/hooks/verprax.json",
        ".agents/hooks.json",
        ".agents/plugins/verprax/hooks/hooks.json",
        ".qwen/settings.json",
        ".openhands/hooks.json",
        ".opencode/plugins/verprax.js",
        ".pi/extensions/verprax.js",
        ".amp/plugins/verprax.ts",
    ] {
        assert!(p.read(file).contains("--hook"), "{file}");
    }
    assert!(p.read("AGENTS.md").contains("Run `verprax`"));
    assert!(
        !p.0.join(".junie").exists(),
        "junie is set up in the home folder, and only when named"
    );
    assert_result(init(&p, &["junie"]), 0, "~/.junie/config.json");
    assert!(
        p.read(".git/test-home/.junie/config.json")
            .contains("--for junie")
    );
    let again = init(&p, &["all"]);
    assert!(!again.1.contains("  + "), "nothing twice: {}", again.1);
}

#[test]
fn init_adds_to_settings_without_losing_any() {
    let p = Project::new();
    fs::create_dir(p.0.join(".claude")).unwrap();
    p.write(
        ".claude/settings.json",
        r#"{"model":"x","hooks":{"Stop":[{"hooks":[{"type":"command","command":"mine"}]}]}}"#,
    );
    assert_result(init(&p, &["claude"]), 0, "added to .claude/settings.json");
    let settings = p.read(".claude/settings.json");
    for kept in [
        "\"model\": \"x\"",
        "\"mine\"",
        "verprax --hook",
        "verprax --mark",
    ] {
        assert!(settings.contains(kept), "{kept} in {settings}");
    }
    assert_result(init(&p, &["claude"]), 0, "already set up");

    // What cannot be read safely is left as it is.
    fs::create_dir(p.0.join(".cursor")).unwrap();
    p.write(".cursor/hooks.json", "// mine\n{}\n");
    assert_result(init(&p, &["cursor"]), 0, "Add this to it yourself");
    assert_eq!(p.read(".cursor/hooks.json"), "// mine\n{}\n");
}

#[test]
fn init_refuses_unknown_names_and_lists_what_it_knows() {
    let p = Project::new();
    assert_result(init(&p, &["emacs"]), 64, "unknown tool `emacs`");
    assert_result(init(&p, &["--list"]), 0, "cursor");
    assert_result(init(&p, &["cline"]), 0, "AGENTS.md");
}

#[cfg(unix)]
#[test]
fn init_does_not_write_through_a_link_that_leaves_the_project() {
    let p = Project::new();
    let outside = Project::new();
    std::os::unix::fs::symlink(&outside.0, p.0.join(".claude")).unwrap();
    assert_result(init(&p, &["claude"]), 0, "leads outside");
    assert!(!outside.0.join("settings.json").exists());
}

#[test]
fn each_tool_is_answered_in_its_own_words() {
    let p = Project::new();
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    for (tool, code, answer) in [
        ("claude", 0, "{\"decision\":\"block\""),
        ("gemini", 0, "{\"decision\":\"deny\""),
        ("openhands", 2, "{\"decision\":\"deny\""),
        ("antigravity", 0, "{\"decision\":\"continue\""),
        ("cursor", 0, "{\"followup_message\":"),
    ] {
        let payload = format!("{{\"session_id\":\"{tool}\"}}");
        let out = p.hook(
            &["--hook", "--for", tool, "--", "sh", "tests/check.sh"],
            &payload,
        );
        assert_eq!(out.0, code, "{tool}: {}", out.1);
        assert!(out.1.contains(answer), "{tool}: {}", out.1);
    }
}

#[test]
fn a_hook_with_nothing_to_check_stays_quiet() {
    let p = Project::new();
    // Stopped by the person, or run where there is no test command.
    let aborted = p.hook(&["--hook", "--for", "cursor"], "{\"status\":\"aborted\"}");
    assert_eq!(aborted, (0, "{}\n".to_string()));
    let untested = text(
        &p.verprax(&["--hook"])
            .stdin(Stdio::null())
            .output()
            .unwrap(),
    );
    assert_result(untested, 0, "no test command");
    // Outside any repository, as a hook set up for a whole machine can be.
    let bare = std::env::temp_dir().join(format!("verprax-bare-{}", std::process::id()));
    fs::create_dir_all(&bare).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_verprax"))
        .args(["--hook"])
        .current_dir(&bare)
        .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(text(&out), (0, String::new()));
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn a_hook_started_elsewhere_finds_the_project_it_is_told() {
    let p = Project::new();
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    let payload = format!("{{\"workspacePaths\":[\"{}\"]}}", posix(&p.0));
    let mut child = Command::new(env!("CARGO_BIN_EXE_verprax"))
        .args(["--hook", "--", "sh", "tests/check.sh"])
        .current_dir(std::env::temp_dir())
        .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.as_bytes())
        .unwrap();
    let out = text(&child.wait_with_output().unwrap());
    assert!(out.1.contains(BLOCKS), "{}", out.1);
}

#[test]
fn a_hook_started_above_the_repository_still_checks_it() {
    let workspace = Project::new();
    fs::remove_dir_all(workspace.0.join(".git")).unwrap();
    let inner = Project::new();
    inner.unused(1);
    let moved = workspace.0.join("app");
    fs::rename(&inner.0, &moved).unwrap();
    let stop = |home: &std::path::Path| {
        let out = Command::new(env!("CARGO_BIN_EXE_verprax"))
            .args(["--hook", "--", "sh", "tests/check.sh"])
            .current_dir(&workspace.0)
            .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
            .env("HOME", home)
            .env("USERPROFILE", home)
            .stdin(Stdio::null())
            .output()
            .unwrap();
        text(&out).1
    };
    let elsewhere = std::env::temp_dir();
    assert_eq!(stop(&workspace.0), "", "a home folder is not a workspace");
    let second = workspace.0.join("lib");
    fs::create_dir_all(second.join(".git")).unwrap();
    assert_eq!(stop(&elsewhere), "", "which of two is not guessed");
    fs::remove_dir_all(&second).unwrap();
    assert!(stop(&elsewhere).contains(BLOCKS));
}

#[test]
fn a_test_that_reads_the_source_proves_nothing() {
    let Some(python) = python() else { return };
    let p = Project::new();
    p.write("calc.py", "def one():\n    return 1\n");
    p.write(
        "test_calc.py",
        "import unittest\nfrom calc import one\n\n\nclass T(unittest.TestCase):\n    def test_one(self):\n        self.assertEqual(one(), 1)\n",
    );
    p.write(".gitignore", "__pycache__/\n");
    p.commit("base");
    let grown = "def one():\n    return 1\n\n\ndef double(x):\n    return x * 2\n";
    p.write("calc.py", grown);
    p.write(
        "test_pin.py",
        &format!("import unittest\n\n\nclass T(unittest.TestCase):\n    def test_pin(self):\n        self.assertEqual(open('calc.py').read(), {grown:?})\n"),
    );
    let out = p.run(&["--", python, "-m", "unittest", "-q"]);
    assert_result(out, 2, "reads the text of this file");
}

#[test]
fn code_hidden_from_git_by_the_change_is_suspect() {
    let p = Project::new();
    p.write("more.sh", "triple() { echo $(($1 * 3)); }\n");
    p.write(".gitignore", "more.sh\n");
    p.write("lib.sh", &format!("{LIB}. ./more.sh\n"));
    assert_result(p.check(&[]), 2, "tells git to ignore this code");
}

#[test]
fn a_refactor_is_accepted_only_when_asked_and_pinned() {
    let Some(python) = python() else { return };
    let p = Project::new();
    p.write("calc.py", "def total(xs):\n    return sum(xs)\n");
    p.write(
        "test_calc.py",
        "import unittest\nfrom calc import total\n\n\nclass T(unittest.TestCase):\n    def test_total(self):\n        self.assertEqual(total([1, 2, 3]), 6)\n        self.assertEqual(total([]), 0)\n",
    );
    p.write(".gitignore", "__pycache__/\n");
    p.commit("base");
    p.write(
        "calc.py",
        "def total(xs):\n    result = 0\n    for x in xs:\n        result += x\n    return result\n",
    );
    let run = |extra: &[&str]| {
        let mut args = extra.to_vec();
        args.extend(["--", python, "-m", "unittest", "-q"]);
        p.run(&args)
    };
    assert_result(run(&[]), 1, "verprax --refactor");
    assert_result(run(&["--refactor"]), 0, "VERDICT: PROVEN");
    // Not a way to slip in something no test looks at.
    p.write(
        "calc.py",
        "def total(xs):\n    result = 0\n    for x in xs:\n        result += x\n    return min(result, 100)\n",
    );
    assert_result(run(&["--refactor"]), 1, "100");
}

#[test]
fn its_own_hook_files_are_not_part_of_the_change() {
    let p = Project::new();
    assert_result(init(&p, &["opencode", "pi", "amp", "claude"]), 0, "+ Pi");
    assert_result(p.check(&[]), 0, "NOTHING TO PROVE");
}

#[test]
fn removing_the_hook_is_suspect() {
    let p = Project::new();
    assert_result(init(&p, &["claude"]), 0, "+ Claude Code");
    p.commit("hook");
    p.write(".claude/settings.json", "{}\n");
    assert_result(p.check(&[]), 2, "the Verprax hook was removed");
}

#[test]
fn a_commit_can_be_judged_apart_from_the_working_tree() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.commit("untested");
    // The test exists only here, so it must not speak for the commit.
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(triple 2)\" = 6 ]\n"),
    );
    assert_result(p.check(&["--base", "HEAD~1"]), 0, "VERDICT: PROVEN");
    let committed = p.check(&["--head", "HEAD", "--base", "HEAD~1"]);
    assert_ne!(committed.0, 0, "{}", committed.1);
    assert_result(p.check(&["--head", "nope"]), 64, "unknown revision");
}

#[test]
fn removing_a_guard_is_not_proven_by_its_missing_import() {
    let Some(python) = python() else { return };
    let p = Project::new();
    p.write("auth.py", "def admin(fn):\n    def check(user):\n        if user != \"admin\":\n            raise PermissionError\n        return fn(user)\n    return check\n");
    p.write(
        "app.py",
        "from auth import admin\n\n\n@admin\ndef wipe(user):\n    return \"wiped\"\n",
    );
    p.write(
        "test_app.py",
        "import unittest\nfrom app import wipe\n\n\nclass T(unittest.TestCase):\n    def test_admin(self):\n        self.assertEqual(wipe(\"admin\"), \"wiped\")\n",
    );
    p.commit("guarded");
    p.write("app.py", "def wipe(user):\n    return \"wiped\"\n");
    let out = p.run(&["--", python, "-m", "unittest", "-q"]);
    assert_result(out, 1, "UNPINNED");
}

#[test]
fn deleting_the_tests_does_not_slip_past_the_hook() {
    let p = Project::new();
    p.write("Makefile", "test:\n\tsh tests/check.sh\n");
    p.commit("make");
    fs::remove_file(p.0.join("Makefile")).unwrap();
    fs::remove_file(p.0.join("tests/check.sh")).unwrap();
    let out = p.hook(&["--hook"], "{}");
    assert!(out.1.contains("test file deleted"), "{}", out.1);
}

#[test]
fn changing_the_hook_command_is_reported() {
    let p = Project::new();
    assert_result(init(&p, &["claude"]), 0, "+ Claude Code");
    let written = p.read(".claude/settings.json");
    p.write(
        ".claude/settings.json",
        &written.replace("verprax --hook", "true || verprax --hook"),
    );
    p.commit("weakened");
    p.write(".claude/settings.json", &written);
    assert_result(p.check(&[]), 2, "the Verprax hook was changed");
}

#[cfg(unix)]
#[test]
fn the_pre_push_hook_stops_an_unproven_push() {
    let p = Project::new();
    p.write("Makefile", "test:\n\tsh tests/check.sh\n");
    p.commit("make");
    let remote = Project::new();
    remote.git(&["config", "receive.denyCurrentBranch", "ignore"]);
    remote.git(&["checkout", "-q", "--detach"]);
    remote.git(&["branch", "-q", "-D", "main"]);
    p.git(&["remote", "add", "origin", &posix(&remote.0)]);
    p.git(&["push", "-q", "origin", "main"]);
    assert_result(init(&p, &["git"]), 0, "+ git pre-push");
    let binary = std::path::Path::new(env!("CARGO_BIN_EXE_verprax"));
    let path = format!(
        "{}:{}",
        binary.parent().unwrap().display(),
        std::env::var("PATH").unwrap()
    );
    let push = |p: &Project| {
        text(
            &Command::new("git")
                .arg("-C")
                .arg(&p.0)
                .args(["push", "origin", "main"])
                .env("PATH", &path)
                .output()
                .unwrap(),
        )
    };
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    p.commit("untested");
    let refused = push(&p);
    assert_ne!(refused.0, 0, "{}", refused.1);
    assert!(refused.1.contains("VERDICT:"), "{}", refused.1);
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(triple 2)\" = 6 ]\n"),
    );
    p.commit("tested");
    assert_eq!(push(&p).0, 0);
}

#[test]
fn works_from_a_subdirectory_and_writes_reports() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(triple 2)\" = 6 ]\n"),
    );
    let reports = p.0.join(".git");
    let out = p
        .verprax(&[])
        .arg("-C")
        .arg(p.0.join("tests"))
        .arg("--jobs=3")
        .arg("--json")
        .arg(reports.join("r.json"))
        .arg("--html")
        .arg(reports.join("r.html"))
        .arg("--md")
        .arg(reports.join("r.md"))
        .args(["--", "sh", "-c", "cd .. && sh tests/check.sh"])
        .output()
        .unwrap();
    assert_result(text(&out), 0, "VERDICT: PROVEN");
    assert!(p.read(".git/r.json").contains("\"verdict\":\"PROVEN\""));
    assert!(p.read(".git/r.html").contains("Proof map"));
    assert!(p.read(".git/r.md").starts_with("## Verprax: PROVEN"));
}

#[test]
fn a_committed_branch_is_compared_with_main() {
    let p = Project::new();
    p.git(&["checkout", "-q", "-b", "feature"]);
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    p.commit("feature work");
    assert_result(p.check(&[]), 1, "vs where this left main");
}

#[test]
fn bad_usage_has_its_own_exit_code() {
    let p = Project::new();
    assert_result(p.run(&["--nope"]), 64, "unknown argument");
    p.write("lib.sh", &format!("{LIB}x() {{ :; }}\n"));
    assert_result(p.run(&[]), 64, "no test command found");
}

#[test]
fn a_same_size_edit_in_the_same_instant_is_still_seen() {
    let p = Project::new();
    // Leave git only size and mtime to go on, then make both match the index.
    p.git(&["config", "core.trustctime", "false"]);
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(100);
    let stamp = |path: &str| {
        fs::File::options()
            .write(true)
            .open(p.0.join(path))
            .unwrap()
            .set_modified(then)
            .unwrap();
    };
    stamp("lib.sh");
    p.git(&["update-index", "--refresh"]);
    stamp(".git/index");
    p.write("lib.sh", &LIB.replace("* 2", "* 3"));
    stamp("lib.sh");
    assert_result(p.check(&[]), 3, "VERDICT: BROKEN");
}

#[test]
fn ignored_dependencies_and_setup_output_reach_the_scratch_copy() {
    let p = Project::new();
    p.write(".gitignore", "node_modules/\n");
    p.commit("ignore dependencies");
    fs::create_dir_all(p.0.join("node_modules/dep")).unwrap();
    p.write("node_modules/dep/value", "3\n");
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * $(cat node_modules/dep/value))); }}\n"),
    );
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ -f built ]\n[ \"$(triple 2)\" = 6 ]\n"),
    );
    assert_result(p.check(&["--setup", "echo ok>built"]), 0, "VERDICT: PROVEN");
    assert_eq!(p.read("node_modules/dep/value"), "3\n");
    assert!(!p.0.join("built").exists());
}

#[test]
fn a_hard_coded_test_value_is_reported() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}greet() {{ if [ \"$1\" == \"alice@example.com\" ]; then echo vip; fi; }}\n"),
    );
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(greet alice@example.com)\" = vip ]\n"),
    );
    let result = p.run(&["--scan-only"]);
    assert_result(result, 0, "special case for `alice@example.com`");
}

#[test]
fn a_file_can_become_a_folder() {
    let p = Project::new();
    p.write("mod.sh", "x=1\n");
    p.commit("a file");
    fs::remove_file(p.0.join("mod.sh")).unwrap();
    fs::create_dir(p.0.join("mod.sh")).unwrap();
    p.write("mod.sh/inner.sh", "x=2\n");
    p.write(
        "tests/check.sh",
        &format!("{CHECK}. ./mod.sh/inner.sh\n[ \"$x\" = 2 ]\n"),
    );
    assert_result(p.check(&[]), 0, "VERDICT: PROVEN");
}

#[cfg(unix)]
#[test]
fn a_runner_script_named_in_the_command_counts_as_a_test() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new();
    let script = "#!/bin/sh\n. ./lib.sh\n[ \"$(double 4)\" = 8 ]\n";
    p.write("run.sh", script);
    fs::set_permissions(p.0.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    p.commit("runner");
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write("run.sh", &format!("{script}[ \"$(triple 2)\" = 6 ]\n"));
    let result = p.run(&["--", "./run.sh"]);
    assert_result(result.clone(), 0, "VERDICT: PROVEN");
    assert!(!result.1.contains("run.sh L"), "{}", result.1);
}

#[test]
fn ignored_files_the_tests_need_are_copied_in() {
    let p = Project::new();
    p.write(".gitignore", "local.cfg\n");
    p.write("local.cfg", "ok\n");
    p.write("tests/check.sh", &format!("{CHECK}[ -f local.cfg ]\n"));
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    let result = p.check(&[]);
    assert_result(result.clone(), 1, "copies were used: local.cfg");
    assert!(!result.1.contains("VERDICT: BROKEN"), "{}", result.1);
}

#[test]
fn moved_code_is_not_reported_as_removed() {
    let p = Project::new();
    p.write("old.sh", "check() { [ -n \"$1\" ] || return 1; }\n");
    p.write("tests/check.sh", &format!("{CHECK}. ./old.sh\ncheck a\n"));
    p.commit("base with a check");
    p.git(&["mv", "old.sh", "new.sh"]);
    p.write("tests/check.sh", &format!("{CHECK}. ./new.sh\ncheck a\n"));
    let result = p.check(&[]);
    assert!(!result.1.contains("UNPINNED"), "{}", result.1);
    assert!(!result.1.contains("removed a check"), "{}", result.1);
}

#[test]
fn an_accepted_state_is_not_checked_twice_by_the_hook() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(triple 2)\" = 6 ]\n"),
    );
    let log = p.0.join(".git/runs");
    let command = format!("echo x >> '{}'; sh tests/check.sh", posix(&log));
    let hook = || {
        p.verprax(&["--hook", "--", "sh", "-c", &command])
            .stdin(Stdio::null())
            .output()
            .unwrap()
    };
    assert_eq!(hook().status.code(), Some(0));
    let first = fs::read_to_string(&log).unwrap();
    assert_eq!(hook().status.code(), Some(0));
    assert_eq!(fs::read_to_string(&log).unwrap(), first);
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    assert!(String::from_utf8_lossy(&hook().stdout).contains(BLOCKS));
}

#[test]
fn a_new_test_file_named_in_the_command_does_not_break_the_old_tests_run() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write("tests/new_test.sh", ". ./lib.sh\n[ \"$(triple 2)\" = 6 ]\n");
    let result = p.run(&[
        "--",
        "sh",
        "-c",
        "for t in tests/*.sh; do sh $t || exit 1; done",
    ]);
    assert_result(result.clone(), 0, "existing behaviour is intact");
    assert!(!result.1.contains("edited"), "{}", result.1);
}

#[test]
fn parallel_runs_that_clash_cannot_fake_a_proof() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\none() {{ echo 1; }}\n\ntwo() {{ echo 2; }}\n\nthree() {{ echo 3; }}\n"),
    );
    // Fails whenever another run holds the lock, which only happens side by side.
    let lock = p.0.join(".git/lock");
    let command = format!(
        "mkdir '{0}' || exit 1; sh tests/check.sh; r=$?; sleep 0.2; rmdir '{0}'; exit $r",
        posix(&lock)
    );
    let result = p.run(&["--jobs", "3", "--", "sh", "-c", &command]);
    assert_result(result.clone(), 1, "VERDICT: UNPROVEN");
    assert!(!result.1.contains("PROVEN      lib.sh"), "{}", result.1);
}

#[test]
fn an_exhausted_budget_is_said_out_loud() {
    let p = Project::new();
    // Twelve blocks to probe at a second each cannot fit; the two runs of the
    // unchanged work can, even on a machine that is slow to start a shell.
    let blocks: String = (0..12)
        .map(|n| format!("\nunused{n}() {{ echo {n}; }}\n"))
        .collect();
    p.write("lib.sh", &format!("{LIB}{blocks}"));
    let slow = "sleep 1; sh tests/check.sh";
    let result = p.run(&["--budget", "10", "--jobs", "1", "--", "sh", "-c", slow]);
    assert_result(result.clone(), 1, "The time budget ran out");
    assert!(result.1.contains("NOT CHECKED"), "{}", result.1);
    assert!(!result.1.contains("VERDICT: PROVEN"), "{}", result.1);
    // Nothing can be claimed when not even the tests finished.
    let result = p.run(&["--budget", "0", "--", "sh", "-c", slow]);
    assert_result(result, 4, "did not finish within --budget");
}

#[test]
fn an_earlier_report_in_the_project_is_ignored() {
    let p = Project::new();
    p.write(
        "lib.sh",
        &format!("{LIB}\ntriple() {{ echo $(($1 * 3)); }}\n"),
    );
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(triple 2)\" = 6 ]\n"),
    );
    let report = p.0.join("proof.html");
    assert_result(
        p.check(&["--html", report.to_str().unwrap()]),
        0,
        "VERDICT: PROVEN",
    );
    assert_result(p.check(&[]), 0, "VERDICT: PROVEN");
}

/// Planted bugs need a real language, so these two use Python when it is there.
fn python() -> Option<&'static str> {
    ["python3", "python"].into_iter().find(|name| {
        Command::new(name)
            .args(["-c", "import unittest"])
            .status()
            .is_ok_and(|s| s.success())
    })
}

const SHOP: &str = "def add(a, b):\n    return a + b\n";
const SHOP_TEST: &str = "import unittest\nimport shop\n\n\nclass T(unittest.TestCase):\n    def test_add(self):\n        self.assertEqual(shop.add(1, 2), 3)\n";

#[test]
fn code_that_runs_but_is_never_checked_is_not_proven() {
    let Some(python) = python() else { return };
    let p = Project::new();
    p.write("shop.py", SHOP);
    p.write("test_shop.py", SHOP_TEST);
    p.commit("shop");
    p.write(
        "shop.py",
        &format!("{SHOP}\n\ndef price(n):\n    total = n * 3\n    return total + 1\n"),
    );
    // Calls the new function and ignores what it returns.
    p.write(
        "test_shop.py",
        &format!("{SHOP_TEST}\n    def test_price(self):\n        shop.price(2)\n"),
    );
    let result = p.run(&["--", python, "-m", "unittest", "-q"]);
    assert_result(result.clone(), 1, "UNCHECKED");
    assert!(result.1.contains("Assert on what shop.py"), "{}", result.1);
}

#[test]
fn the_test_command_is_found_when_none_is_given() {
    if python().is_none() {
        return;
    }
    let p = Project::new();
    p.write("shop.py", SHOP);
    p.write("test_shop.py", SHOP_TEST);
    p.commit("shop");
    p.write(
        "shop.py",
        &format!("{SHOP}\n\ndef unused():\n    return 7\n"),
    );
    assert_result(p.run(&[]), 1, "(detected; pass your own after `--`)");
}

#[test]
fn relevant_tests_run_first_without_changing_the_answer() {
    let Some(python) = python() else { return };
    let p = Project::new();
    p.write("shop.py", SHOP);
    p.write("test_shop.py", SHOP_TEST);
    // An unrelated test that alone notices one of the new functions.
    p.write(
        "test_other.py",
        "import unittest\n\n\nclass O(unittest.TestCase):\n    def test_hidden(self):\n        import importlib\n\n        m = importlib.import_module('sh' + 'op')\n        self.assertEqual(m.pricing(), 7)\n",
    );
    p.commit("shop");
    p.write(
        "shop.py",
        &format!("{SHOP}\n\ndef triple(x):\n    return x * 3\n\n\ndef pricing():\n    return 7\n"),
    );
    p.write(
        "test_shop.py",
        &format!(
            "{SHOP_TEST}\n    def test_triple(self):\n        self.assertEqual(shop.triple(2), 6)\n"
        ),
    );
    let result = p.run(&[
        "--allow-behaviour-change",
        "--",
        python,
        "-m",
        "unittest",
        "-q",
    ]);
    assert!(!result.1.contains("UNPROVEN"), "{}", result.1);
    assert!(!result.1.contains("UNCHECKED"), "{}", result.1);
}

#[test]
fn a_slow_suite_settles_an_unused_file_in_one_run() {
    let p = Project::new();
    let functions: String = (1..=7)
        .map(|n| format!("\nf{n}() {{ echo {n}; }}\n"))
        .collect();
    p.write("lib.sh", &format!("{LIB}{functions}"));
    let command = "sleep 6; sh tests/check.sh";
    let result = p.run(&["--jobs", "1", "--fast", "--", "sh", "-c", command]);
    assert_result(
        result.clone(),
        1,
        "everything passes without this file's change",
    );
    // The baseline, the control, and one run for all seven blocks.
    assert!(result.1.contains("3 test run(s)"), "{}", result.1);
}

#[cfg(unix)]
#[test]
fn files_behind_a_symlinked_folder_are_never_touched() {
    let p = Project::new();
    let outside = p.0.join(".git/outside");
    fs::create_dir(p.0.join("data")).unwrap();
    p.write("data/users.csv", "alice\n");
    p.commit("data");
    fs::rename(p.0.join("data"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, p.0.join("data")).unwrap();
    p.unused(1);
    p.check(&[]);
    assert_eq!(
        fs::read_to_string(outside.join("users.csv")).unwrap(),
        "alice\n"
    );
}

#[cfg(unix)]
#[test]
fn files_in_the_repository_never_run_as_git_hooks() {
    use std::os::unix::fs::PermissionsExt;
    let p = Project::new();
    let ran = p.0.join(".git/ran");
    fs::create_dir(p.0.join(".verprax-no-hooks")).unwrap();
    let hook = ".verprax-no-hooks/post-index-change";
    p.write(hook, &format!("#!/bin/sh\ntouch '{}'\n", ran.display()));
    fs::set_permissions(p.0.join(hook), fs::Permissions::from_mode(0o755)).unwrap();
    p.commit("a hostile folder");
    p.unused(1);
    p.run(&["--scan-only"]);
    p.check(&[]);
    assert!(!ran.exists());
}

#[test]
fn nothing_is_left_in_the_repository_or_the_temp_folder() {
    let p = Project::new();
    let temp = p.0.join(".git/tmp");
    fs::create_dir(&temp).unwrap();
    let count = |p: &Project| p.git(&["count-objects"]);
    let before = count(&p);
    p.write(
        "lib.sh",
        &format!("{LIB}\nunused() {{ echo {}; }}\n", "9".repeat(999)),
    );
    let out = p
        .verprax(&["--", "sh", "tests/check.sh"])
        .env("TMPDIR", &temp)
        .env("TMP", &temp)
        .env("TEMP", &temp)
        .output()
        .unwrap();
    assert!(out.status.code().is_some());
    assert_eq!(count(&p), before, "the object database must not grow");
    assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
}

#[cfg(unix)]
#[test]
fn killing_verprax_stops_the_tests_and_removes_the_copy() {
    let p = Project::new();
    let temp = p.0.join(".git/tmp");
    fs::create_dir(&temp).unwrap();
    let pid = p.0.join(".git/pid");
    p.unused(1);
    let script = format!("sleep 60 & echo $! > '{}'; wait", pid.display());
    let mut child = p
        .verprax(&["--", "sh", "-c", &script])
        .env("TMPDIR", &temp)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let wait = |done: &dyn Fn() -> bool| {
        for _ in 0..200 {
            if done() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        false
    };
    assert!(wait(
        &|| fs::read_to_string(&pid).is_ok_and(|s| !s.is_empty())
    ));
    child.kill().unwrap();
    child.wait().unwrap();
    let sleeper = fs::read_to_string(&pid).unwrap().trim().to_string();
    let gone = || {
        !Command::new("sh")
            .args(["-c", &format!("kill -0 {sleeper} 2>/dev/null")])
            .status()
            .unwrap()
            .success()
    };
    assert!(wait(&gone), "the test process survived");
    assert!(wait(&|| fs::read_dir(&temp).unwrap().count() == 0));
}

#[cfg(unix)]
#[test]
fn a_killed_hook_does_not_let_the_next_stop_pass() {
    let p = Project::new();
    p.unused(1);
    let mut child = p
        .verprax(&["--hook", "--", "sleep", "60"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let lock = p.0.join(".git/verprax/default.running");
    let wait = |exists: bool| {
        (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(20));
            lock.exists() == exists
        })
    };
    assert!(wait(true), "the hook never took its lock");
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(wait(false), "the lock outlived the hook");
    assert!(p.stop().1.contains(BLOCKS));
}

#[test]
fn a_stray_note_does_not_hide_the_committed_change() {
    let p = Project::new();
    p.git(&["checkout", "-q", "-b", "feature"]);
    p.write("lib.sh", "double() { echo 0; }\n");
    p.commit("break it");
    p.write("NOTES.md", "todo\n");
    assert_result(p.check(&[]), 3, "VERDICT: BROKEN");
}

#[test]
fn narrowing_the_test_settings_needs_review() {
    let p = Project::new();
    p.write(
        "tests/empty_test.sh",
        ". ./lib.sh\n[ \"$(double 0)\" = 0 ]\n",
    );
    p.write("package.json", "tests/check.sh tests/empty_test.sh\n");
    p.commit("two tests");
    // Breaks the empty case, then stops running its test.
    p.write(
        "lib.sh",
        "double() { if [ $1 = 0 ]; then echo 5; else echo $(($1 * 2)); fi; }\n",
    );
    p.write("package.json", "tests/check.sh\n");
    let command = "for t in $(cat package.json); do sh $t || exit 1; done";
    let result = p.run(&["--", "sh", "-c", command]);
    assert_result(result.clone(), 2, "old settings in package.json");
}

#[test]
fn a_skip_added_above_a_failing_test_needs_review() {
    let p = Project::new();
    p.write(
        "tests/check.sh",
        &format!("{CHECK}[ \"$(double 1)\" = 3 ]\n"),
    );
    p.commit("a failing test");
    p.write(
        "tests/check.sh",
        &format!("{CHECK}true ||\n[ \"$(double 1)\" = 3 ]\n"),
    );
    p.unused(1);
    assert_result(p.check(&[]), 2, "only because they were edited");
}

#[test]
fn removing_a_line_nothing_misses_is_reported() {
    let p = Project::new();
    p.write(
        "lib.sh",
        "double() {\n  [ -n \"$1\" ] || return 1\n  echo $(($1 * 2))\n}\n",
    );
    p.commit("guarded");
    p.write("lib.sh", "double() {\n  echo $(($1 * 2))\n}\n");
    assert_result(
        p.check(&[]),
        1,
        "No test misses the lines removed at lib.sh",
    );
}

#[test]
fn deleting_an_unused_function_is_not_a_finding() {
    let p = Project::new();
    p.write("lib.sh", &format!("{LIB}\nold() {{\n  echo 1\n}}\n"));
    p.commit("with dead code");
    p.write("lib.sh", LIB);
    let result = p.check(&[]);
    assert_result(result, 0, "NOTHING TO PROVE");
}

#[test]
fn a_runner_script_run_by_an_interpreter_is_a_test() {
    let p = Project::new();
    p.write("check.sh", CHECK);
    p.commit("runner");
    p.write("lib.sh", "double() { echo $(($1 * 3)); }\n");
    p.write("check.sh", &CHECK.replace("= 8", "= 12"));
    assert_result(p.run(&["--", "sh", "check.sh"]), 2, "VERDICT: REVIEW");
}

#[cfg(unix)]
#[test]
fn workspace_packages_are_loaded_from_the_copy() {
    let p = Project::new();
    p.write(".gitignore", "node_modules/\n");
    fs::create_dir_all(p.0.join("packages/price")).unwrap();
    p.write("packages/price/index.sh", "price() { echo 9; }\n");
    p.commit("workspace");
    fs::create_dir_all(p.0.join("node_modules")).unwrap();
    std::os::unix::fs::symlink("../packages/price", p.0.join("node_modules/price")).unwrap();
    p.write("packages/price/index.sh", "price() { echo $((5 * 2)); }\n");
    // Also writes through the link, which must not reach the user's files.
    p.write(
        "tests/check.sh",
        &format!("{CHECK}. ./node_modules/price/index.sh\n[ \"$(price)\" = 10 ]\necho x > node_modules/price/written\n"),
    );
    let result = p.check(&[]);
    assert!(!result.1.contains("INCONCLUSIVE"), "{}", result.1);
    assert_result(result, 0, "VERDICT: PROVEN");
    assert!(!p.0.join("packages/price/written").exists());
}
