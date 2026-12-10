use anyhow::{bail, Context, Result};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use verprax_brand as brand;

const BEGIN_MARKER: &str = "<!-- VERPRAX:BEGIN -->";
const END_MARKER: &str = "<!-- VERPRAX:END -->";

const SHARED_GUIDANCE: &str =
    include_str!("../../../agent-integration/shared/server-instructions.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessTarget {
    ClaudeCode,
    Codex,
    Cursor,
    Windsurf,
    GeminiCli,
    Vscode,
    Generic,
}

impl HarnessTarget {
    pub fn parse(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claudecode" => Ok(Self::ClaudeCode),
            "codex" | "openai-codex" => Ok(Self::Codex),
            "cursor" => Ok(Self::Cursor),
            "windsurf" => Ok(Self::Windsurf),
            "gemini" | "gemini-cli" => Ok(Self::GeminiCli),
            "vscode" | "copilot" | "vs-code" => Ok(Self::Vscode),
            "generic" | "mcp" => Ok(Self::Generic),
            other => bail!(
                "unsupported harness '{other}'; expected one of: claude-code, codex, cursor, windsurf, gemini-cli, vscode, generic"
            ),
        }
    }

    pub fn slug(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Codex => "codex",
            Self::Cursor => "cursor",
            Self::Windsurf => "windsurf",
            Self::GeminiCli => "gemini-cli",
            Self::Vscode => "vscode",
            Self::Generic => "generic",
        }
    }

    pub fn config_relative_path(&self) -> &'static str {
        match self {
            Self::ClaudeCode => ".mcp.json",
            Self::Codex => ".codex/config.toml",
            Self::Cursor => ".cursor/mcp.json",
            Self::Windsurf => ".windsurf/mcp_config.json",
            Self::GeminiCli => ".gemini/settings.json",
            Self::Vscode => ".vscode/mcp.json",
            Self::Generic => ".verprax/mcp-client-config.json",
        }
    }

    pub fn instruction_relative_path(&self) -> &'static str {
        match self {
            Self::ClaudeCode => "CLAUDE.md",
            Self::Codex => "AGENTS.md",
            Self::Cursor => ".cursor/rules/verprax.mdc",
            Self::Windsurf => ".windsurf/rules/verprax.md",
            Self::GeminiCli => "GEMINI.md",
            Self::Vscode => ".github/copilot-instructions.md",
            Self::Generic => "VERPRAX-MCP.md",
        }
    }

    pub fn uses_toml_config(&self) -> bool {
        matches!(self, Self::Codex)
    }

    pub fn json_root_key(&self) -> &'static str {
        match self {
            Self::Vscode => "servers",
            _ => "mcpServers",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileAction {
    pub path: String,
    pub action: String,
    pub backup_path: Option<String>,
    pub validated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub brand: String,
    pub harness: String,
    pub workspace_root: String,
    pub dry_run: bool,
    pub actions: Vec<FileAction>,
    pub manifest_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct InstallManifest {
    pub brand: String,
    pub updated_at: String,
    pub owned_entries: Vec<OwnedEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OwnedEntry {
    pub harness: String,
    pub config_path: String,
    pub instruction_path: String,
    pub installed_at: String,
}

/// Safely installs Verprax MCP server configuration and host-compatible instructions into a workspace.
/// - Supports `--dry-run` preview without touching disk
/// - Creates timestamped backups before modifying existing files
/// - Merges JSON/TOML entries and Markdown sections non-destructively (preserving unrelated user content)
/// - Validates written JSON/TOML immediately and rolls back on failure
/// - Records ownership in `.verprax/install-manifest.json`
pub fn install_harness(
    workspace_root: &Path,
    harness: HarnessTarget,
    binary_command: Option<&str>,
    dry_run: bool,
) -> Result<InstallReport> {
    let cfg = brand::current();
    let cmd = binary_command.unwrap_or(&cfg.identifiers.cli_command);
    let config_path = workspace_root.join(harness.config_relative_path());
    let instr_path = workspace_root.join(harness.instruction_relative_path());
    let manifest_path = workspace_root
        .join(&cfg.identifiers.config_dir)
        .join("install-manifest.json");

    let mut actions = Vec::new();

    // 1. Prepare merged MCP config content
    let existing_config = fs::read_to_string(&config_path).ok();
    let next_config = if harness.uses_toml_config() {
        merge_codex_toml(existing_config.as_deref(), cmd)?
    } else {
        merge_mcp_json(
            existing_config.as_deref(),
            harness.json_root_key(),
            &cfg.brand.slug,
            cmd,
            matches!(harness, HarnessTarget::Vscode),
        )?
    };

    // Validate before writing
    if harness.uses_toml_config() {
        let _: toml::Value = toml::from_str(&next_config)
            .context("generated TOML config failed pre-write validation")?;
    } else {
        let _: serde_json::Value = serde_json::from_str(&next_config)
            .context("generated JSON config failed pre-write validation")?;
    }

    let cfg_backup = if !dry_run {
        write_with_backup_and_validate(&config_path, &next_config, harness.uses_toml_config())?
    } else {
        None
    };

    actions.push(FileAction {
        path: config_path.to_string_lossy().to_string(),
        action: if existing_config.is_some() {
            if dry_run { "would_merge_config" } else { "merged_config" }
        } else if dry_run {
            "would_create_config"
        } else {
            "created_config"
        }
        .into(),
        backup_path: cfg_backup.map(|p| p.to_string_lossy().to_string()),
        validated: true,
    });

    // 2. Prepare non-destructive instruction merge
    let existing_instr = fs::read_to_string(&instr_path).ok();
    let merged_instr = merge_marked_markdown(existing_instr.as_deref(), SHARED_GUIDANCE);
    let instr_backup = if !dry_run {
        write_text_with_backup(&instr_path, &merged_instr)?
    } else {
        None
    };

    actions.push(FileAction {
        path: instr_path.to_string_lossy().to_string(),
        action: if existing_instr.is_some() {
            if dry_run {
                "would_merge_instructions"
            } else {
                "merged_instructions"
            }
        } else if dry_run {
            "would_create_instructions"
        } else {
            "created_instructions"
        }
        .into(),
        backup_path: instr_backup.map(|p| p.to_string_lossy().to_string()),
        validated: true,
    });

    // 3. Record ownership in manifest
    if !dry_run {
        let mut manifest: InstallManifest = fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| InstallManifest {
                brand: cfg.brand.name.clone(),
                updated_at: Utc::now().to_rfc3339(),
                owned_entries: vec![],
            });
        manifest.updated_at = Utc::now().to_rfc3339();
        manifest
            .owned_entries
            .retain(|e| e.harness != harness.slug());
        manifest.owned_entries.push(OwnedEntry {
            harness: harness.slug().into(),
            config_path: harness.config_relative_path().into(),
            instruction_path: harness.instruction_relative_path().into(),
            installed_at: Utc::now().to_rfc3339(),
        });
        if let Some(parent) = manifest_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?)?;
    }

    Ok(InstallReport {
        brand: cfg.brand.name.clone(),
        harness: harness.slug().into(),
        workspace_root: workspace_root.to_string_lossy().to_string(),
        dry_run,
        actions,
        manifest_path: manifest_path.to_string_lossy().to_string(),
    })
}

/// Safely removes ONLY Verprax-owned config keys and marked instruction blocks, preserving user content.
pub fn uninstall_harness(
    workspace_root: &Path,
    harness: HarnessTarget,
    dry_run: bool,
) -> Result<InstallReport> {
    let cfg = brand::current();
    let config_path = workspace_root.join(harness.config_relative_path());
    let instr_path = workspace_root.join(harness.instruction_relative_path());
    let manifest_path = workspace_root
        .join(&cfg.identifiers.config_dir)
        .join("install-manifest.json");
    let mut actions = Vec::new();

    if let Ok(raw_cfg) = fs::read_to_string(&config_path) {
        if !harness.uses_toml_config() {
            if let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw_cfg) {
                if let Some(obj) = doc
                    .get_mut(harness.json_root_key())
                    .and_then(|v| v.as_object_mut())
                {
                    if obj.remove(&cfg.brand.slug).is_some() {
                        let next = serde_json::to_string_pretty(&doc)?;
                        let bk = if !dry_run {
                            write_with_backup_and_validate(&config_path, &next, false)?
                        } else {
                            None
                        };
                        actions.push(FileAction {
                            path: config_path.to_string_lossy().to_string(),
                            action: if dry_run {
                                "would_remove_verprax_server_entry"
                            } else {
                                "removed_verprax_server_entry"
                            }
                            .into(),
                            backup_path: bk.map(|p| p.to_string_lossy().to_string()),
                            validated: true,
                        });
                    }
                }
            }
        } else {
            let cleaned = strip_marked_section(&raw_cfg);
            if cleaned != raw_cfg {
                let bk = if !dry_run {
                    write_text_with_backup(&config_path, &cleaned)?
                } else {
                    None
                };
                actions.push(FileAction {
                    path: config_path.to_string_lossy().to_string(),
                    action: if dry_run {
                        "would_remove_verprax_toml_section"
                    } else {
                        "removed_verprax_toml_section"
                    }
                    .into(),
                    backup_path: bk.map(|p| p.to_string_lossy().to_string()),
                    validated: true,
                });
            }
        }
    }

    if let Ok(raw_instr) = fs::read_to_string(&instr_path) {
        let cleaned = strip_marked_section(&raw_instr);
        if cleaned != raw_instr {
            let bk = if !dry_run {
                write_text_with_backup(&instr_path, &cleaned)?
            } else {
                None
            };
            actions.push(FileAction {
                path: instr_path.to_string_lossy().to_string(),
                action: if dry_run {
                    "would_remove_verprax_instructions"
                } else {
                    "removed_verprax_instructions"
                }
                .into(),
                backup_path: bk.map(|p| p.to_string_lossy().to_string()),
                validated: true,
            });
        }
    }

    if !dry_run {
        if let Ok(raw) = fs::read_to_string(&manifest_path) {
            if let Ok(mut manifest) = serde_json::from_str::<InstallManifest>(&raw) {
                manifest
                    .owned_entries
                    .retain(|e| e.harness != harness.slug());
                manifest.updated_at = Utc::now().to_rfc3339();
                let _ = fs::write(&manifest_path, serde_json::to_string_pretty(&manifest)?);
            }
        }
    }

    Ok(InstallReport {
        brand: cfg.brand.name.clone(),
        harness: harness.slug().into(),
        workspace_root: workspace_root.to_string_lossy().to_string(),
        dry_run,
        actions,
        manifest_path: manifest_path.to_string_lossy().to_string(),
    })
}

