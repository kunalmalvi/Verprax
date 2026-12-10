use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use verprax_brand as brand;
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

    if let Some(cwd) = host_cwd {
        if cwd.is_dir() {
            if let Some(found) = find_marker_root(cwd, 4) {
                return Ok((found, "host_configured_cwd".into()));
            }
            return Ok((canonical_or_self(cwd), "host_configured_cwd".into()));
        }
    }

    let env_key = brand::env_var("WORKSPACE_ROOT");
    if let Ok(env_root) = std::env::var(&env_key) {
        let p = PathBuf::from(env_root.trim());
        if p.is_dir() {
            return Ok((canonical_or_self(&p), format!("env:{env_key}")));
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
        if let Some(ref h) = home {
            if &current == h {
                break;
            }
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
            if text.contains("axum") { frameworks.push("Axum".into()); }
            if text.contains("rmcp") { frameworks.push("RMCP".into()); }
            if text.contains("sqlx") { frameworks.push("SQLx".into()); }
            if text.contains("opentelemetry") { otel_detected = true; }
            if text.contains("[workspace]") {
                for container in ["crates", "apps", "services", "packages"] {
                    let sub = canonical.join(container);
                    if let Ok(entries) = fs::read_dir(&sub) {
                        for entry in entries.flatten().take(30) {
                            let p = entry.path();
                            if p.is_dir() && p.join("Cargo.toml").is_file() {
                                if let Ok(rel) = p.strip_prefix(&canonical) {
                                    monorepo_packages.push(rel.to_string_lossy().to_string());
                                }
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
            if text.contains("\"react\"") { frameworks.push("React".into()); }
            if text.contains("\"express\"") { frameworks.push("Express".into()); }
            if text.contains("\"next\"") { frameworks.push("Next.js".into()); }
            if text.contains("opentelemetry") { otel_detected = true; }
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
    let default_contract = &brand::current().identifiers.default_contract_file;
    if canonical.join(default_contract).is_file() {
        contract_files.push(default_contract.clone());
    }
    for dir in ["contracts", "contracts/examples", ".verprax/contracts"] {
        let sub = canonical.join(dir);
        if let Ok(entries) = fs::read_dir(&sub) {
            for entry in entries.flatten().take(30) {
                let p = entry.path();
                if p.is_file() && !is_secret_file_path(&p) {
                    if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                        if ext == "yaml" || ext == "yml" {
                            if let Ok(rel) = p.strip_prefix(&canonical) {
                                contract_files.push(rel.to_string_lossy().to_string());
                            }
                        }
                    }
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

/// Bounded, non-secret file discovery matching query tokens inside the authorized workspace root.
pub fn find_relevant_workspace_files(
    workspace_root: &Path,
    query: &str,
    limit: usize,
) -> Vec<String> {
    let canonical = canonical_or_self(workspace_root);
    let max_items = limit.clamp(1, 50);
    let tokens: Vec<String> = query
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .filter(|t| t.len() >= 2)
        .map(String::from)
        .collect();

    let mut matches: Vec<(usize, String)> = Vec::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(canonical.clone(), 0)];
    let mut visited = 0usize;

    while let Some((dir, depth)) = stack.pop() {
        if depth > 4 || visited > 600 {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 600 {
                break;
            }
            let path = entry.path();
            // Do not follow symlinks during bounded traversal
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
    matches.into_iter().take(max_items).map(|(_, p)| p).collect()
}

/// Returns bounded `git diff --stat` summary for change-impact context (strictly read-only).
pub fn git_diff_stat(workspace_root: &Path) -> Option<String> {
    let out = run_git_readonly(workspace_root, &["diff", "--stat", "HEAD"])?;
    Some(out.chars().take(2000).collect())
}

/// Reads a text file confined strictly within workspace_root while rejecting secret files.
pub fn read_safe_workspace_file(workspace_root: &Path, relative: &Path) -> Result<String, DomainError> {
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
    let output = Command::new("git").args(args).current_dir(cwd).output().ok()?;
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
}
