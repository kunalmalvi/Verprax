pub mod analysis;
pub mod artifacts;

pub use analysis::{
    DiscoveredTest, FileHotspot, RecentCommit, SymbolImpactReport, SymbolReference,
    contains_ident_word, discover_related_tests, find_symbol_references, mine_git_hotspots,
    read_safe_file_excerpt, recent_commits_for_files, resolve_cargo_package_name,
};
pub use artifacts::{ParsedArtifactSummary, verify_and_parse_artifact};

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use verprax_core::crypto::sha256_hex;
use verprax_core::fs_util::normalize_rel_path;
use verprax_core::json::Value;
use verprax_core::time::now_rfc3339;
use verprax_core::vjson;
use verprax_domain::DomainError;
use verprax_security::{confine_path, is_secret_file_path};

#[derive(Debug, Clone)]
pub struct WorkspaceProfile {
    pub workspace_id: String,
    pub workspace_slug: String,
    pub name: String,
    pub root_path: String,
    pub git_root: Option<String>,
    pub discovery_source: String,
    pub git_branch: Option<String>,
    pub git_commit: Option<String>,
    pub changed_files: Vec<String>,
    pub languages: Vec<String>,
    pub frameworks: Vec<String>,
    pub build_tools: Vec<String>,
    pub monorepo_packages: Vec<String>,
    pub test_commands: Vec<String>,
    pub contract_files: Vec<String>,
    pub otel_detected: bool,
    pub indexed_at: String,
}

impl WorkspaceProfile {
    pub fn to_json(&self) -> Value {
        vjson!({
            "id": (&self.workspace_id),
            "slug": (&self.workspace_slug),
            "name": (&self.name),
            "root_path": (&self.root_path),
            "git_root": (self.git_root.clone()),
            "discovery_source": (&self.discovery_source),
            "git_branch": (self.git_branch.clone()),
            "git_commit": (self.git_commit.clone()),
            "changed_files": (self.changed_files.clone()),
            "languages": (self.languages.clone()),
            "frameworks": (self.frameworks.clone()),
            "build_tools": (self.build_tools.clone()),
            "monorepo_packages": (self.monorepo_packages.clone()),
            "test_commands": (self.test_commands.clone()),
            "contract_files": (self.contract_files.clone()),
            "otel_detected": (self.otel_detected),
            "indexed_at": (&self.indexed_at)
        })
    }
}

#[derive(Debug, Clone)]
pub struct CodeSnippetHit {
    pub path: String,
    pub line: usize,
    pub symbol: Option<String>,
    pub snippet: String,
    pub score: f64,
}

impl CodeSnippetHit {
    pub fn to_json(&self) -> Value {
        vjson!({
            "path": (&self.path),
            "line": (self.line),
            "symbol": (self.symbol.clone()),
            "snippet": (&self.snippet),
            "score": ((self.score * 100.0).round() / 100.0)
        })
    }
}

#[derive(Debug, Clone)]
pub struct CodeSymbol {
    pub path: String,
    pub name: String,
    pub kind: String, // fn | struct | enum | trait | class | interface | def | func | table
    pub line: usize,
    pub signature: String,
}

impl CodeSymbol {
    pub fn to_json(&self) -> Value {
        vjson!({
            "path": (&self.path),
            "name": (&self.name),
            "kind": (&self.kind),
            "line": (self.line),
            "signature": (&self.signature)
        })
    }
}

#[derive(Debug, Clone)]
pub struct BlastRadiusItem {
    pub path: String,
    pub depth: usize,
    pub via_chain: Vec<String>,
}

impl BlastRadiusItem {
    pub fn to_json(&self) -> Value {
        vjson!({
            "path": (&self.path),
            "depth": (self.depth),
            "via_chain": (self.via_chain.clone())
        })
    }
}

#[derive(Debug, Clone)]
pub struct CoChangeCoupling {
    pub file: String,
    pub co_changes: usize,
    pub related_to: Vec<String>,
}

impl CoChangeCoupling {
    pub fn to_json(&self) -> Value {
        vjson!({
            "file": (&self.file),
            "co_changes": (self.co_changes),
            "related_to": (self.related_to.clone())
        })
    }
}

const WORKSPACE_MARKERS: &[&str] = &[
    ".git",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
    "pom.xml",
    "build.gradle",
    "build.gradle.kts",
    "verprax.reality.yaml",
];

const IGNORED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".venv",
    "venv",
    "__pycache__",
    ".ssh",
    ".aws",
    ".gnupg",
    ".azure",
    ".gcloud",
    ".verprax",
];