pub fn merge_mcp_json(
    existing: Option<&str>,
    root_key: &str,
    server_slug: &str,
    command: &str,
    include_stdio_type: bool,
) -> Result<String> {
    let mut doc: serde_json::Value = match existing {
        Some(raw) if !raw.trim().is_empty() => {
            serde_json::from_str(raw).context("existing MCP JSON file is not valid JSON")?
        }
        _ => serde_json::json!({}),
    };

    let obj = doc
        .as_object_mut()
        .context("existing MCP JSON root must be an object")?;
    if !obj.contains_key(root_key) {
        obj.insert(root_key.to_string(), serde_json::json!({}));
    }
    let servers = obj
        .get_mut(root_key)
        .and_then(|v| v.as_object_mut())
        .context("MCP servers container must be a JSON object")?;

    let entry = if include_stdio_type {
        serde_json::json!({
            "type": "stdio",
            "command": command,
            "args": ["serve", "--transport", "stdio"]
        })
    } else {
        serde_json::json!({
            "command": command,
            "args": ["serve", "--transport", "stdio"]
        })
    };
    servers.insert(server_slug.to_string(), entry);

    Ok(format!("{}\n", serde_json::to_string_pretty(&doc)?))
}

pub fn merge_codex_toml(existing: Option<&str>, command: &str) -> Result<String> {
    let block = format!(
        "# VERPRAX:BEGIN\n[mcp_servers.verprax]\ncommand = \"{command}\"\nargs = [\"serve\", \"--transport\", \"stdio\"]\n# VERPRAX:END\n"
    );
    let base = existing.unwrap_or("");
    let stripped = strip_toml_verprax_section(base);
    let merged = if stripped.trim().is_empty() {
        block
    } else {
        format!("{}\n\n{block}", stripped.trim_end())
    };
    Ok(merged)
}

