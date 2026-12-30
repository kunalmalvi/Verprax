//! Decides whether a changed path is source, a test, configuration or prose.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Source,
    Test,
    Config,
    Doc,
}

const SOURCE_EXT: &[&str] = &[
    "rs", "py", "js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts", "go", "java", "kt", "kts",
    "scala", "rb", "php", "c", "h", "cc", "cpp", "hpp", "cxx", "cs", "swift", "m", "mm", "ex",
    "exs", "erl", "hs", "ml", "clj", "dart", "lua", "r", "jl", "sh", "bash", "ps1", "sql", "vue",
    "svelte", "astro", "zig", "nim", "sol", "html", "htm", "css", "scss", "less",
];

const DOC_EXT: &[&str] = &[
    "md", "mdx", "rst", "txt", "adoc", "png", "jpg", "jpeg", "gif", "webp", "svg", "ico", "pdf",
    "patch", "diff",
];

/// Test directories. Matched against whole path segments.
const TEST_DIRS: &[&str] = &[
    "tests",
    "test",
    "__tests__",
    "__snapshots__",
    "__mocks__",
    "spec",
    "specs",
    "testdata",
    "e2e",
    "cypress",
];

/// Files that configure how tests run. They travel with the tests, so that the
/// goalpost experiment uses the old configuration together with the old tests.
const HARNESS_PREFIXES: &[&str] = &[
    "jest.config.",
    "jest.setup.",
    "vitest.config.",
    "vitest.setup.",
    "playwright.config.",
    "karma.conf.",
    ".mocharc",
    "phpunit.xml",
];
const HARNESS_NAMES: &[&str] = &["conftest.py", "pytest.ini", "tox.ini", ".rspec"];

pub fn extension(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// Markup and style sheets, which many test suites legitimately never read.
pub fn is_markup(path: &str) -> bool {
    ["html", "htm", "css", "scss", "less"].contains(&extension(path).as_str())
}

/// Configuration of a test runner, as opposed to a test.
pub fn is_harness(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    HARNESS_NAMES.contains(&name) || HARNESS_PREFIXES.iter().any(|p| name.starts_with(p))
}

fn is_test(path: &str) -> bool {
    let mut segments: Vec<&str> = path.split('/').collect();
    let name = segments.pop().unwrap_or(path);
    if segments.iter().any(|s| TEST_DIRS.contains(s)) {
        return true;
    }
    if is_harness(path) {
        return true;
    }
    let ext = extension(path);
    if !SOURCE_EXT.contains(&ext.as_str()) {
        return false;
    }
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    match ext.as_str() {
        "py" | "sh" | "bash" => stem.starts_with("test_") || stem.ends_with("_test"),
        "go" | "exs" | "dart" | "c" | "cc" | "cpp" => stem.ends_with("_test"),
        "rb" => stem.ends_with("_spec") || stem.ends_with("_test"),
        "java" | "kt" | "cs" | "swift" | "php" | "scala" => {
            stem.ends_with("Test") || stem.ends_with("Tests") || stem.ends_with("Spec")
        }
        _ => stem.ends_with(".test") || stem.ends_with(".spec") || stem.ends_with("_test"),
    }
}

/// `*` matches within a segment, `**` across segments, `?` one character.
pub fn glob_match(pattern: &str, path: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            Some(b'*') if p.get(1) == Some(&b'*') => {
                let rest = &p[2..];
                let rest = rest.strip_prefix(b"/").unwrap_or(rest);
                (0..=s.len()).any(|i| go(rest, &s[i..]))
            }
            Some(b'*') => (0..=s.len())
                .take_while(|&i| i == 0 || s[i - 1] != b'/')
                .any(|i| go(&p[1..], &s[i..])),
            Some(b'?') => !s.is_empty() && s[0] != b'/' && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    go(pattern.as_bytes(), path.as_bytes())
}

pub fn classify(path: &str, test_globs: &[String]) -> Kind {
    if test_globs.iter().any(|g| glob_match(g, path)) {
        return Kind::Test;
    }
    let ext = extension(path);
    let name = path.rsplit('/').next().unwrap_or(path);
    if DOC_EXT.contains(&ext.as_str())
        || ["LICENSE", "NOTICE", ".gitignore", ".gitattributes"].contains(&name)
    {
        // Fixtures inside test directories still belong to the tests.
        let in_tests = path.split('/').any(|s| TEST_DIRS.contains(&s));
        return if in_tests { Kind::Test } else { Kind::Doc };
    }
    if is_test(path) {
        return Kind::Test;
    }
    if SOURCE_EXT.contains(&ext.as_str()) {
        Kind::Source
    } else {
        Kind::Config
    }
}

/// First line (1-based) of a trailing Rust `#[cfg(test)] mod` block, if any.
pub fn rust_test_region(content: &[u8]) -> Option<usize> {
    let text = String::from_utf8_lossy(content);
    let lines: Vec<&str> = text.lines().collect();
    lines.iter().enumerate().find_map(|(i, line)| {
        if !line.starts_with("#[cfg(test)]") {
            return None;
        }
        let opens_module = lines[i..].iter().take(4).any(|l| {
            let l = l.trim_start_matches("#[cfg(test)]").trim_start();
            (l.starts_with("mod ") || l.starts_with("pub mod ")) && l.contains('{')
        });
        opens_module.then_some(i + 1)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_tests_from_source() {
        for p in [
            "tests/api.rs",
            "src/__tests__/a.ts",
            "pkg/price_test.go",
            "test_price.py",
            "web/cart.spec.tsx",
            "src/OrderServiceTest.java",
            "conftest.py",
            "jest.config.js",
            "tests/data/input.txt",
        ] {
            assert_eq!(classify(p, &[]), Kind::Test, "{p}");
        }
        for p in [
            "src/price.py",
            "latest.go",
            "src/contest.ts",
            "Attest.java.py",
        ] {
            assert_eq!(classify(p, &[]), Kind::Source, "{p}");
        }
        assert_eq!(classify("README.md", &[]), Kind::Doc);
        assert_eq!(classify("package.json", &[]), Kind::Config);
        assert_eq!(classify("web/page.html", &[]), Kind::Source);
        assert!(is_markup("a.scss") && !is_markup("a.ts"));
    }

    #[test]
    fn user_globs_win() {
        let globs = vec!["qa/**".to_string()];
        assert_eq!(classify("qa/deep/check.py", &globs), Kind::Test);
        assert!(glob_match("src/*.py", "src/a.py"));
        assert!(!glob_match("src/*.py", "src/x/a.py"));
        assert!(glob_match("**/*.check.js", "a/b/c.check.js"));
    }

    #[test]
    fn finds_rust_inline_test_module() {
        let src = b"pub fn a() {}\n\n#[cfg(test)]\nmod tests {\n}\n";
        assert_eq!(rust_test_region(src), Some(3));
        assert_eq!(rust_test_region(b"#[cfg(test)]\nuse x;\nfn a() {}\n"), None);
    }
}
