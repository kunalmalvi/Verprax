use std::fs;
use std::path::{Path, PathBuf};
use verprax_core::fs_util::{atomic_write_bytes, unique_backup_path};
use verprax_core::json::Value;
use verprax_core::time::now_rfc3339;
use verprax_core::toml_edit::{escape_toml_string, validate_toml};
use verprax_core::vjson;

const SERVER_SLUG: &str = "verprax";
const CONFIG_DIR: &str = ".verprax";
const BEGIN_MARKER: &str = "<!-- VERPRAX:BEGIN -->";
const END_MARKER: &str = "<!-- VERPRAX:END -->";

const SHARED_GUIDANCE: &str =
    include_str!("../../../agent-integration/shared/server-instructions.md");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "claude" | "claude-code" | "claudecode" => Ok(Self::ClaudeCode),
            "codex" | "openai-codex" => Ok(Self::Codex),
            "cursor" => Ok(Self::Cursor),
            "windsurf" => Ok(Self::Windsurf),
            "gemini" | "gemini-cli" => Ok(Self::GeminiCli),
            "vscode" | "copilot" | "vs-code" => Ok(Self::Vscode),
            "generic" | "mcp" => Ok(Self::Generic),
            other => Err(format!(
                "unsupported harness '{other}'; expected one of: claude-code, codex, cursor, windsurf, gemini-cli, vscode, generic"
            )),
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

#[derive(Debug, Clone)]
pub struct FileAction {
    pub path: String,
    pub action: String,
    pub backup_path: Option<String>,
    pub validated: bool,
}

impl FileAction {
    pub fn to_json(&self) -> Value {
        vjson!({
            "path": (&self.path),
            "action": (&self.action),
            "backup_path": (self.backup_path.clone()),
            "validated": (self.validated)
        })
    }
}

#[derive(Debug, Clone)]
pub struct InstallReport {
    pub server: String,
    pub harness: String,
    pub workspace_root: String,
    pub dry_run: bool,
    pub actions: Vec<FileAction>,
    pub manifest_path: String,
}

impl InstallReport {
    pub fn to_json(&self) -> Value {
        let actions: Vec<Value> = self.actions.iter().map(FileAction::to_json).collect();
        vjson!({
            "server": (&self.server),
            "harness": (&self.harness),
            "workspace_root": (&self.workspace_root),
            "dry_run": (self.dry_run),
            "actions": (actions),
            "manifest_path": (&self.manifest_path)
        })
    }
}

pub fn install_harness(
    workspace_root: &Path,
    harness: HarnessTarget,
    binary_command: Option<&str>,
    dry_run: bool,
) -> Result<InstallReport, String> {
    let cmd = binary_command.unwrap_or(SERVER_SLUG);
    let config_path = workspace_root.join(harness.config_relative_path());
    let instr_path = workspace_root.join(harness.instruction_relative_path());
    let manifest_path = workspace_root
        .join(CONFIG_DIR)
        .join("install-manifest.json");
    let mut actions = Vec::new();

    let existing_config = fs::read_to_string(&config_path).ok();
    let next_config = if harness.uses_toml_config() {
        merge_codex_toml(existing_config.as_deref(), cmd)?
    } else {
        merge_mcp_json(
            existing_config.as_deref(),
            harness.json_root_key(),
            SERVER_SLUG,
            cmd,
            matches!(harness, HarnessTarget::Vscode),
        )?
    };

    if harness.uses_toml_config() {
        validate_toml(&next_config)?;
    } else {
        Value::parse(&next_config).map_err(|e| format!("generated JSON failed validation: {e}"))?;
    }

    let cfg_backup = if !dry_run {
        write_with_backup_and_validate(&config_path, &next_config, harness.uses_toml_config())?
    } else {
        None
    };

    actions.push(FileAction {
        path: config_path.to_string_lossy().replace('\\', "/"),
        action: if existing_config.is_some() {
            if dry_run {
                "would_merge_config"
            } else {
                "merged_config"
            }
        } else if dry_run {
            "would_create_config"
        } else {
            "created_config"
        }
        .into(),
        backup_path: cfg_backup.map(|p| p.to_string_lossy().replace('\\', "/")),
        validated: true,
    });

    let existing_instr = fs::read_to_string(&instr_path).ok();
    let merged_instr = merge_marked_markdown(existing_instr.as_deref(), SHARED_GUIDANCE);
    let instr_backup = if !dry_run {
        write_text_with_backup(&instr_path, &merged_instr)?
    } else {
        None
    };

    actions.push(FileAction {
        path: instr_path.to_string_lossy().replace('\\', "/"),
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
        backup_path: instr_backup.map(|p| p.to_string_lossy().replace('\\', "/")),
        validated: true,
    });

    if !dry_run {
        update_manifest(&manifest_path, harness, true)?;
    }

    Ok(InstallReport {
        server: SERVER_SLUG.to_string(),
        harness: harness.slug().into(),
        workspace_root: workspace_root.to_string_lossy().replace('\\', "/"),
        dry_run,
        actions,
        manifest_path: manifest_path.to_string_lossy().replace('\\', "/"),
    })
}

