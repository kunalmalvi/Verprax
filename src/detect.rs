//! Guesses the test command, so that plain `verprax` works in most projects.

use std::fs;
use std::path::Path;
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

fn node(dir: &Path) -> Option<Vec<String>> {
    let package = text(dir, "package.json");
    let has_script = package.contains("\"test\"") && !package.contains("no test specified");
    has_script.then(|| {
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

fn python_tests(dir: &Path) -> Option<Vec<String>> {
    let configured = dir.join("pytest.ini").exists()
        || dir.join("conftest.py").exists()
        || text(dir, "pyproject.toml").contains("[tool.pytest")
        || text(dir, "setup.cfg").contains("[tool:pytest]")
        || text(dir, "tox.ini").contains("[pytest]");
    if !configured && !has_python_tests(dir) {
        return None;
    }
    let pytest = Command::new(python())
        .args(["-c", "import pytest"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let runner = if pytest { "pytest" } else { "unittest" };
    Some(argv(&format!("{} -m {runner} -q", python())))
}

pub fn test_command(dir: &Path) -> Option<Vec<String>> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_common_projects() {
        let temp = crate::sandbox::TempDir::new().unwrap();
        let dir = &temp.0;
        assert_eq!(test_command(dir), None);
        fs::write(dir.join("Makefile"), "test:\n\ttrue\n").unwrap();
        assert_eq!(test_command(dir), Some(argv("make test")));
        fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"test":"echo \"Error: no test specified\""}}"#,
        )
        .unwrap();
        assert_eq!(test_command(dir), Some(argv("make test")));
        fs::write(dir.join("package.json"), r#"{"scripts":{"test":"vitest"}}"#).unwrap();
        fs::write(dir.join("yarn.lock"), "").unwrap();
        assert_eq!(test_command(dir), Some(argv("yarn run test")));
        fs::write(dir.join("Cargo.toml"), "").unwrap();
        assert_eq!(test_command(dir), Some(argv("cargo test")));
    }
}