const STOP_WORDS: &[&str] = &[
    "the", "and", "for", "with", "why", "how", "what", "when", "where", "this", "that", "from",
    "into", "have", "does", "not", "are", "was", "were", "bug", "issue", "fix", "error", "fail",
    "failed", "failing", "check", "test", "code", "file", "function", "can", "you", "our", "all",
];

/// Computes deterministic canonical workspace ID from SHA-256 of canonical `root_path`.
pub fn canonical_workspace_id(canonical_root: &Path) -> String {
    let normalized = canonical_root.to_string_lossy().replace('\\', "/");
    let digest = sha256_hex(normalized.as_bytes());
    format!("ws-{}", &digest[..16])
}

/// Resolves active workspace root using reliable zero-touch priority:
/// 1. Explicit `--workspace` CLI override
/// 2. Host-provided CWD
/// 3. `VERPRAX_WORKSPACE_ROOT`
/// 4. Bounded upward marker discovery (stopping before `$HOME`)
/// 5. Current working directory
/// 6. Optional legacy MCP roots
pub fn resolve_workspace_root(
    explicit_override: Option<&Path>,
    host_cwd: Option<&Path>,
    legacy_mcp_roots: &[String],
) -> Result<(PathBuf, String), DomainError> {
    if let Some(ov) = explicit_override {
        if ov.is_dir() {
            return Ok((canonical_or_self(ov), "explicit_workspace_override".into()));
        }
        return Err(DomainError::Validation(format!(
            "configured workspace path '{}' does not exist or is not a directory",
            ov.display()
        )));
    }
    if let Some(cwd) = host_cwd
        && cwd.is_dir()
    {
        if let Some(found) = find_marker_root(cwd, 5) {
            return Ok((found, "host_configured_cwd".into()));
        }
        return Ok((canonical_or_self(cwd), "host_configured_cwd".into()));
    }
    if let Ok(env_root) = std::env::var("VERPRAX_WORKSPACE_ROOT") {
        let trimmed = env_root.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            if p.is_dir() {
                return Ok((canonical_or_self(&p), "env:VERPRAX_WORKSPACE_ROOT".into()));
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        if let Some(found) = find_marker_root(&cwd, 5) {
            return Ok((found, "local_marker_discovery".into()));
        }
        if cwd.is_dir() {
            return Ok((canonical_or_self(&cwd), "process_cwd".into()));
        }
    }
    if let Some(root_uri) = legacy_mcp_roots.first() {
        let cleaned = root_uri.strip_prefix("file://").unwrap_or(root_uri);
        let p = PathBuf::from(cleaned);
        if p.is_dir() {
            return Ok((canonical_or_self(&p), "negotiated_mcp_roots".into()));
        }
    }
    Err(DomainError::Validation(
        "unable to resolve an active workspace root; pass --workspace or set VERPRAX_WORKSPACE_ROOT"
            .into(),
    ))
}

pub(crate) fn canonical_or_self(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn find_marker_root(start: &Path, max_depth: usize) -> Option<PathBuf> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
        .map(|h| canonical_or_self(&h));
    let mut current = canonical_or_self(start);
    for _ in 0..=max_depth {
        if let Some(ref h) = home
            && &current == h
        {
            break;
        }
        if WORKSPACE_MARKERS.iter().any(|m| current.join(m).exists()) {
            return Some(current);
        }
        if !current.pop() {
            break;
        }
    }
    None
}

/// Profiles a workspace root safely without reading secret files or following symlinks outside root.
pub fn profile_workspace(
    root: &Path,
    discovery_source: &str,
) -> Result<WorkspaceProfile, DomainError> {
    let canonical = canonical_or_self(root);
    let workspace_id = canonical_workspace_id(&canonical);
    let name = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("workspace")
        .to_string();
    let workspace_slug = name
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();

    let mut languages = Vec::new();
    let mut frameworks = Vec::new();
    let mut build_tools = Vec::new();
    let mut monorepo_packages = Vec::new();
    let mut test_commands = Vec::new();
    let mut contract_files = Vec::new();
    let mut otel_detected = false;

    if canonical.join("Cargo.toml").is_file() {
        languages.push("Rust".into());
        build_tools.push("cargo".into());
        test_commands.push("cargo test --workspace".into());
        if let Ok(text) = read_safe_workspace_file(&canonical, Path::new("Cargo.toml")) {
            for (needle, label) in [
                ("axum", "Axum"),
                ("actix", "Actix"),
                ("rocket", "Rocket"),
                ("tokio", "Tokio"),
                ("rmcp", "RMCP"),
                ("sqlx", "SQLx"),
                ("verprax-core", "Verprax Zero-Dep Core"),
            ] {
                if text.contains(needle) {
                    push_unique(&mut frameworks, label);
                }
            }
            if text.contains("opentelemetry") {
                otel_detected = true;
            }
            if text.contains("[workspace]") {
                for container in ["crates", "apps", "services", "packages"] {
                    let sub = canonical.join(container);
                    if let Ok(entries) = fs::read_dir(&sub) {
                        for entry in entries.flatten().take(40) {
                            let p = entry.path();
                            if p.is_dir()
                                && p.join("Cargo.toml").is_file()
                                && let Ok(rel) = p.strip_prefix(&canonical)
                            {
                                monorepo_packages.push(normalize_rel_path(rel));
                            }
                        }
                    }
                }
                monorepo_packages.sort();
            }
        }
    }

    if canonical.join("package.json").is_file() {
        languages.push("TypeScript / JavaScript".into());
        build_tools.push("npm".into());
        if let Ok(text) = read_safe_workspace_file(&canonical, Path::new("package.json")) {
            for (needle, label) in [
                ("\"react\"", "React"),
                ("\"next\"", "Next.js"),
                ("\"express\"", "Express"),
                ("\"fastify\"", "Fastify"),
                ("\"vite\"", "Vite"),
                ("\"vitest\"", "Vitest"),
                ("\"jest\"", "Jest"),
            ] {
                if text.contains(needle) {
                    push_unique(&mut frameworks, label);
                }
            }
            if text.contains("opentelemetry") {
                otel_detected = true;
            }
            if let Ok(pkg) = Value::parse(&text)
                && let Some(scripts) = pkg.get_object("scripts")
                && scripts.contains_key("test")
            {
                test_commands.push("npm test".into());
            }
        }
    }

    if canonical.join("pyproject.toml").is_file() || canonical.join("requirements.txt").is_file() {
        languages.push("Python".into());
        build_tools.push("python".into());
        test_commands.push("pytest".into());
        if let Ok(text) = read_safe_workspace_file(&canonical, Path::new("pyproject.toml")) {
            if text.contains("fastapi") {
                push_unique(&mut frameworks, "FastAPI");
            }
            if text.contains("django") {
                push_unique(&mut frameworks, "Django");
            }
            if text.contains("opentelemetry") {
                otel_detected = true;
            }
        }
    }

    if canonical.join("go.mod").is_file() {
        languages.push("Go".into());
        build_tools.push("go".into());
        test_commands.push("go test ./...".into());
        if let Ok(text) = read_safe_workspace_file(&canonical, Path::new("go.mod"))
            && text.contains("opentelemetry")
        {
            otel_detected = true;
        }
    }

    if canonical.join("pom.xml").is_file() || canonical.join("build.gradle").is_file() {
        languages.push("Java / Kotlin".into());
        test_commands.push("mvn test".into());
    }

    // Safely discover Reality Contract YAML files
    const DEFAULT_CONTRACT: &str = "verprax.reality.yaml";
    if canonical.join(DEFAULT_CONTRACT).is_file() {
        contract_files.push(DEFAULT_CONTRACT.to_string());
    }
    for dir in ["contracts", "contracts/examples", ".verprax/contracts"] {
        let sub = canonical.join(dir);
        if let Ok(entries) = fs::read_dir(&sub) {
            for entry in entries.flatten().take(40) {
                let p = entry.path();
                if p.is_file()
                    && !is_secret_file_path(&p)
                    && let Some(ext) = p.extension().and_then(|e| e.to_str())
                    && (ext == "yaml" || ext == "yml")
                    && let Ok(rel) = p.strip_prefix(&canonical)
                {
                    let norm = normalize_rel_path(rel);
                    if !contract_files.contains(&norm) {
                        contract_files.push(norm);
                    }
                }
            }
        }
    }
    contract_files.sort();

    let git_root = run_git_readonly(&canonical, &["rev-parse", "--show-toplevel"]);
    let git_branch = run_git_readonly(&canonical, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let git_commit = run_git_readonly(&canonical, &["rev-parse", "--short", "HEAD"]);
    let changed_files = parse_git_status_files(&canonical);

    Ok(WorkspaceProfile {
        workspace_id,
        workspace_slug: if workspace_slug.is_empty() {
            "workspace".into()
        } else {
            workspace_slug
        },
        name,
        root_path: canonical.to_string_lossy().replace('\\', "/"),
        git_root,
        discovery_source: discovery_source.to_string(),
        git_branch,
        git_commit,
        changed_files,
        languages,
        frameworks,
        build_tools,
        monorepo_packages,
        test_commands,
        contract_files,
        otel_detected,
        indexed_at: now_rfc3339(),
    })
}

fn push_unique(vec: &mut Vec<String>, item: &str) {
    if !vec.iter().any(|existing| existing == item) {
        vec.push(item.to_string());
    }
}

fn parse_git_status_files(canonical: &Path) -> Vec<String> {
    let Some(out) = run_git_readonly(canonical, &["status", "--porcelain"]) else {
        return Vec::new();
    };
    let mut files = Vec::new();
    for line in out.lines() {
        let Some(raw) = line.get(3..) else {
            continue;
        };
        let path_part = match raw.split_once(" -> ") {
            Some((_, new_path)) => new_path,
            None => raw,
        }
        .trim()
        .trim_matches('"')
        .replace('\\', "/");
        if !path_part.is_empty()
            && !is_secret_file_path(Path::new(&path_part))
            && !files.contains(&path_part)
        {
            files.push(path_part);
        }
        if files.len() >= 100 {
            break;
        }
    }
    files
}

/// Splits camelCase/snake_case/kebab-case queries into normalized, lightly stemmed tokens.
pub fn smart_tokenize(input: &str) -> Vec<String> {
    let mut expanded = String::with_capacity(input.len() + 16);
    let chars: Vec<char> = input.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_uppercase()
            && idx > 0
            && (chars[idx - 1].is_ascii_lowercase() || chars[idx - 1].is_ascii_digit())
        {
            expanded.push(' ');
        }
        expanded.push(ch.to_ascii_lowercase());
    }
    let mut tokens: Vec<String> = expanded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 2 && !STOP_WORDS.contains(t))
        .map(light_stem)
        .collect();
    tokens.sort();
    tokens.dedup();
    tokens
}

