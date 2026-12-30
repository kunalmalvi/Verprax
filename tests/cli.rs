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

#[test]
fn stop_hook_mode_blocks_once() {
    let p = Project::new();
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    let run = |payload: &str| {
        let mut child = p
            .verprax(&["--hook", "--", "sh", "tests/check.sh"])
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
        child.wait_with_output().unwrap()
    };
    let blocked = run("{\"stop_hook_active\": false}");
    assert_eq!(blocked.status.code(), Some(2));
    let told = String::from_utf8_lossy(&blocked.stderr);
    assert!(
        told.contains("UNPROVEN") && told.contains("Add a test that fails without lib.sh"),
        "{told}"
    );
    assert_eq!(run("{\"stop_hook_active\": true}").status.code(), Some(0));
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
    assert_result(p.check(&[]), 1, "vs merge-base with main");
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
    assert_ne!(hook().status.code(), Some(0));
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
    p.write("lib.sh", &format!("{LIB}\nunused() {{ echo 1; }}\n"));
    assert_result(p.check(&["--budget", "0"]), 1, "NOT CHECKED");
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