pub fn merge_marked_markdown(existing: Option<&str>, guidance: &str) -> String {
    let block = format!("{BEGIN_MARKER}\n{}\n{END_MARKER}\n", guidance.trim());
    let base = existing.unwrap_or("");
    let cleaned = strip_marked_section(base);
    if cleaned.trim().is_empty() {
        block
    } else {
        format!("{}\n\n{block}", cleaned.trim_end())
    }
}

pub fn strip_marked_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (content.find(BEGIN_MARKER), content.find(END_MARKER)) {
        if end >= start {
            let after_end = end + END_MARKER.len();
            let before = content[..start].trim_end();
            let after = content[after_end..].trim_start();
            return match (before.is_empty(), after.is_empty()) {
                (true, true) => String::new(),
                (true, false) => format!("{after}\n"),
                (false, true) => format!("{before}\n"),
                (false, false) => format!("{before}\n\n{after}\n"),
            };
        }
    }
    strip_toml_verprax_section(content)
}

fn strip_toml_verprax_section(content: &str) -> String {
    const T_BEGIN: &str = "# VERPRAX:BEGIN";
    const T_END: &str = "# VERPRAX:END";
    if let (Some(start), Some(end)) = (content.find(T_BEGIN), content.find(T_END)) {
        if end >= start {
            let after_end = end + T_END.len();
            let before = content[..start].trim_end();
            let after = content[after_end..].trim_start();
            return match (before.is_empty(), after.is_empty()) {
                (true, true) => String::new(),
                (true, false) => format!("{after}\n"),
                (false, true) => format!("{before}\n"),
                (false, false) => format!("{before}\n\n{after}\n"),
            };
        }
    }
    content.to_string()
}