/// Lightweight deterministic English suffix stemmer (no deps; aligns `orders`/`order`, `retries`/`retry`, `failing`/`fail`).
pub fn light_stem(word: &str) -> String {
    let w = word.to_ascii_lowercase();
    if w.len() <= 4 {
        return w;
    }
    if let Some(stem) = w.strip_suffix("ies")
        && stem.len() >= 2
    {
        return format!("{stem}y");
    }
    if let Some(stem) = w.strip_suffix("ing")
        && stem.len() >= 4
    {
        return stem.to_string();
    }
    if let Some(stem) = w.strip_suffix("tion")
        && stem.len() >= 3
    {
        return format!("{stem}t");
    }
    if let Some(stem) = w.strip_suffix("ed")
        && stem.len() >= 4
    {
        return stem.to_string();
    }
    if let Some(stem) = w.strip_suffix('s')
        && !w.ends_with("ss")
        && stem.len() >= 3
    {
        return stem.to_string();
    }
    w
}

pub(crate) fn is_searchable_source_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "py"
            | "go"
            | "java"
            | "kt"
            | "sql"
            | "yaml"
            | "yml"
            | "toml"
            | "json"
            | "md"
    )
}

pub(crate) fn walk_non_secret_files(
    root: &Path,
    max_files: usize,
    max_depth: usize,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > max_depth || out.len() >= max_files {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut sorted: Vec<_> = entries.flatten().collect();
        sorted.sort_by_key(|e| e.file_name());
        for entry in sorted {
            if out.len() >= max_files {
                break;
            }
            if entry.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
                continue;
            }
            let path = entry.path();
            let fname = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !IGNORED_DIRS.iter().any(|d| d.eq_ignore_ascii_case(&fname)) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if is_secret_file_path(&path) {
                continue;
            }
            out.push(path);
        }
    }
    out
}