pub fn uninstall_harness(
    workspace_root: &Path,
    harness: HarnessTarget,
    dry_run: bool,
) -> Result<InstallReport, String> {
    let config_path = workspace_root.join(harness.config_relative_path());
    let instr_path = workspace_root.join(harness.instruction_relative_path());
    let manifest_path = workspace_root
        .join(CONFIG_DIR)
        .join("install-manifest.json");
    let mut actions = Vec::new();

    if let Ok(raw_cfg) = fs::read_to_string(&config_path) {
        if !harness.uses_toml_config() {
            if let Ok(mut doc) = Value::parse(&raw_cfg)
                && let Some(servers) = doc
                    .get_mut(harness.json_root_key())
                    .and_then(Value::as_object_mut)
                && servers.remove(SERVER_SLUG).is_some()
            {
                let next = format!("{}\n", doc.to_json_pretty());
                let bk = if !dry_run {
                    write_with_backup_and_validate(&config_path, &next, false)?
                } else {
                    None
                };
                actions.push(FileAction {
                    path: config_path.to_string_lossy().replace('\\', "/"),
                    action: if dry_run {
                        "would_remove_verprax_server_entry"
                    } else {
                        "removed_verprax_server_entry"
                    }
                    .into(),
                    backup_path: bk.map(|p| p.to_string_lossy().replace('\\', "/")),
                    validated: true,
                });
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
                    path: config_path.to_string_lossy().replace('\\', "/"),
                    action: if dry_run {
                        "would_remove_verprax_toml_section"
                    } else {
                        "removed_verprax_toml_section"
                    }
                    .into(),
                    backup_path: bk.map(|p| p.to_string_lossy().replace('\\', "/")),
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
                path: instr_path.to_string_lossy().replace('\\', "/"),
                action: if dry_run {
                    "would_remove_verprax_instructions"
                } else {
                    "removed_verprax_instructions"
                }
                .into(),
                backup_path: bk.map(|p| p.to_string_lossy().replace('\\', "/")),
                validated: true,
            });
        }
    }

    if !dry_run {
        let _ = update_manifest(&manifest_path, harness, false);
    }

    Ok(InstallReport {
        server: SERVER_SLUG.to_string(),
        harness: harness.slug().into(),
        workspace_root: workspace_root.to_string_lossy().replace('\\', "/"),
        dry_run,
        actions,
        manifest_path: manifest_path.to_string_lossy().replace('\\', "/"),
    })
}

fn update_manifest(manifest_path: &Path, harness: HarnessTarget, add: bool) -> Result<(), String> {
    let mut entries: Vec<Value> = fs::read_to_string(manifest_path)
        .ok()
        .and_then(|s| Value::parse(&s).ok())
        .and_then(|v| v.get_array("owned_entries").map(|a| a.to_vec()))
        .unwrap_or_default();

    entries.retain(|e| e.get_str("harness") != Some(harness.slug()));
    if add {
        entries.push(vjson!({
            "harness": (harness.slug()),
            "config_path": (harness.config_relative_path()),
            "instruction_path": (harness.instruction_relative_path()),
            "installed_at": (now_rfc3339())
        }));
    }
    let manifest = vjson!({
        "server": SERVER_SLUG,
        "updated_at": (now_rfc3339()),
        "owned_entries": (entries)
    });
    atomic_write_bytes(
        manifest_path,
        format!("{}\n", manifest.to_json_pretty()).as_bytes(),
    )
    .map_err(|e| format!("failed to write install manifest: {e}"))
}

pub fn merge_mcp_json(
    existing: Option<&str>,
    root_key: &str,
    server_slug: &str,
    command: &str,
    include_stdio_type: bool,
) -> Result<String, String> {
    let mut doc = match existing {
        Some(raw) if !raw.trim().is_empty() => {
            Value::parse(raw).map_err(|e| format!("existing MCP JSON is invalid: {e}"))?
        }
        _ => Value::object(),
    };
    let obj = doc
        .as_object_mut()
        .ok_or_else(|| "existing MCP JSON root must be an object".to_string())?;
    obj.entry(root_key.to_string())
        .or_insert_with(Value::object);
    let servers = obj
        .get_mut(root_key)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| "MCP servers container must be a JSON object".to_string())?;

    let entry = if include_stdio_type {
        vjson!({
            "type": "stdio",
            "command": command,
            "args": ["serve", "--transport", "stdio"]
        })
    } else {
        vjson!({
            "command": command,
            "args": ["serve", "--transport", "stdio"]
        })
    };
    servers.insert(server_slug.to_string(), entry);
    Ok(format!("{}\n", doc.to_json_pretty()))
}

