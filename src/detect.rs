//! Guesses the test command, so that plain `verprax` works in most projects.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn argv(line: &str) -> Vec<String> {
    line.split_whitespace().map(String::from).collect()
}

fn text(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap_or_default()
}

fn python() -> &'static str {
    if cfg!(windows) { "python" } else { "python3" }
}

fn has_python_tests(dir: &Path) -> bool {
    [dir.to_path_buf(), dir.join("tests"), dir.join("test")]
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flat_map(|entries| entries.filter_map(Result::ok))
        .any(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(".py") && (name.starts_with("test_") || name.ends_with("_test.py"))
        })
}

/// Whether package.json has a real `scripts.test`, not merely the word "test".
fn has_test_script(package: &str) -> bool {
    let Some(at) = package.find("\"scripts\"") else {
        return false;
    };
    let Some(open) = package[at..].find('{').map(|i| at + i) else {
        return false;
    };
    // The keys of that object, skipping over strings.
    let (mut depth, mut i) = (0, open);
    let bytes = package.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return false;
                }
            }
            b'"' => {
                let start = i + 1;
                i = start;
                while i < bytes.len() && bytes[i] != b'"' {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
                let key = package.get(start..i).unwrap_or("");
                let rest = package.get(i + 1..).unwrap_or("").trim_start();
                if depth == 1 && key == "test" && rest.starts_with(':') {
                    return !rest.contains("no test specified");
                }
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn node(dir: &Path) -> Option<Vec<String>> {
    has_test_script(&text(dir, "package.json")).then(|| {
        let runner = [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lockb", "bun"),
            ("bun.lock", "bun"),
        ]
        .iter()
        .find(|(lock, _)| dir.join(lock).exists())
        .map_or("npm", |(_, tool)| tool);
        argv(&format!("{runner} run test"))
    })
}

/// The project's own interpreter when it has a virtual environment.
fn interpreter(dir: &Path) -> String {
    let inside = if cfg!(windows) {
        "Scripts/python.exe"
    } else {
        "bin/python"
    };
    [".venv", "venv"]
        .iter()
        .map(|venv| format!("{venv}/{inside}"))
        .find(|path| dir.join(path).exists())
        .unwrap_or_else(|| python().to_string())
}

fn python_tests(dir: &Path) -> Option<Vec<String>> {
    let configured = dir.join("pytest.ini").exists()
        || dir.join("conftest.py").exists()
        || text(dir, "pyproject.toml").contains("[tool.pytest")
        || text(dir, "setup.cfg").contains("[tool:pytest]")
        || text(dir, "tox.ini").contains("[pytest]");
    if !configured && !has_python_tests(dir) {
        return None;
    }
    let python = interpreter(dir);
    let program = if python.contains('/') {
        dir.join(&python)
    } else {
        PathBuf::from(&python)
    };
    let pytest = Command::new(program)
        .args(["-c", "import pytest"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let runner = if pytest { "pytest" } else { "unittest" };
    Some(argv(&format!("{python} -m {runner} -q")))
}

/// The command for the project rooted in exactly this folder.
fn command_in(dir: &Path) -> Option<Vec<String>> {
    let has = |name: &str| dir.join(name).exists();
    let dotnet = || {
        fs::read_dir(dir).ok().is_some_and(|entries| {
            entries.filter_map(Result::ok).any(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.ends_with(".sln") || name.ends_with(".csproj")
            })
        })
    };
    if has("Cargo.toml") {
        // A Python project with a Rust extension has both kinds of test.
        if (has("pyproject.toml") || has("setup.py"))
            && !cfg!(windows)
            && let Some(python) = python_tests(dir)
        {
            let line = format!("cargo test && {}", python.join(" "));
            return Some(vec!["sh".into(), "-c".into(), line]);
        }
        return Some(argv("cargo test"));
    }
    if has("go.mod") {
        return Some(argv("go test ./..."));
    }
    if let Some(command) = node(dir).or_else(|| python_tests(dir)) {
        return Some(command);
    }
    let line = if has("mix.exs") {
        "mix test"
    } else if has("pom.xml") {
        "mvn -q test"
    } else if has("gradlew") {
        "./gradlew test"
    } else if has("Package.swift") {
        "swift test"
    } else if has("Gemfile") && has("spec") {
        "bundle exec rspec"
    } else if has("vendor/bin/phpunit") {
        "vendor/bin/phpunit"
    } else if dotnet() {
        "dotnet test"
    } else if text(dir, "Makefile")
        .lines()
        .any(|l| l.starts_with("test:"))
    {
        "make test"
    } else {
        return None;
    };
    Some(argv(line))
}

/// Looks in this folder, then upwards to the top of the repository. Returns the
/// folder to run in and the command.
pub fn test_command(start: &Path) -> Option<(PathBuf, Vec<String>)> {
    let absolute = fs::canonicalize(start).unwrap_or_else(|_| start.to_path_buf());
    for (i, folder) in absolute.ancestors().enumerate() {
        if let Some(command) = command_in(folder) {
            let folder = if i == 0 { start } else { folder };
            return Some((folder.to_path_buf(), command));
        }
        if folder.join(".git").exists() {
            break;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_common_projects() {
        let temp = crate::sandbox::TempDir::new().unwrap();
        let dir = &temp.0;
        assert_eq!(command_in(dir), None);
        fs::write(dir.join("Makefile"), "test:\n\ttrue\n").unwrap();
        assert_eq!(command_in(dir), Some(argv("make test")));
        fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"test":"echo \"Error: no test specified\""}}"#,
        )
        .unwrap();
        assert_eq!(command_in(dir), Some(argv("make test")));
        fs::write(dir.join("package.json"), r#"{"scripts":{"test":"vitest"}}"#).unwrap();
        fs::write(dir.join("yarn.lock"), "").unwrap();
        assert_eq!(command_in(dir), Some(argv("yarn run test")));
        fs::write(dir.join("Cargo.toml"), "").unwrap();
        assert_eq!(command_in(dir), Some(argv("cargo test")));
    }

    #[test]
    fn only_a_real_test_script_counts() {
        assert!(!has_test_script(
            r#"{"keywords":["test"],"scripts":{"format":"x --test"}}"#
        ));
        assert!(has_test_script(
            r#"{"scripts":{"build":"tsc","test":"vitest run"}}"#
        ));
    }
}