/// Bounded, non-secret workspace file discovery matching query tokens (always forward-slash paths).
pub fn find_relevant_workspace_files(
    workspace_root: &Path,
    query: &str,
    limit: usize,
) -> Vec<String> {
    let canonical = canonical_or_self(workspace_root);
    let max_items = limit.clamp(1, 50);
    let tokens = smart_tokenize(query);

    let mut matches: Vec<(usize, String)> = Vec::new();
    for path in walk_non_secret_files(&canonical, 1000, 6) {
        let Ok(rel) = path.strip_prefix(&canonical) else {
            continue;
        };
        let rel_str = normalize_rel_path(rel);
        if tokens.is_empty() {
            matches.push((1, rel_str));
        } else {
            let lower = rel_str.to_ascii_lowercase();
            let score = tokens.iter().filter(|t| lower.contains(t.as_str())).count();
            if score > 0 {
                matches.push((score, rel_str));
            }
        }
    }
    matches.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    matches
        .into_iter()
        .take(max_items)
        .map(|(_, p)| p)
        .collect()
}

/// BM25-ranked, non-secret symbol & content search across workspace source files.
pub fn search_workspace_symbols_and_content(
    workspace_root: &Path,
    query: &str,
    limit: usize,
) -> Vec<CodeSnippetHit> {
    let tokens = smart_tokenize(query);
    if tokens.is_empty() {
        return Vec::new();
    }
    let canonical = canonical_or_self(workspace_root);
    let max_hits = limit.clamp(1, 30);

    // First pass: load bounded source files and build document-frequency table for real BM25 IDF.
    let mut docs: Vec<(String, String, usize)> = Vec::new(); // (rel_path, content, token_len)
    let mut df: BTreeMap<&str, usize> = BTreeMap::new();
    for path in walk_non_secret_files(&canonical, 600, 6) {
        if docs.len() >= 300 || !is_searchable_source_file(&path) {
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
        let lower_all = format!("{rel}\n{content}").to_ascii_lowercase();
        for t in &tokens {
            if lower_all.contains(t.as_str()) {
                *df.entry(t.as_str()).or_insert(0) += 1;
            }
        }
        let doc_len = content.split_whitespace().count().max(1);
        docs.push((rel, content, doc_len));
    }
    if docs.is_empty() {
        return Vec::new();
    }
    let n_docs = docs.len() as f64;
    let avg_dl = docs.iter().map(|d| d.2 as f64).sum::<f64>() / n_docs;

    let mut hits = Vec::new();
    for (rel, content, dl) in docs {
        let rel_lower = rel.to_ascii_lowercase();
        let mut bm25_doc = 0.0f64;
        for t in &tokens {
            let doc_freq = *df.get(t.as_str()).unwrap_or(&0) as f64;
            if doc_freq == 0.0 {
                continue;
            }
            let idf = ((n_docs - doc_freq + 0.5) / (doc_freq + 0.5) + 1.0).ln();
            let lower_content = content.to_ascii_lowercase();
            let tf_body = lower_content.matches(t.as_str()).count() as f64;
            let tf_path = if rel_lower.contains(t.as_str()) {
                3.0
            } else {
                0.0
            };
            let tf = tf_body + tf_path;
            if tf > 0.0 {
                let k1 = 1.5;
                let b = 0.75;
                let denom = tf + k1 * (1.0 - b + b * (dl as f64 / avg_dl.max(1.0)));
                bm25_doc += idf * ((tf * (k1 + 1.0)) / denom);
            }
        }
        if bm25_doc <= 0.0 {
            continue;
        }

        // Select the single highest-value line/symbol snippet inside this file.
        let mut best_line: Option<(usize, Option<String>, String, f64)> = None;
        for (idx, line) in content.lines().enumerate() {
            let lower = line.to_ascii_lowercase();
            let line_matches = tokens.iter().filter(|t| lower.contains(t.as_str())).count() as f64;
            if line_matches == 0.0 {
                continue;
            }
            let symbol = parse_symbol_decl(line).map(|(_, name)| name);
            let sym_bonus = if symbol.is_some() { 2.5 } else { 0.0 };
            let line_score = line_matches * 3.0 + sym_bonus;
            if best_line.as_ref().is_none_or(|b| line_score > b.3) {
                best_line = Some((
                    idx + 1,
                    symbol,
                    line.trim().chars().take(200).collect(),
                    line_score,
                ));
            }
        }
        let (line_no, symbol, snippet, sym_bonus) =
            best_line.unwrap_or((1, None, rel.clone(), 0.0));
        hits.push(CodeSnippetHit {
            path: rel,
            line: line_no,
            symbol,
            snippet,
            score: bm25_doc + sym_bonus * 0.25,
        });
    }

    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.path.cmp(&b.path))
    });
    hits.truncate(max_hits);
    hits
}

