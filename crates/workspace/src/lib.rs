use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use verprax_domain::DomainError;
use verprax_security::{confine_path, is_secret_file_path};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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
    pub indexed_at: DateTime<Utc>,
}

const WORKSPACE_MARKERS: &[&str] = &[
    ".git",
    "Cargo.toml",
    "package.json",
    "pyproject.toml",
    "go.mod",
    "pom.xml",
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
    "__pycache__",
    ".ssh",
    ".aws",
    ".gnupg",
];

/// Computes a deterministic canonical workspace ID from the canonicalized root path.
/// Ensures two separate repositories with identical folder names never collide.
pub fn canonical_workspace_id(canonical_root: &Path) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical_root.to_string_lossy().as_bytes());
    let digest = hex::encode(hasher.finalize());
    format!("ws-{}", &digest[..16])
}

/// Resolves the active workspace root using the reliable priority order:
/// 1. Explicit CLI/server workspace override (`--workspace`)
/// 2. Host-provided working directory when reliable
/// 3. `VERPRAX_WORKSPACE_ROOT` environment configuration
/// 4. Bounded upward git/manifest discovery from current working directory
/// 5. Current working directory fallback
/// 6. Optional negotiated legacy MCP roots (only when explicitly supplied)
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
        if let Some(found) = find_marker_root(cwd, 4) {
            return Ok((found, "host_configured_cwd".into()));
        }
        return Ok((canonical_or_self(cwd), "host_configured_cwd".into()));
    }

    const ENV_KEY: &str = "VERPRAX_WORKSPACE_ROOT";
    if let Ok(env_root) = std::env::var(ENV_KEY) {
        let p = PathBuf::from(env_root.trim());
        if p.is_dir() {
            return Ok((canonical_or_self(&p), format!("env:{ENV_KEY}")));
        }
    }

    if let Ok(cwd) = std::env::current_dir() {
        if let Some(found) = find_marker_root(&cwd, 4) {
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

fn canonical_or_self(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn find_marker_root(start: &Path, max_depth: usize) -> Option<PathBuf> {
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from);
    let mut current = canonical_or_self(start);

    for _ in 0..=max_depth {
        // Never scan the user's entire home directory as a workspace root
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

/// Safely profiles an authorized workspace root without reading secret files or scanning outside root.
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
            if text.contains("axum") {
                frameworks.push("Axum".into());
            }
            if text.contains("rmcp") {
                frameworks.push("RMCP".into());
            }
            if text.contains("sqlx") {
                frameworks.push("SQLx".into());
            }
            if text.contains("opentelemetry") {
                otel_detected = true;
            }
            if text.contains("[workspace]") {
                for container in ["crates", "apps", "services", "packages"] {
                    let sub = canonical.join(container);
                    if let Ok(entries) = fs::read_dir(&sub) {
                        for entry in entries.flatten().take(30) {
                            let p = entry.path();
                            if p.is_dir()
                                && p.join("Cargo.toml").is_file()
                                && let Ok(rel) = p.strip_prefix(&canonical)
                            {
                                monorepo_packages.push(rel.to_string_lossy().to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    if canonical.join("package.json").is_file() {
        languages.push("TypeScript / JavaScript".into());
        build_tools.push("npm".into());
        if let Ok(text) = read_safe_workspace_file(&canonical, Path::new("package.json")) {
            if text.contains("\"react\"") {
                frameworks.push("React".into());
            }
            if text.contains("\"express\"") {
                frameworks.push("Express".into());
            }
            if text.contains("\"next\"") {
                frameworks.push("Next.js".into());
            }
            if text.contains("opentelemetry") {
                otel_detected = true;
            }
            if text.contains("\"test\"") {
                test_commands.push("npm test".into());
            }
        }
    }

    if canonical.join("pyproject.toml").is_file() || canonical.join("requirements.txt").is_file() {
        languages.push("Python".into());
        test_commands.push("pytest".into());
    }

    if canonical.join("go.mod").is_file() {
        languages.push("Go".into());
        build_tools.push("go".into());
        test_commands.push("go test ./...".into());
    }

    // Discover Reality Contract files safely inside workspace root
    const DEFAULT_CONTRACT: &str = "verprax.reality.yaml";
    if canonical.join(DEFAULT_CONTRACT).is_file() {
        contract_files.push(DEFAULT_CONTRACT.to_string());
    }
    for dir in ["contracts", "contracts/examples", ".verprax/contracts"] {
        let sub = canonical.join(dir);
        if let Ok(entries) = fs::read_dir(&sub) {
            for entry in entries.flatten().take(30) {
                let p = entry.path();
                if p.is_file()
                    && !is_secret_file_path(&p)
                    && let Some(ext) = p.extension().and_then(|e| e.to_str())
                    && (ext == "yaml" || ext == "yml")
                    && let Ok(rel) = p.strip_prefix(&canonical)
                {
                    contract_files.push(rel.to_string_lossy().to_string());
                }
            }
        }
    }

    let git_root = run_git_readonly(&canonical, &["rev-parse", "--show-toplevel"]);
    let git_branch = run_git_readonly(&canonical, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let git_commit = run_git_readonly(&canonical, &["rev-parse", "--short", "HEAD"]);
    let changed_files = run_git_readonly(&canonical, &["status", "--porcelain"])
        .map(|out| {
            out.lines()
                .filter_map(|line| line.get(3..).map(|s| s.trim().to_string()))
                .filter(|f| !f.is_empty() && !is_secret_file_path(Path::new(f)))
                .take(50)
                .collect()
        })
        .unwrap_or_default();

    Ok(WorkspaceProfile {
        workspace_id,
        workspace_slug: if workspace_slug.is_empty() {
            "workspace".into()
        } else {
            workspace_slug
        },
        name,
        root_path: canonical.to_string_lossy().to_string(),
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
        indexed_at: Utc::now(),
    })
}

/// A bounded, non-secret source line hit returned by workspace symbol/content search.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CodeSnippetHit {
    pub path: String,
    pub line: usize,
    pub snippet: String,
    pub score: usize,
}

const STOP_WORDS: &[&str] = &[
    "the", "and", "for", "with", "why", "how", "what", "when", "where", "this", "that", "from",
    "into", "have", "does", "not", "are", "was", "were", "bug", "issue", "fix", "error", "fail",
    "failed", "failing", "check", "test", "code", "file", "function",
];

/// Splits natural-language queries and identifiers (camelCase, snake_case, kebab-case, paths)
/// into normalized, stop-word-filtered search tokens.
pub fn smart_tokenize(input: &str) -> Vec<String> {
    let mut expanded = String::with_capacity(input.len() + 16);
    let chars: Vec<char> = input.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_uppercase() && idx > 0 && chars[idx - 1].is_ascii_lowercase() {
            expanded.push(' ');
        }
        expanded.push(ch.to_ascii_lowercase());
    }
    let mut tokens: Vec<String> = expanded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 2 && !STOP_WORDS.contains(t))
        .map(String::from)
        .collect();
    tokens.sort();
    tokens.dedup();
    tokens
}

fn is_searchable_source_file(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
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

/// Bounded, non-secret file discovery matching query tokens inside the authorized workspace root.
pub fn find_relevant_workspace_files(
    workspace_root: &Path,
    query: &str,
    limit: usize,
) -> Vec<String> {
    let canonical = canonical_or_self(workspace_root);
    let max_items = limit.clamp(1, 50);
    let tokens = smart_tokenize(query);

    let mut matches: Vec<(usize, String)> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(canonical.clone(), 0)];
    let mut visited = 0usize;

    while let Some((dir, depth)) = stack.pop() {
        if depth > 5 || visited > 800 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 800 {
                break;
            }
            let path = entry.path();
            if entry.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
                continue;
            }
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
            if let Ok(rel) = path.strip_prefix(&canonical) {
                let rel_str = rel.to_string_lossy().to_string();
                let lower = rel_str.to_ascii_lowercase();
                if tokens.is_empty() {
                    matches.push((1, rel_str));
                } else {
                    let score = tokens.iter().filter(|t| lower.contains(t.as_str())).count();
                    if score > 0 {
                        matches.push((score, rel_str));
                    }
                }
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

/// Bounded, non-secret symbol & content line search across source files (max 250 files, <=128 KiB each).
pub fn search_workspace_symbols_and_content(
    workspace_root: &Path,
    query: &str,
    limit: usize,
) -> Vec<CodeSnippetHit> {
    let tokens = smart_tokenize(query);
    if tokens.is_empty() {
        return vec![];
    }
    let canonical = canonical_or_self(workspace_root);
    let max_hits = limit.clamp(1, 30);
    let mut hits: Vec<CodeSnippetHit> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(canonical.clone(), 0)];
    let mut files_scanned = 0usize;

    while let Some((dir, depth)) = stack.pop() {
        if depth > 5 || files_scanned >= 250 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if files_scanned >= 250 {
                break;
            }
            let path = entry.path();
            if entry.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !IGNORED_DIRS.iter().any(|d| d.eq_ignore_ascii_case(&fname)) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if is_secret_file_path(&path) || !is_searchable_source_file(&path) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.len() > 131_072 {
                continue;
            }
            files_scanned += 1;
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(&canonical)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let rel_lower = rel.to_ascii_lowercase();
            let path_bonus = tokens
                .iter()
                .filter(|t| rel_lower.contains(t.as_str()))
                .count()
                * 2;

            let mut best_for_file: Option<CodeSnippetHit> = None;
            for (idx, line) in content.lines().enumerate() {
                let lower = line.to_ascii_lowercase();
                let line_hits = tokens.iter().filter(|t| lower.contains(t.as_str())).count();
                if line_hits == 0 {
                    continue;
                }
                let symbol_bonus = if lower.contains("fn ")
                    || lower.contains("struct ")
                    || lower.contains("function ")
                    || lower.contains("export ")
                    || lower.contains("class ")
                    || lower.contains("def ")
                {
                    2
                } else {
                    0
                };
                let score = line_hits * 3 + path_bonus + symbol_bonus;
                let replace = best_for_file
                    .as_ref()
                    .map(|b| score > b.score)
                    .unwrap_or(true);
                if replace {
                    best_for_file = Some(CodeSnippetHit {
                        path: rel.clone(),
                        line: idx + 1,
                        snippet: line.trim().chars().take(180).collect(),
                        score,
                    });
                }
            }
            if let Some(hit) = best_for_file {
                hits.push(hit);
            }
        }
    }

    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    hits.truncate(max_hits);
    hits
}

/// Scans bounded non-secret workspace files to find static importers/dependents of `changed_files`.
pub fn find_reverse_importers(
    workspace_root: &Path,
    changed_files: &[String],
    limit: usize,
) -> Vec<String> {
    if changed_files.is_empty() {
        return vec![];
    }
    let stems: Vec<String> = changed_files
        .iter()
        .filter_map(|f| Path::new(f).file_stem().and_then(|s| s.to_str()))
        .filter(|s| s.len() >= 3 && *s != "lib" && *s != "mod" && *s != "index" && *s != "main")
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if stems.is_empty() {
        return vec![];
    }

    let canonical = canonical_or_self(workspace_root);
    let mut importers = Vec::new();
    let mut stack = vec![(canonical.clone(), 0usize)];
    let mut scanned = 0usize;

    while let Some((dir, depth)) = stack.pop() {
        if depth > 5 || scanned >= 250 || importers.len() >= limit.clamp(1, 30) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if scanned >= 250 || importers.len() >= limit.clamp(1, 30) {
                break;
            }
            let path = entry.path();
            if entry.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
                continue;
            }
            let fname = entry.file_name().to_string_lossy().to_string();
            if path.is_dir() {
                if !IGNORED_DIRS.iter().any(|d| d.eq_ignore_ascii_case(&fname)) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if is_secret_file_path(&path) || !is_searchable_source_file(&path) {
                continue;
            }
            let rel = path
                .strip_prefix(&canonical)
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            if changed_files.iter().any(|c| c == &rel) {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.len() > 131_072 {
                continue;
            }
            scanned += 1;
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let head: String = content
                .lines()
                .take(60)
                .collect::<Vec<_>>()
                .join("\n")
                .to_ascii_lowercase();
            let imports_changed = stems.iter().any(|stem| {
                head.contains(&format!("use {stem}"))
                    || head.contains(&format!("verprax_{stem}"))
                    || head.contains(&format!("/{stem}'"))
                    || head.contains(&format!("/{stem}\""))
                    || head.contains(&format!("import {stem}"))
                    || head.contains(&format!("from {stem}"))
            });
            if imports_changed {
                importers.push(rel);
            }
        }
    }
    importers.sort();
    importers.dedup();
    importers
}

/// Infers targeted, fast verification commands tailored to the specific changed files before falling back
/// to full workspace suites.
pub fn infer_targeted_test_commands(
    workspace_root: &Path,
    changed_files: &[String],
    default_commands: &[String],
) -> Vec<String> {
    let mut cmds: Vec<String> = Vec::new();
    let canonical = canonical_or_self(workspace_root);

    for file in changed_files {
        let norm = file.replace('\\', "/");
        if norm.starts_with("crates/") {
            if let Some(crate_dir) = norm.split('/').nth(1) {
                let pkg = format!("verprax-{crate_dir}");
                let cmd = format!("cargo test -p {pkg}");
                if !cmds.contains(&cmd) {
                    cmds.push(cmd);
                }
            }
        } else if norm.starts_with("apps/mcp-server/") {
            let cmd = "cargo test -p verprax-mcp-server".to_string();
            if !cmds.contains(&cmd) {
                cmds.push(cmd);
            }
        } else if norm.starts_with("tests/fixtures/order-service/") {
            let cmd = "cargo test -p order-service-fixture".to_string();
            if !cmds.contains(&cmd) {
                cmds.push(cmd);
            }
        } else if norm.ends_with(".ts") || norm.ends_with(".tsx") {
            let stem = norm.trim_end_matches(".tsx").trim_end_matches(".ts");
            let candidate = format!("{stem}.test.ts");
            if canonical.join(&candidate).is_file() {
                let cmd = format!("npx --yes tsx --test {candidate}");
                if !cmds.contains(&cmd) {
                    cmds.push(cmd);
                }
            } else if norm.starts_with("server/")
                && canonical.join("server/server.test.ts").is_file()
            {
                let cmd = "npx --yes tsx --test server/server.test.ts".to_string();
                if !cmds.contains(&cmd) {
                    cmds.push(cmd);
                }
            }
        } else if norm.ends_with(".py") {
            if let Some(stem) = Path::new(&norm).file_stem().and_then(|s| s.to_str()) {
                let cmd = format!("pytest -k {stem}");
                if !cmds.contains(&cmd) {
                    cmds.push(cmd);
                }
            }
        } else if norm.ends_with(".go")
            && let Some(parent) = Path::new(&norm).parent().and_then(|p| p.to_str())
        {
            let cmd = if parent.is_empty() {
                "go test ./...".to_string()
            } else {
                format!("go test ./{parent}/...")
            };
            if !cmds.contains(&cmd) {
                cmds.push(cmd);
            }
        }
    }

    for def in default_commands {
        if !cmds.contains(def) {
            cmds.push(def.clone());
        }
    }
    cmds.truncate(8);
    cmds
}

/// Safely hashes a workspace-confined non-secret verification artifact using SHA-256.
pub fn hash_workspace_artifact(
    workspace_root: &Path,
    relative: &Path,
) -> Result<String, DomainError> {
    if is_secret_file_path(relative) {
        return Err(DomainError::Unauthorized(
            "refusing to hash secret or credential file".into(),
        ));
    }
    let confined = confine_path(workspace_root, relative)?;
    if is_secret_file_path(&confined) {
        return Err(DomainError::Unauthorized(
            "refusing to hash secret or credential file".into(),
        ));
    }
    let bytes = fs::read(&confined)
        .map_err(|e| DomainError::NotFound(format!("artifact not found or unreadable: {e}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    Ok(hex::encode(hasher.finalize()))
}

/// Returns bounded `git diff --stat` summary for change-impact context (strictly read-only).
pub fn git_diff_stat(workspace_root: &Path) -> Option<String> {
    let out = run_git_readonly(workspace_root, &["diff", "--stat", "HEAD"])?;
    Some(out.chars().take(2000).collect())
}

/// Reads a text file confined strictly within workspace_root while rejecting secret files.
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
    fs::read_to_string(&confined)
        .map_err(|e| DomainError::NotFound(format!("unable to read workspace file: {e}")))
}

fn run_git_readonly(cwd: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn identical_folder_names_produce_distinct_canonical_workspace_ids() {
        let root = tempdir().unwrap();
        let ws_a = root.path().join("team-a").join("api");
        let ws_b = root.path().join("team-b").join("api");
        fs::create_dir_all(&ws_a).unwrap();
        fs::create_dir_all(&ws_b).unwrap();

        let p_a = profile_workspace(&ws_a, "test").unwrap();
        let p_b = profile_workspace(&ws_b, "test").unwrap();
        assert_eq!(p_a.workspace_slug, "api");
        assert_eq!(p_b.workspace_slug, "api");
        assert_ne!(p_a.workspace_id, p_b.workspace_id);
        assert_ne!(p_a.root_path, p_b.root_path);
    }

    #[test]
    fn blocks_secret_files_and_path_traversal() {
        let root = tempdir().unwrap();
        fs::write(root.path().join(".env"), "API_KEY=secret").unwrap();
        fs::write(root.path().join(".env.example"), "API_KEY=placeholder").unwrap();

        assert!(read_safe_workspace_file(root.path(), Path::new(".env")).is_err());
        assert!(read_safe_workspace_file(root.path(), Path::new("../../etc/passwd")).is_err());
        assert!(read_safe_workspace_file(root.path(), Path::new(".env.example")).is_ok());
    }

    #[test]
    fn smart_content_search_and_artifact_hashing_work_safely() {
        let root = tempdir().unwrap();
        fs::create_dir_all(root.path().join("src")).unwrap();
        fs::write(
            root.path().join("src/order_service.rs"),
            "pub fn createOrderIdempotent(key: &str) -> bool { !key.is_empty() }\n",
        )
        .unwrap();
        fs::write(root.path().join("junit.xml"), "<testsuite tests=\"1\"/>").unwrap();

        let hits = search_workspace_symbols_and_content(
            root.path(),
            "why duplicate order idempotent failing",
            5,
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "src/order_service.rs");
        assert_eq!(hits[0].line, 1);

        let digest = hash_workspace_artifact(root.path(), Path::new("junit.xml")).unwrap();
        assert_eq!(digest.len(), 64);
    }
}