pub fn merge_codex_toml(existing: Option<&str>, command: &str) -> Result<String, String> {
    let escaped_cmd = escape_toml_string(command);
    let block = format!(
        "# VERPRAX:BEGIN\n[mcp_servers.verprax]\ncommand = {escaped_cmd}\nargs = [\"serve\", \"--transport\", \"stdio\"]\n# VERPRAX:END\n"
    );
    let stripped = strip_toml_verprax_section(existing.unwrap_or(""));
    let merged = if stripped.trim().is_empty() {
        block
    } else {
        format!("{}\n\n{block}", stripped.trim_end())
    };
    validate_toml(&merged)?;
    Ok(merged)
}

pub fn merge_marked_markdown(existing: Option<&str>, guidance: &str) -> String {
    let block = format!("{BEGIN_MARKER}\n{}\n{END_MARKER}\n", guidance.trim());
    let cleaned = strip_marked_section(existing.unwrap_or(""));
    if cleaned.trim().is_empty() {
        block
    } else {
        format!("{}\n\n{block}", cleaned.trim_end())
    }
}

pub fn strip_marked_section(content: &str) -> String {
    if let (Some(start), Some(end)) = (content.find(BEGIN_MARKER), content.find(END_MARKER))
        && end >= start
    {
        return cut_span(content, start, end + END_MARKER.len());
    }
    strip_toml_verprax_section(content)
}

fn strip_toml_verprax_section(content: &str) -> String {
    const T_BEGIN: &str = "# VERPRAX:BEGIN";
    const T_END: &str = "# VERPRAX:END";
    if let (Some(start), Some(end)) = (content.find(T_BEGIN), content.find(T_END))
        && end >= start
    {
        return cut_span(content, start, end + T_END.len());
    }
    content.to_string()
}

fn cut_span(content: &str, start: usize, after_end: usize) -> String {
    let before = content[..start].trim_end();
    let after = content[after_end..].trim_start();
    match (before.is_empty(), after.is_empty()) {
        (true, true) => String::new(),
        (true, false) => format!("{after}\n"),
        (false, true) => format!("{before}\n"),
        (false, false) => format!("{before}\n\n{after}\n"),
    }
}

fn write_text_with_backup(path: &Path, next_content: &str) -> Result<Option<PathBuf>, String> {
    let backup = if path.exists() {
        let bk = unique_backup_path(path);
        fs::copy(path, &bk).map_err(|e| format!("failed creating backup: {e}"))?;
        Some(bk)
    } else {
        None
    };
    atomic_write_bytes(path, next_content.as_bytes())
        .map_err(|e| format!("failed writing '{}': {e}", path.display()))?;
    Ok(backup)
}

fn write_with_backup_and_validate(
    path: &Path,
    next_content: &str,
    is_toml: bool,
) -> Result<Option<PathBuf>, String> {
    let backup = write_text_with_backup(path, next_content)?;
    let written = fs::read_to_string(path).map_err(|e| e.to_string())?;
    let valid = if is_toml {
        validate_toml(&written).is_ok()
    } else {
        Value::parse(&written).is_ok()
    };
    if !valid {
        if let Some(ref bk) = backup {
            let _ = fs::copy(bk, path);
        }
        return Err("post-write validation failed; restored backup".into());
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("verprax-inst-{tag}-{}-{n}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn install_is_idempotent_creates_unique_backups_and_uninstalls_cleanly() {
        let dir = temp_dir("claude");
        let mcp = dir.join(".mcp.json");
        let md = dir.join("CLAUDE.md");
        fs::write(
            &mcp,
            r#"{ "mcpServers": { "other": { "command": "other" } } }"#,
        )
        .unwrap();
        fs::write(&md, "# Team Rules\n\nKeep zero deps.\n").unwrap();

        let dry = install_harness(&dir, HarnessTarget::ClaudeCode, None, true).unwrap();
        assert!(dry.dry_run);
        assert!(!fs::read_to_string(&mcp).unwrap().contains("verprax"));

        let r1 = install_harness(&dir, HarnessTarget::ClaudeCode, None, false).unwrap();
        let r2 = install_harness(&dir, HarnessTarget::ClaudeCode, None, false).unwrap();
        assert_ne!(r1.actions[0].backup_path, r2.actions[0].backup_path);
        assert_eq!(
            fs::read_to_string(&md)
                .unwrap()
                .matches(BEGIN_MARKER)
                .count(),
            1
        );

        uninstall_harness(&dir, HarnessTarget::ClaudeCode, false).unwrap();
        let after = Value::parse(&fs::read_to_string(&mcp).unwrap()).unwrap();
        assert!(after.get("mcpServers").unwrap().get("other").is_some());
        assert!(after.get("mcpServers").unwrap().get("verprax").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn codex_toml_escapes_windows_paths() {
        let merged =
            merge_codex_toml(Some("[other]\nenabled = true\n"), r"C:\tools\verprax.exe").unwrap();
        assert!(merged.contains(r#"command = "C:\\tools\\verprax.exe""#));
        assert!(validate_toml(&merged).is_ok());
    }
}