/// Extracts top-level / module-level symbols across Rust, TypeScript/JS, Python, Go, and SQL.
pub fn extract_file_symbols(rel_path: &str, content: &str) -> Vec<CodeSymbol> {
    let mut out = Vec::new();
    for (idx, raw) in content.lines().enumerate() {
        if let Some((kind, name)) = parse_symbol_decl(raw) {
            out.push(CodeSymbol {
                path: rel_path.to_string(),
                name,
                kind: kind.to_string(),
                line: idx + 1,
                signature: raw.trim().chars().take(160).collect(),
            });
        }
    }
    out
}

fn parse_symbol_decl(line: &str) -> Option<(&'static str, String)> {
    let t = line.trim();
    if t.starts_with("//") || t.starts_with('#') || t.starts_with("/*") || t.starts_with('*') {
        return None;
    }
    let patterns: &[(&str, &str)] = &[
        ("pub async fn ", "fn"),
        ("async fn ", "fn"),
        ("pub(crate) fn ", "fn"),
        ("pub fn ", "fn"),
        ("fn ", "fn"),
        ("pub struct ", "struct"),
        ("struct ", "struct"),
        ("pub enum ", "enum"),
        ("enum ", "enum"),
        ("pub trait ", "trait"),
        ("trait ", "trait"),
        ("export async function ", "function"),
        ("export function ", "function"),
        ("async function ", "function"),
        ("function ", "function"),
        ("export class ", "class"),
        ("class ", "class"),
        ("export interface ", "interface"),
        ("interface ", "interface"),
        ("async def ", "def"),
        ("def ", "def"),
        ("func ", "func"),
        ("CREATE TABLE IF NOT EXISTS ", "table"),
        ("CREATE TABLE ", "table"),
    ];
    for &(prefix, kind) in patterns {
        if let Some(rest) = t.strip_prefix(prefix) {
            let name_src = if kind == "func" && rest.starts_with('(') {
                // Go method receiver: func (r *Recv) MethodName(...)
                rest.split_once(')')
                    .map(|(_, r)| r.trim_start())
                    .unwrap_or(rest)
            } else {
                rest
            };
            let ident: String = name_src
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if ident.len() >= 2 {
                return Some((kind, ident));
            }
        }
    }
    None
}

