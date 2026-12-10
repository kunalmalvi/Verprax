use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use verprax_brand as brand;
use verprax_domain::DomainError;
use verprax_security::{confine_path, is_secret_file_path};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceProfile {
    pub workspace_slug: String,
    pub name: String,
    pub root_path: String,
    pub discovery_source: String,
    pub git_branch: Option<String>,
    pub git_commit: Option<String>,
    pub changed_files: Vec<String>,
    pub languages: Vec<String>,
    pub frameworks: Vec<String>,
    pub build_tools: Vec<String>,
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

/// Resolves the active workspace root using the strict 5-level priority chain:
/// 1. MCP client-provided root URI (file://...)
/// 2. Explicit host-configured working directory
/// 3. VERPRAX_WORKSPACE_ROOT environment variable
/// 4. Upward marker scan bounded strictly inside the starting directory
/// 5. Current working directory fallback
pub fn resolve_workspace_root(
    mcp_roots: &[String],
    configured_cwd: Option<&Path>,
) -> Result<(PathBuf, String), DomainError> {
    if let Some(root_uri) = mcp_roots.first() {
        let cleaned = root_uri.strip_prefix("file://").unwrap_or(root_uri);
        let p = PathBuf::from(cleaned);
        if p.is_dir() {
            return Ok((canonical_or_self(&p), "mcp_client_roots".into()));
        }
    }

    if let Some(cwd) = configured_cwd {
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

    let cwd = std::env::current_dir()
        .map_err(|e| DomainError::Validation(format!("unable to read current directory: {e}")))?;

    if let Some(found) = find_marker_root(&cwd, 4) {
        return Ok((found, "local_marker_discovery".into()));
    }

    Ok((canonical_or_self(&cwd), "process_cwd".into()))
}

fn canonical_or_self(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

fn find_marker_root(start: &Path, max_depth: usize) -> Option<PathBuf> {
    let mut current = canonical_or_self(start);
    for _ in 0..=max_depth {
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
    let mut test_commands = Vec::new();
    let mut contract_files = Vec::new();
    let mut otel_detected = false;

    if canonical.join("Cargo.toml").is_file() {
        languages.push("Rust".into());
        build_tools.push("cargo".into());
        test_commands.push("cargo test".into());
        if let Ok(text) = read_safe_workspace_file(&canonical, Path::new("Cargo.toml")) {
            if text.contains("axum") { frameworks.push("Axum".into()); }
            if text.contains("rmcp") { frameworks.push("RMCP".into()); }
            if text.contains("opentelemetry") { otel_detected = true; }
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
    for dir in ["contracts", ".verprax/contracts"] {
        let sub = canonical.join(dir);
        if let Ok(entries) = fs::read_dir(&sub) {
            for entry in entries.flatten() {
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

    let git_branch = run_git_readonly(&canonical, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let git_commit = run_git_readonly(&canonical, &["rev-parse", "--short", "HEAD"]);
    let changed_files = run_git_readonly(&canonical, &["status", "--porcelain"])
        .map(|out| {
            out.lines()
                .filter_map(|line| line.get(3..).map(|s| s.trim().to_string()))
                .filter(|f| !f.is_empty() && !is_secret_file_path(Path::new(f)))
                .take(40)
                .collect()
        })
        .unwrap_or_default();

    Ok(WorkspaceProfile {
        workspace_slug: if workspace_slug.is_empty() { "workspace".into() } else { workspace_slug },
        name,
        root_path: canonical.to_string_lossy().to_string(),
        discovery_source: discovery_source.to_string(),
        git_branch,
        git_commit,
        changed_files,
        languages,
        frameworks,
        build_tools,
        test_commands,
        contract_files,
        otel_detected,
        indexed_at: Utc::now(),
    })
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
