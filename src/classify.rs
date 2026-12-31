//! Decides whether a changed path is source, a test, configuration or prose.

use crate::mutate::{self, Lang, Token};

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
    "testdata",
    "cypress",
];

/// Words that name test folders in some projects and product areas in others
/// (`src/e2e/` can be end-to-end encryption).
const AMBIGUOUS_DIRS: &[&str] = &["spec", "specs", "e2e"];
const CODE_DIRS: &[&str] = &["src", "lib", "app", "internal", "pkg"];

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

fn in_test_dir(folders: &[&str]) -> bool {
    folders.iter().enumerate().any(|(i, folder)| {
        TEST_DIRS.contains(folder)
            || (AMBIGUOUS_DIRS.contains(folder)
                && !folders[..i].iter().any(|f| CODE_DIRS.contains(f)))
    })
}

/// Whether the file name alone says this is a test.
pub fn named_like_a_test(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = extension(path);
    if !SOURCE_EXT.contains(&ext.as_str()) {
        return false;
    }
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    let whole = stem == "test" || stem == "tests";
    match ext.as_str() {
        "py" => whole || stem.starts_with("test_") || stem.ends_with("_test"),
        "sh" | "bash" | "c" | "cc" | "cpp" => {
            whole || stem.starts_with("test_") || stem.ends_with("_test")
        }
        "go" | "exs" | "dart" => stem.ends_with("_test"),
        "rb" => {
            whole
                || stem.starts_with("test_")
                || stem.ends_with("_spec")
                || stem.ends_with("_test")
                || stem == "spec_helper"
        }
        "java" | "kt" | "cs" | "swift" | "php" | "scala" => {
            stem.ends_with("Test") || stem.ends_with("Tests") || stem.ends_with("Spec")
        }
        "rs" => stem.ends_with("_test"),
        _ => {
            whole
                || stem.starts_with("test-")
                || stem.ends_with(".test")
                || stem.ends_with(".spec")
                || stem.ends_with(".cy")
                || stem.ends_with("_test")
        }
    }
}

fn is_test(path: &str) -> bool {
    let mut segments: Vec<&str> = path.split('/').collect();
    segments.pop();
    in_test_dir(&segments) || is_harness(path) || named_like_a_test(path)
}

/// True when only the file name, not its folder, marks a file as a test and
/// nothing in it looks like one: `ab_test.py` is a feature, not a test, and so
/// is a function moved into `tier_test.go`.
pub fn only_named_like_a_test(path: &str, content: &[u8]) -> bool {
    let mut folders: Vec<&str> = path.split('/').collect();
    folders.pop();
    if in_test_dir(&folders) || is_harness(path) {
        return false;
    }
    let markers: &[&str] = match extension(path).as_str() {
        "py" => &[
            "def test",
            "class Test",
            "unittest",
            "pytest",
            "TestCase",
            "assert",
        ],
        "go" => &["\"testing\""],
        "js" | "jsx" | "ts" | "tsx" | "mjs" | "cjs" | "mts" | "cts" => &[
            "test(",
            "test.",
            "it(",
            "it.",
            "describe(",
            "describe.",
            "suite(",
            "expect(",
            "assert",
            "node:test",
            "vitest",
            "@jest",
            "@playwright",
            "cy.",
        ],
        _ => return false,
    };
    // A word in a comment does not make a test, and `split(` is not `it(`.
    let tokens = mutate::tokenize(content, mutate::lang_of(path));
    let code: Vec<u8> = content
        .iter()
        .zip(&tokens)
        .map(|(&b, &t)| if t == Token::Comment { b' ' } else { b })
        .collect();
    let code = String::from_utf8_lossy(&code);
    let word = |marker: &str| {
        code.match_indices(marker).any(|(at, _)| {
            !marker.starts_with(char::is_alphabetic)
                || !code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.')
        })
    };
    !content.trim_ascii().is_empty() && !markers.iter().any(|m| word(m))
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
        let folders: Vec<&str> = path.split('/').collect();
        let in_tests = in_test_dir(&folders[..folders.len() - 1]);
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

/// Line ranges (1-based, inclusive) of every top-level Rust `#[cfg(test)] mod`.
pub fn rust_test_regions(content: &[u8]) -> Vec<(usize, usize)> {
    let tokens = mutate::tokenize(content, Lang::Rust);
    let masked: Vec<u8> = content
        .iter()
        .zip(&tokens)
        .map(|(&b, &t)| {
            if t == Token::Code || b == b'\n' {
                b
            } else {
                b'_'
            }
        })
        .collect();
    let text = String::from_utf8_lossy(&masked);
    let lines: Vec<&str> = text.lines().collect();
    let mut regions = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let opens_module = lines[i].starts_with("#[cfg(test)]")
            && lines[i..].iter().take(4).any(|l| {
                let l = l.trim_start_matches("#[cfg(test)]").trim_start();
                (l.starts_with("mod ") || l.starts_with("pub mod ")) && l.contains('{')
            });
        if !opens_module {
            i += 1;
            continue;
        }
        let (mut depth, mut opened, mut end) = (0i32, false, lines.len() - 1);
        for (j, line) in lines.iter().enumerate().skip(i) {
            opened |= line.contains('{');
            depth += line.matches('{').count() as i32 - line.matches('}').count() as i32;
            if opened && depth <= 0 {
                end = j;
                break;
            }
        }
        regions.push((i + 1, end + 1));
        i = end + 1;
    }
    regions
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
    fn finds_every_rust_test_module_and_where_it_ends() {
        let src = b"pub fn a() {}\n\n#[cfg(test)]\nmod tests {\n    fn t() { let s = \"}\"; }\n}\n\npub fn price() -> u32 { 1 }\n";
        assert_eq!(rust_test_regions(src), vec![(3, 6)]);
        assert_eq!(
            rust_test_regions(b"#[cfg(test)]\nuse x;\nfn a() {}\n"),
            vec![]
        );
    }

    #[test]
    fn product_folders_are_not_test_folders() {
        for p in ["src/e2e/crypto.py", "lib/spec/parser.ts", "app/specs/a.go"] {
            assert_eq!(classify(p, &[]), Kind::Source, "{p}");
        }
        for p in [
            "e2e/login.ts",
            "spec/support/x.rb",
            "src/test/java/A.java",
            "shop/tests.py",
            "test.js",
            "test_main.c",
        ] {
            assert_eq!(classify(p, &[]), Kind::Test, "{p}");
        }
        assert!(only_named_like_a_test(
            "shop/ab_test.py",
            b"def split(u):\n    return u % 2\n"
        ));
        assert!(!only_named_like_a_test(
            "shop/a_test.py",
            b"def test_x():\n    pass\n"
        ));
    }
}
