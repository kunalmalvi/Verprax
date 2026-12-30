use crate::{
    CodeSymbol, canonical_or_self, is_searchable_source_file, read_safe_workspace_file,
    run_git_readonly, walk_non_secret_files,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use verprax_core::fs_util::normalize_rel_path;
use verprax_core::json::Value;
use verprax_core::vjson;
use verprax_domain::DomainError;
use verprax_security::is_secret_file_path;

#[derive(Debug, Clone)]
pub struct SymbolReference {
    pub symbol: String,
    pub defined_in: String,
    pub path: String,
    pub line: usize,
    pub in_test_code: bool,
    pub snippet: String,
}

impl SymbolReference {
    pub fn to_json(&self) -> Value {
        vjson!({
            "symbol": (&self.symbol),
            "defined_in": (&self.defined_in),
            "path": (&self.path),
            "line": (self.line),
            "in_test_code": (self.in_test_code),
            "snippet": (&self.snippet)
        })
    }
}

#[derive(Debug, Clone)]
pub struct SymbolImpactReport {
    pub references: Vec<SymbolReference>,
    pub untested_symbols: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct FileHotspot {
    pub file: String,
    pub commit_count: usize,
    pub is_modified: bool,
}

impl FileHotspot {
    pub fn to_json(&self) -> Value {
        vjson!({
            "file": (&self.file),
            "commit_count": (self.commit_count),
            "is_modified": (self.is_modified)
        })
    }
}

#[derive(Debug, Clone)]
pub struct RecentCommit {
    pub hash: String,
    pub date: String,
    pub subject: String,
    pub files: Vec<String>,
}

impl RecentCommit {
    pub fn to_json(&self) -> Value {
        vjson!({
            "hash": (&self.hash),
            "date": (&self.date),
            "subject": (&self.subject),
            "files": (&self.files)
        })
    }
}

#[derive(Debug, Clone)]
pub struct DiscoveredTest {
    pub path: String,
    pub name: String,
    pub line: usize,
    pub framework_hint: String,
}

impl DiscoveredTest {
    pub fn to_json(&self) -> Value {
        vjson!({
            "path": (&self.path),
            "name": (&self.name),
            "line": (self.line),
            "framework_hint": (&self.framework_hint)
        })
    }
}

/// Scans non-secret workspace source files for word-bounded references/callers of `symbols`
/// and flags modified function symbols with zero references in test files or test blocks.
pub fn find_symbol_references(
    workspace_root: &Path,
    symbols: &[CodeSymbol],
    limit: usize,
) -> SymbolImpactReport {
    if symbols.is_empty() {
        return SymbolImpactReport {
            references: Vec::new(),
            untested_symbols: Vec::new(),
        };
    }

    let canonical = canonical_or_self(workspace_root);
    let max_refs = limit.clamp(1, 60);
    let targets: Vec<&CodeSymbol> = symbols
        .iter()
        .filter(|s| s.name.len() >= 3)
        .take(16)
        .collect();
    if targets.is_empty() {
        return SymbolImpactReport {
            references: Vec::new(),
            untested_symbols: Vec::new(),
        };
    }

    let mut tested_set: BTreeSet<String> = BTreeSet::new();
    let mut refs: Vec<SymbolReference> = Vec::new();

    for path in walk_non_secret_files(&canonical, 600, 6) {
        if !is_searchable_source_file(&path) {
            continue;
        }
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() > 196_608 {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let rel = path
            .strip_prefix(&canonical)
            .map(normalize_rel_path)
            .unwrap_or_default();
        let file_is_test = is_test_path(&rel);
        let mut in_cfg_test = false;
        let mut pending_test_fn = false;
        let mut test_brace_depth: i32 = 0;

        for (idx, line) in content.lines().enumerate() {
            let line_no = idx + 1;
            let trimmed = line.trim();
            if trimmed.contains("#[cfg(test)]") || trimmed.starts_with("mod tests") {
                in_cfg_test = true;
            }
            if trimmed.starts_with("#[test]") || trimmed.starts_with("#[tokio::test]") {
                pending_test_fn = true;
            }
            if trimmed.starts_with("//") || trimmed.starts_with('#') {
                continue;
            }
            let in_standalone_test = pending_test_fn || test_brace_depth > 0;
            let opens = trimmed.bytes().filter(|&b| b == b'{').count() as i32;
            let closes = trimmed.bytes().filter(|&b| b == b'}').count() as i32;
            if pending_test_fn && opens > 0 {
                test_brace_depth = (opens - closes).max(0);
                pending_test_fn = false;
            } else if test_brace_depth > 0 {
                test_brace_depth = (test_brace_depth + opens - closes).max(0);
            }
            let in_test = file_is_test || in_cfg_test || in_standalone_test;
            for sym in &targets {
                // Skip the definition line itself
                if rel == sym.path && line_no == sym.line {
                    continue;
                }
                if contains_ident_word(trimmed, &sym.name) {
                    if in_test {
                        tested_set.insert(format!("{}::{}", sym.path, sym.name));
                    }
                    if refs.len() < max_refs {
                        refs.push(SymbolReference {
                            symbol: sym.name.clone(),
                            defined_in: sym.path.clone(),
                            path: rel.clone(),
                            line: line_no,
                            in_test_code: in_test,
                            snippet: trimmed.chars().take(160).collect(),
                        });
                    }
                }
            }
        }
    }

    let untested_symbols: Vec<String> = targets
        .into_iter()
        .filter(|s| matches!(s.kind.as_str(), "fn" | "function" | "def" | "func"))
        .filter(|s| !is_test_path(&s.path) && !s.name.starts_with("test_"))
        .filter(|s| !tested_set.contains(&format!("{}::{}", s.path, s.name)))
        .map(|s| format!("{}::{} (line {})", s.path, s.name, s.line))
        .collect();

    SymbolImpactReport {
        references: refs,
        untested_symbols,
    }
}

/// Checks whether `haystack` contains `ident` on identifier boundaries (`[A-Za-z0-9_]`).
pub fn contains_ident_word(haystack: &str, ident: &str) -> bool {
    let h = haystack.as_bytes();
    let n = ident.as_bytes();
    if n.is_empty() || h.len() < n.len() {
        return false;
    }
    let mut offset = 0usize;
    while let Some(rel) = haystack[offset..].find(ident) {
        let pos = offset + rel;
        let end = pos + n.len();
        let left_ok = pos == 0 || !is_ident_byte(h[pos - 1]);
        let right_ok = end == h.len() || !is_ident_byte(h[end]);
        if left_ok && right_ok {
            return true;
        }
        offset = pos + 1;
    }
    false
}

fn is_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_test_path(rel_path: &str) -> bool {
    let l = rel_path.to_ascii_lowercase();
    l.contains("/tests/")
        || l.starts_with("tests/")
        || l.contains(".test.")
        || l.contains(".spec.")
        || l.ends_with("_test.rs")
        || l.ends_with("_test.go")
        || l.ends_with("_test.py")
        || l.contains("/test_")
        || l.starts_with("test_")
}

/// Mines commit churn frequency across the last 150 commits (skipping bulk commits >40 files)
/// to identify bug-prone hotspot files.
pub fn mine_git_hotspots(
    workspace_root: &Path,
    changed_files: &[String],
    limit: usize,
) -> Vec<FileHotspot> {
    let canonical = canonical_or_self(workspace_root);
    let Some(out) = run_git_readonly(
        &canonical,
        &["log", "-n", "150", "--name-only", "--pretty=format:__C__"],
    ) else {
        return Vec::new();
    };
    let changed_set: BTreeSet<String> =
        changed_files.iter().map(|f| f.replace('\\', "/")).collect();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for block in out.split("__C__") {
        let files: Vec<String> = block
            .lines()
            .map(|l| l.trim().replace('\\', "/"))
            .filter(|l| !l.is_empty() && !is_secret_file_path(Path::new(l)))
            .collect();
        if files.is_empty() || files.len() > 40 {
            continue;
        }
        for f in files {
            *counts.entry(f).or_insert(0) += 1;
        }
    }
    let mut list: Vec<FileHotspot> = counts
        .into_iter()
        .filter(|(f, c)| *c >= 2 || changed_set.contains(f))
        .map(|(file, commit_count)| FileHotspot {
            is_modified: changed_set.contains(&file),
            file,
            commit_count,
        })
        .collect();
    list.sort_by(|a, b| {
        b.is_modified
            .cmp(&a.is_modified)
            .then_with(|| b.commit_count.cmp(&a.commit_count))
            .then_with(|| a.file.cmp(&b.file))
    });
    list.truncate(limit.clamp(1, 25));
    list
}

/// Returns recent git commits touching any of `files` (read-only).
pub fn recent_commits_for_files(
    workspace_root: &Path,
    files: &[String],
    limit: usize,
) -> Vec<RecentCommit> {
    if files.is_empty() {
        return Vec::new();
    }
    let canonical = canonical_or_self(workspace_root);
    let safe_files: Vec<&str> = files
        .iter()
        .map(String::as_str)
        .filter(|f| !f.starts_with('-') && !is_secret_file_path(Path::new(f)))
        .take(10)
        .collect();
    if safe_files.is_empty() {
        return Vec::new();
    }
    let mut args = vec![
        "log",
        "-n",
        "8",
        "--name-only",
        "--pretty=format:__H__%h|%cs|%s",
        "--",
    ];
    args.extend(safe_files);
    let Some(out) = run_git_readonly(&canonical, &args) else {
        return Vec::new();
    };
    let mut commits = Vec::new();
    for block in out.split("__H__") {
        let mut lines = block.lines().filter(|l| !l.trim().is_empty());
        let Some(header) = lines.next() else {
            continue;
        };
        let parts: Vec<&str> = header.splitn(3, '|').collect();
        if parts.len() < 3 {
            continue;
        }
        let touched: Vec<String> = lines
            .map(|l| l.trim().replace('\\', "/"))
            .filter(|l| !is_secret_file_path(Path::new(l)))
            .take(10)
            .collect();
        commits.push(RecentCommit {
            hash: parts[0].to_string(),
            date: parts[1].to_string(),
            subject: parts[2].to_string(),
            files: touched,
        });
        if commits.len() >= limit.clamp(1, 10) {
            break;
        }
    }
    commits
}

/// Discovers real test functions across Rust, Python, Go, and JS/TS files relevant to `changed_files`.
pub fn discover_related_tests(
    workspace_root: &Path,
    changed_files: &[String],
    limit: usize,
) -> Vec<DiscoveredTest> {
    let canonical = canonical_or_self(workspace_root);
    let max_items = limit.clamp(1, 40);
    let stems: Vec<String> = changed_files
        .iter()
        .filter_map(|f| {
            let p = Path::new(f);
            let stem = p.file_stem()?.to_str()?.to_ascii_lowercase();
            if matches!(stem.as_str(), "lib" | "mod" | "main" | "index") {
                f.split('/').nth(1).map(|s| s.to_ascii_lowercase())
            } else {
                Some(stem)
            }
        })
        .collect();

    let mut tests = Vec::new();
    for path in walk_non_secret_files(&canonical, 600, 6) {
        if tests.len() >= max_items || !is_searchable_source_file(&path) {
            continue;
        }
        let Ok(rel) = path.strip_prefix(&canonical).map(normalize_rel_path) else {
            continue;
        };
        let rel_lower = rel.to_ascii_lowercase();
        let relevant_by_path = changed_files.is_empty()
            || changed_files.iter().any(|c| c.replace('\\', "/") == rel)
            || stems
                .iter()
                .any(|st| st.len() >= 3 && rel_lower.contains(st));
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        if meta.len() > 196_608 {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        if !relevant_by_path {
            let lower_content = content.to_ascii_lowercase();
            let relevant_by_content = stems
                .iter()
                .any(|st| st.len() >= 3 && lower_content.contains(st));
            if !relevant_by_content {
                continue;
            }
        }
        let lines: Vec<&str> = content.lines().collect();
        for (idx, line) in lines.iter().enumerate() {
            let t = line.trim();
            if (t.starts_with("#[test]") || t.starts_with("#[tokio::test]"))
                && let Some(next_fn) = lines
                    .iter()
                    .skip(idx + 1)
                    .take(4)
                    .find_map(|l| extract_after_keyword(l.trim(), "fn "))
            {
                tests.push(DiscoveredTest {
                    path: rel.clone(),
                    name: next_fn,
                    line: idx + 1,
                    framework_hint: "cargo-test".into(),
                });
            } else if rel.ends_with(".py")
                && let Some(name) = extract_after_keyword(t, "def test_")
            {
                tests.push(DiscoveredTest {
                    path: rel.clone(),
                    name: format!("test_{name}"),
                    line: idx + 1,
                    framework_hint: "pytest".into(),
                });
            } else if rel.ends_with(".go")
                && let Some(name) = extract_after_keyword(t, "func Test")
            {
                tests.push(DiscoveredTest {
                    path: rel.clone(),
                    name: format!("Test{name}"),
                    line: idx + 1,
                    framework_hint: "go-test".into(),
                });
            } else if (rel.ends_with(".ts") || rel.ends_with(".tsx") || rel.ends_with(".js"))
                && is_test_path(&rel)
                && (t.starts_with("test(") || t.starts_with("it("))
                && let Some(q_start) = t.find(['\'', '"'])
                && let Some(q_end) = t[q_start + 1..].find(['\'', '"'])
            {
                tests.push(DiscoveredTest {
                    path: rel.clone(),
                    name: t[q_start + 1..q_start + 1 + q_end].to_string(),
                    line: idx + 1,
                    framework_hint: "js-test".into(),
                });
            }
            if tests.len() >= max_items {
                break;
            }
        }
    }
    tests
}

fn extract_after_keyword(line: &str, kw: &str) -> Option<String> {
    let idx = line.find(kw)?;
    let rest = &line[idx + kw.len()..];
    let ident: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    if ident.is_empty() { None } else { Some(ident) }
}

/// Walks upward from a workspace-relative Rust file to discover its real `[package] name = "..."`
/// from the enclosing `Cargo.toml` (works for ANY Rust monorepo, not only `verprax-*`).
pub fn resolve_cargo_package_name(workspace_root: &Path, rel_path: &str) -> Option<String> {
    let canonical = canonical_or_self(workspace_root);
    let mut cur = canonical.join(rel_path);
    if cur.is_file() {
        cur.pop();
    }
    while cur.starts_with(&canonical) {
        let manifest = cur.join("Cargo.toml");
        if manifest.is_file()
            && let Ok(text) = fs::read_to_string(&manifest)
        {
            let mut in_pkg = false;
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with('[') {
                    in_pkg = t == "[package]";
                    continue;
                }
                if in_pkg
                    && let Some(rest) = t.strip_prefix("name")
                    && let Some(val) = rest.trim_start().strip_prefix('=')
                {
                    let name = val.trim().trim_matches('"').trim_matches('\'');
                    if !name.is_empty() {
                        return Some(name.to_string());
                    }
                }
            }
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

/// Reads a bounded, line-numbered non-secret excerpt from a workspace file.
pub fn read_safe_file_excerpt(
    workspace_root: &Path,
    relative: &Path,
    max_lines: usize,
) -> Result<(usize, usize, String), DomainError> {
    let content = read_safe_workspace_file(workspace_root, relative)?;
    let total_lines = content.lines().count();
    let cap = max_lines.clamp(1, 200);
    let excerpt = content
        .lines()
        .take(cap)
        .enumerate()
        .map(|(i, l)| format!("{:>4}: {}", i + 1, l))
        .collect::<Vec<_>>()
        .join("\n");
    Ok((content.len(), total_lines, excerpt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn finds_symbol_callers_untested_functions_and_real_cargo_name() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("verprax-an-{}-{n}", std::process::id()));
        fs::create_dir_all(root.join("crates/billing/src")).unwrap();
        fs::write(
            root.join("crates/billing/Cargo.toml"),
            "[package]\nname = \"acme-billing\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("crates/billing/src/charge.rs"),
            "pub fn charge_card(id: &str) -> bool { !id.is_empty() }\npub fn refund_card() {}\n",
        )
        .unwrap();
        fs::write(
            root.join("crates/billing/src/api.rs"),
            "use crate::charge::charge_card;\npub fn pay() { let _ = charge_card(\"1\"); }\n#[test]\nfn tests_charge() { assert!(charge_card(\"x\")); }\n",
        )
        .unwrap();

        assert_eq!(
            resolve_cargo_package_name(&root, "crates/billing/src/charge.rs").as_deref(),
            Some("acme-billing")
        );

        let syms = vec![
            CodeSymbol {
                path: "crates/billing/src/charge.rs".into(),
                name: "charge_card".into(),
                kind: "fn".into(),
                line: 1,
                signature: "pub fn charge_card".into(),
            },
            CodeSymbol {
                path: "crates/billing/src/charge.rs".into(),
                name: "refund_card".into(),
                kind: "fn".into(),
                line: 2,
                signature: "pub fn refund_card".into(),
            },
        ];
        let report = find_symbol_references(&root, &syms, 20);
        assert!(
            report
                .references
                .iter()
                .any(|r| r.path.ends_with("api.rs") && r.in_test_code)
        );
        assert_eq!(report.untested_symbols.len(), 1);
        assert!(report.untested_symbols[0].contains("refund_card"));

        let tests = discover_related_tests(&root, &["crates/billing/src/charge.rs".into()], 10);
        assert_eq!(tests.len(), 1);
        assert_eq!(tests[0].name, "tests_charge");

        let _ = fs::remove_dir_all(&root);
    }
}