fn write_text_with_backup(path: &Path, next_content: &str) -> Result<Option<PathBuf>> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let backup = if path.exists() {
        let ts = Utc::now().format("%Y%m%d%H%M%S");
        let bk_name = format!(
            "{}.verprax.bak.{ts}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        let bk_path = path.with_file_name(bk_name);
        fs::copy(path, &bk_path)?;
        Some(bk_path)
    } else {
        None
    };
    fs::write(path, next_content)?;
    Ok(backup)
}

fn write_with_backup_and_validate(
    path: &Path,
    next_content: &str,
    is_toml: bool,
) -> Result<Option<PathBuf>> {
    let backup = write_text_with_backup(path, next_content)?;
    let written = fs::read_to_string(path)?;
    let valid = if is_toml {
        toml::from_str::<toml::Value>(&written).is_ok()
    } else {
        serde_json::from_str::<serde_json::Value>(&written).is_ok()
    };
    if !valid {
        if let Some(ref bk) = backup {
            let _ = fs::copy(bk, path);
        }
        bail!("post-write validation failed; restored backup");
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn install_preserves_existing_user_config_and_instructions_and_uninstalls_cleanly() {
        let dir = tempdir().unwrap();
        let mcp_path = dir.path().join(".mcp.json");
        let claude_md = dir.path().join("CLAUDE.md");

        fs::write(
            &mcp_path,
            r#"{ "mcpServers": { "other-tool": { "command": "other", "args": [] } } }"#,
        )
        .unwrap();
        fs::write(&claude_md, "# Team Rules\n\nAlways run fmt.\n").unwrap();

        let dry = install_harness(dir.path(), HarnessTarget::ClaudeCode, None, true).unwrap();
        assert!(dry.dry_run);
        assert!(!fs::read_to_string(&mcp_path).unwrap().contains("verprax"));

        let applied = install_harness(dir.path(), HarnessTarget::ClaudeCode, None, false).unwrap();
        assert_eq!(applied.actions.len(), 2);

        let updated_json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
        assert!(updated_json["mcpServers"]["other-tool"].is_object());
        assert_eq!(updated_json["mcpServers"]["verprax"]["command"], "verprax");

        let updated_md = fs::read_to_string(&claude_md).unwrap();
        assert!(updated_md.contains("# Team Rules"));
        assert!(updated_md.contains(BEGIN_MARKER));

        // Second install must be idempotent (only one Verprax section)
        install_harness(dir.path(), HarnessTarget::ClaudeCode, None, false).unwrap();
        let twice_md = fs::read_to_string(&claude_md).unwrap();
        assert_eq!(twice_md.matches(BEGIN_MARKER).count(), 1);

        // Uninstall removes ONLY Verprax content
        uninstall_harness(dir.path(), HarnessTarget::ClaudeCode, false).unwrap();
        let after_json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&mcp_path).unwrap()).unwrap();
        assert!(after_json["mcpServers"]["other-tool"].is_object());
        assert!(after_json["mcpServers"].get("verprax").is_none());

        let after_md = fs::read_to_string(&claude_md).unwrap();
        assert!(after_md.contains("# Team Rules"));
        assert!(!after_md.contains(BEGIN_MARKER));
    }
}
