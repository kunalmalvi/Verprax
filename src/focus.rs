//! Makes probes faster without changing their answers.
//!
//! The tests most likely to care run first. If they fail, the probe has its
//! answer, because a failing subset means a failing suite. If they pass, the
//! full command still runs. The subset is only used after it passed on the
//! unmodified change, so tests that cannot run on their own are never trusted.

use std::path::Path;

fn name_of(argument: &str) -> &str {
    argument.rsplit(['/', '\\']).next().unwrap_or(argument)
}

fn is_python(argument: &str) -> bool {
    let name = name_of(argument);
    name == "python" || name.starts_with("python3") || name == "python.exe"
}

fn runner(command: &[String]) -> Option<&'static str> {
    let has = |n: &str| command.iter().any(|a| name_of(a) == n);
    let first = command.first().map(String::as_str)?;
    if has("pytest") {
        Some("pytest")
    } else if is_python(first) && has("unittest") {
        Some("unittest")
    } else if has("jest") {
        Some("jest")
    } else if has("vitest") {
        Some("vitest")
    } else if name_of(first) == "node" && has("--test") {
        Some("node")
    } else if has("rspec") {
        Some("rspec")
    } else if name_of(first) == "go" && command.get(1).is_some_and(|a| a == "test") {
        Some("go")
    } else {
        None
    }
}

/// Stops at the first failure, which is all a probe needs to know.
pub fn fail_fast(command: &[String]) -> Vec<String> {
    let mut out = command.to_vec();
    let has = |flag: &str| command.iter().any(|a| a.starts_with(flag));
    match runner(command) {
        Some("pytest") if !has("-x") && !has("--maxfail") => out.push("-x".into()),
        Some("go") if !has("-failfast") => out.insert(2, "-failfast".into()),
        Some("unittest") if !command.iter().any(|a| a == "-f" || a == "--failfast") => {
            out.push("-f".into())
        }
        Some("vitest") if !has("--bail") => out.push("--bail=1".into()),
        Some("jest") if !has("--bail") => out.push("--bail".into()),
        _ => {}
    }
    out
}

/// The command narrowed to `tests` (paths relative to `cwd`), if the runner
/// accepts file names.
pub fn narrow(command: &[String], cwd: &Path, tests: &[String]) -> Option<Vec<String>> {
    if tests.is_empty() {
        return None;
    }
    let kind = runner(command)?;
    let wanted = |extensions: &[&str]| -> Vec<String> {
        tests
            .iter()
            .filter(|t| extensions.iter().any(|e| t.ends_with(e)))
            .cloned()
            .collect()
    };
    let files = match kind {
        "pytest" | "unittest" => wanted(&[".py"]),
        "jest" | "vitest" | "node" => wanted(&[".js", ".ts", ".jsx", ".tsx", ".mjs", ".cjs"]),
        "rspec" => wanted(&["_spec.rb"]),
        _ => wanted(&["_test.go"]),
    };
    if files.is_empty() {
        return None;
    }
    // Drop the paths the command already names; the chosen files replace them.
    let mut out: Vec<String> = command
        .iter()
        .enumerate()
        .filter(|(i, a)| {
            let path = a.split("::").next().unwrap_or(a);
            *i == 0 || a.starts_with('-') || !cwd.join(path).exists()
        })
        .map(|(_, a)| a.clone())
        .collect();
    match kind {
        "go" => {
            out.retain(|a| a != "./..." && !a.starts_with("./"));
            for file in files {
                let folder = file.rsplit_once('/').map_or(".", |(d, _)| d);
                let package = format!("./{}", folder.trim_start_matches("./"));
                if !out.contains(&package) {
                    out.push(package);
                }
            }
        }
        "unittest" => {
            out.retain(|a| a != "discover");
            out.extend(
                files
                    .iter()
                    .map(|f| f.trim_end_matches(".py").replace('/', ".")),
            );
        }
        _ => out.extend(files),
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn narrows_the_runners_it_knows() {
        let here = Path::new(".");
        let tests = argv("src/a.rs tests/test_a.py");
        assert_eq!(
            narrow(&argv("python3 -m pytest -q src"), here, &tests),
            Some(argv("python3 -m pytest -q tests/test_a.py"))
        );
        assert_eq!(
            narrow(&argv("python3 -m unittest -q"), here, &tests),
            Some(argv("python3 -m unittest -q tests.test_a"))
        );
        assert_eq!(
            narrow(&argv("go test ./..."), here, &argv("pkg/a_test.go")),
            Some(argv("go test ./pkg"))
        );
        assert_eq!(narrow(&argv("cargo test"), here, &tests), None);
        assert_eq!(narrow(&argv("npx vitest run"), here, &tests), None);
        assert_eq!(
            fail_fast(&argv("go test ./...")),
            argv("go test -failfast ./...")
        );
        assert_eq!(fail_fast(&argv("pytest -x")), argv("pytest -x"));
    }
}