/// Parses `git diff --unified=0 HEAD` hunks and maps modified lines to enclosing source symbols.
pub fn modified_symbols_from_diff(
    workspace_root: &Path,
    changed_files: &[String],
) -> Vec<CodeSymbol> {
    let canonical = canonical_or_self(workspace_root);
    let Some(diff) = run_git_readonly(&canonical, &["diff", "--unified=0", "HEAD"]) else {
        return Vec::new();
    };
    let mut current_file: Option<String> = None;
    let mut changed_lines: BTreeMap<String, Vec<usize>> = BTreeMap::new();

    for line in diff.lines() {
        if let Some(rest) = line.strip_prefix("+++ b/") {
            let norm = rest.trim().replace('\\', "/");
            if is_secret_file_path(Path::new(&norm))
                || (!changed_files.is_empty() && !changed_files.iter().any(|c| c == &norm))
            {
                current_file = None;
            } else {
                current_file = Some(norm);
            }
            continue;
        }
        if line.starts_with("@@ ")
            && let Some(ref f) = current_file
            && let Some(plus_idx) = line.find('+')
        {
            let after_plus = &line[plus_idx + 1..];
            let range = after_plus.split_whitespace().next().unwrap_or("");
            let start_line: usize = range.split(',').next().unwrap_or("0").parse().unwrap_or(0);
            if start_line > 0 {
                changed_lines.entry(f.clone()).or_default().push(start_line);
            }
        }
    }

    let mut symbols = Vec::new();
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    for (rel, lines) in changed_lines {
        let Ok(content) = read_safe_workspace_file(&canonical, Path::new(&rel)) else {
            continue;
        };
        let file_syms = extract_file_symbols(&rel, &content);
        for ln in lines {
            if let Some(enclosing) = file_syms.iter().rev().find(|s| s.line <= ln)
                && seen.insert((rel.clone(), enclosing.name.clone()))
            {
                symbols.push(enclosing.clone());
            }
        }
    }
    symbols.truncate(30);
    symbols
}

/// Computes transitive reverse-dependency blast radius (BFS up to depth 3) with shortest import chains.
pub fn compute_blast_radius(
    workspace_root: &Path,
    changed_files: &[String],
    limit: usize,
) -> Vec<BlastRadiusItem> {
    if changed_files.is_empty() {
        return Vec::new();
    }
    let canonical = canonical_or_self(workspace_root);
    let max_items = limit.clamp(1, 50);

    // Load file headers once to build accurate static import adjacency list (imported_stem -> importers).
    let mut file_heads: Vec<(String, String)> = Vec::new();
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
        let head = content
            .lines()
            .take(80)
            .collect::<Vec<_>>()
            .join("\n")
            .to_ascii_lowercase();
        file_heads.push((rel, head));
    }

    let mut queue: VecDeque<(String, usize, Vec<String>)> = VecDeque::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    for cf in changed_files {
        let norm = cf.replace('\\', "/");
        visited.insert(norm.clone());
        queue.push_back((norm.clone(), 0, vec![norm]));
    }

    let mut results = Vec::new();
    while let Some((current, depth, chain)) = queue.pop_front() {
        if depth >= 3 || results.len() >= max_items {
            continue;
        }
        let Some(token) = import_identifier_for_path(&current) else {
            continue;
        };
        for (candidate, head) in &file_heads {
            if visited.contains(candidate) {
                continue;
            }
            if file_imports_token(head, &token) {
                visited.insert(candidate.clone());
                let mut next_chain = chain.clone();
                next_chain.push(candidate.clone());
                results.push(BlastRadiusItem {
                    path: candidate.clone(),
                    depth: depth + 1,
                    via_chain: next_chain.clone(),
                });
                if results.len() >= max_items {
                    break;
                }
                queue.push_back((candidate.clone(), depth + 1, next_chain));
            }
        }
    }

    results
}

fn import_identifier_for_path(norm_path: &str) -> Option<String> {
    let p = Path::new(norm_path);
    let stem = p.file_stem().and_then(|s| s.to_str())?.to_ascii_lowercase();
    if stem == "lib" || stem == "mod" || stem == "index" || stem == "main" {
        // Use crate/package directory name for `crates/<name>/src/lib.rs`
        if norm_path.starts_with("crates/") {
            return norm_path
                .split('/')
                .nth(1)
                .map(|c| format!("verprax_{}", c.replace('-', "_")));
        }
        return None;
    }
    if stem.len() >= 3 { Some(stem) } else { None }
}

fn file_imports_token(head_lower: &str, token: &str) -> bool {
    head_lower.contains(&format!("use {token}"))
        || head_lower.contains(&format!("mod {token};"))
        || head_lower.contains(&format!("crate::{token}"))
        || head_lower.contains(&format!("{token}::"))
        || head_lower.contains(&format!("/{token}'"))
        || head_lower.contains(&format!("/{token}\""))
        || head_lower.contains(&format!("import {token}"))
        || head_lower.contains(&format!("from {token}"))
        || head_lower.contains(&format!("require('{token}"))
        || head_lower.contains(&format!("require(\"{token}"))
}

/// Mines recent read-only git history (`git log`) to discover files that frequently co-change
/// with `changed_files` — surfacing implicit runtime/schema coupling that static imports miss.
pub fn mine_git_co_changes(
    workspace_root: &Path,
    changed_files: &[String],
    limit: usize,
) -> Vec<CoChangeCoupling> {
    if changed_files.is_empty() {
        return Vec::new();
    }
    let canonical = canonical_or_self(workspace_root);
    let Some(log_out) = run_git_readonly(
        &canonical,
        &[
            "log",
            "-n",
            "120",
            "--name-only",
            "--pretty=format:__COMMIT__",
        ],
    ) else {
        return Vec::new();
    };

    let target_set: BTreeSet<String> = changed_files.iter().map(|f| f.replace('\\', "/")).collect();
    let mut counts: BTreeMap<String, (usize, BTreeSet<String>)> = BTreeMap::new();

    for commit_block in log_out.split("__COMMIT__") {
        let files: Vec<String> = commit_block
            .lines()
            .map(|l| l.trim().replace('\\', "/"))
            .filter(|l| !l.is_empty() && !is_secret_file_path(Path::new(l)))
            .collect();
        if files.is_empty() || files.len() > 40 {
            continue; // skip huge bulk refactor commits that add noise
        }
        let touched_targets: Vec<&String> =
            files.iter().filter(|f| target_set.contains(*f)).collect();
        if touched_targets.is_empty() {
            continue;
        }
        for other in &files {
            if target_set.contains(other) {
                continue;
            }
            let entry = counts
                .entry(other.clone())
                .or_insert_with(|| (0, BTreeSet::new()));
            entry.0 += 1;
            for t in &touched_targets {
                entry.1.insert((*t).clone());
            }
        }
    }

    let mut out: Vec<CoChangeCoupling> = counts
        .into_iter()
        .filter(|(_, (count, _))| *count >= 2)
        .map(|(file, (co_changes, rel))| CoChangeCoupling {
            file,
            co_changes,
            related_to: rel.into_iter().collect(),
        })
        .collect();
    out.sort_by(|a, b| {
        b.co_changes
            .cmp(&a.co_changes)
            .then_with(|| a.file.cmp(&b.file))
    });
    out.truncate(limit.clamp(1, 20));
    out
}

/// Infers targeted, fast verification commands tailored to modified files before full-suite fallback.
pub fn infer_targeted_test_commands(
    workspace_root: &Path,
    changed_files: &[String],
    default_commands: &[String],
) -> Vec<String> {
    let mut cmds: Vec<String> = Vec::new();
    let canonical = canonical_or_self(workspace_root);

    for file in changed_files {
        let norm = file.replace('\\', "/");
        if norm.ends_with(".rs")
            && let Some(pkg) = resolve_cargo_package_name(&canonical, &norm)
        {
            push_unique(&mut cmds, &format!("cargo test -p {pkg}"));
        } else if norm.ends_with(".py")
            && let Some(stem) = Path::new(&norm).file_stem().and_then(|s| s.to_str())
        {
            push_unique(&mut cmds, &format!("pytest -k {stem}"));
        } else if norm.ends_with(".go")
            && let Some(parent) = Path::new(&norm).parent().and_then(|p| p.to_str())
        {
            let cmd = if parent.is_empty() {
                "go test ./...".to_string()
            } else {
                format!("go test ./{parent}/...")
            };
            push_unique(&mut cmds, &cmd);
        } else if (norm.ends_with(".ts") || norm.ends_with(".tsx") || norm.ends_with(".js"))
            && canonical.join("package.json").is_file()
        {
            push_unique(&mut cmds, "npm test");
        }
    }
    for def in default_commands {
        push_unique(&mut cmds, def);
    }
    cmds.truncate(8);
    cmds
}

/// Safely hashes a workspace-confined non-secret file using pure-Rust SHA-256.
pub fn hash_workspace_artifact(
    workspace_root: &Path,
    relative: &Path,
) -> Result<String, DomainError> {
    Ok(verify_and_parse_artifact(workspace_root, relative)?.sha256)
}

pub fn git_diff_stat(workspace_root: &Path) -> Option<String> {
    let out = run_git_readonly(workspace_root, &["diff", "--stat", "HEAD"])?;
    Some(out.chars().take(2500).collect())
}

/// Reads a text file strictly confined inside `workspace_root`, unconditionally blocking secret files.
pub fn read_safe_workspace_file(
    workspace_root: &Path,
    relative: &Path,
) -> Result<String, DomainError> {
    if is_secret_file_path(relative) {
        return Err(DomainError::Unauthorized(
            "refusing to read secret, .env, or private key file".into(),
        ));
    }
    let confined = confine_path(workspace_root, relative)?;
    if is_secret_file_path(&confined) {
        return Err(DomainError::Unauthorized(
            "refusing to read secret, .env, or private key file".into(),
        ));
    }
    let meta = fs::metadata(&confined)
        .map_err(|e| DomainError::NotFound(format!("unable to stat file: {e}")))?;
    if meta.len() > 2 * 1024 * 1024 {
        return Err(DomainError::Validation(
            "refusing to read file larger than 2 MiB".into(),
        ));
    }
    fs::read_to_string(&confined)
        .map_err(|e| DomainError::NotFound(format!("unable to read workspace file: {e}")))
}

pub(crate) fn run_git_readonly(cwd: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_workspace(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("verprax-ws-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn identical_folder_names_produce_distinct_canonical_workspace_ids() {
        let root = temp_workspace("ids");
        let ws_a = root.join("team-a").join("api");
        let ws_b = root.join("team-b").join("api");
        fs::create_dir_all(&ws_a).unwrap();
        fs::create_dir_all(&ws_b).unwrap();

        let p_a = profile_workspace(&ws_a, "test").unwrap();
        let p_b = profile_workspace(&ws_b, "test").unwrap();
        assert_eq!(p_a.workspace_slug, "api");
        assert_eq!(p_b.workspace_slug, "api");
        assert_ne!(p_a.workspace_id, p_b.workspace_id);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn bm25_search_blast_radius_and_artifact_parsing_work() {
        let root = temp_workspace("search");
        fs::create_dir_all(root.join("src")).unwrap();
        fs::write(
            root.join("src/order_service.rs"),
            "pub fn createOrderIdempotent(key: &str) -> bool { !key.is_empty() }\n",
        )
        .unwrap();
        fs::write(
            root.join("src/api_handler.rs"),
            "use crate::order_service::createOrderIdempotent;\npub fn handle() {}\n",
        )
        .unwrap();
        fs::write(
            root.join("src/server.rs"),
            "use crate::api_handler::handle;\npub fn start() {}\n",
        )
        .unwrap();
        fs::write(root.join(".env"), "API_KEY=secret").unwrap();
        fs::write(root.join("junit.xml"), "<testsuite tests=\"2\" failures=\"1\"><testcase name=\"dup\"><failure/></testcase></testsuite>").unwrap();

        let hits = search_workspace_symbols_and_content(
            &root,
            "why duplicate order idempotent failing",
            5,
        );
        assert!(!hits.is_empty());
        assert_eq!(hits[0].path, "src/order_service.rs");
        assert_eq!(hits[0].symbol.as_deref(), Some("createOrderIdempotent"));

        let radius = compute_blast_radius(&root, &["src/order_service.rs".into()], 10);
        assert_eq!(radius.len(), 2);
        assert_eq!(radius[0].path, "src/api_handler.rs");
        assert_eq!(radius[0].depth, 1);
        assert_eq!(radius[1].path, "src/server.rs");
        assert_eq!(radius[1].depth, 2);

        let art = verify_and_parse_artifact(&root, Path::new("junit.xml")).unwrap();
        assert_eq!(art.format, "junit_xml");
        assert_eq!(art.tests_total, Some(2));
        assert_eq!(art.tests_failed, Some(1));
        assert_eq!(art.failing_test_names, vec!["dup"]);
        assert!(read_safe_workspace_file(&root, Path::new(".env")).is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
