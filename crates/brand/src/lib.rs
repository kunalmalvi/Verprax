use serde::Deserialize;
use std::sync::OnceLock;

const RAW_BRAND_TOML: &str = include_str!("../../../brand/brand.toml");

#[derive(Debug, Clone, Deserialize)]
pub struct BrandConfig {
    pub brand: BrandIdentity,
    pub identifiers: BrandIdentifiers,
    pub domains: BrandDomains,
    pub visual: BrandVisual,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrandIdentity {
    pub name: String,
    pub slug: String,
    pub pronunciation: String,
    pub abbreviation: String,
    pub tagline: String,
    pub supporting_statement: String,
    pub description: String,
    pub provisional_status: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrandIdentifiers {
    pub cli_command: String,
    pub crate_prefix: String,
    pub mcp_tool_prefix: String,
    pub env_prefix: String,
    pub config_dir: String,
    pub default_contract_file: String,
    pub contracts_subdir: String,
    pub repository_slug: String,
    pub repository_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrandDomains {
    pub primary_candidate: String,
    pub alternate_candidates: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrandVisual {
    pub primary_accent: String,
    pub primary_accent_hover: String,
    pub evidence_teal: String,
    pub neutral_ink: String,
    pub neutral_muted: String,
    pub surface_dark: String,
    pub surface_light: String,
    pub logo_primary: String,
    pub logo_compact: String,
    pub symbol: String,
    pub symbol_monochrome: String,
    pub icon_16: String,
    pub icon_32: String,
    pub favicon: String,
}

static BRAND: OnceLock<BrandConfig> = OnceLock::new();

/// Loads and validates the centralized brand identity from `brand/brand.toml`.
pub fn current() -> &'static BrandConfig {
    BRAND.get_or_init(|| {
        let cfg: BrandConfig =
            toml::from_str(RAW_BRAND_TOML).expect("brand/brand.toml must be valid TOML");
        validate_config(&cfg).expect("brand/brand.toml failed startup identity validation");
        cfg
    })
}

/// Validates required brand invariants at startup.
pub fn validate_config(cfg: &BrandConfig) -> Result<(), String> {
    if cfg.brand.name.trim().is_empty() {
        return Err("brand.name must not be empty".into());
    }
    if cfg.brand.slug.trim().is_empty() {
        return Err("brand.slug must not be empty".into());
    }
    if !cfg.identifiers.mcp_tool_prefix.ends_with('_') {
        return Err("identifiers.mcp_tool_prefix must end with '_'".into());
    }
    if !cfg.identifiers.env_prefix.ends_with('_') {
        return Err("identifiers.env_prefix must end with '_'".into());
    }
    if !cfg.identifiers.repository_url.starts_with("https://") {
        return Err("identifiers.repository_url must start with https://".into());
    }
    Ok(())
}

/// Formats an environment variable name using the configured brand prefix.
pub fn env_var(key: &str) -> String {
    format!("{}{}", current().identifiers.env_prefix, key)
}

/// Formats an MCP tool name using the configured brand namespace.
pub fn mcp_tool(name: &str) -> String {
    format!("{}{}", current().identifiers.mcp_tool_prefix, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_config_loads_and_validates() {
        let cfg = current();
        assert_eq!(cfg.brand.name, "Verprax");
        assert_eq!(cfg.identifiers.cli_command, "verprax");
        assert_eq!(
            cfg.identifiers.repository_url,
            "https://github.com/kunalmalvi/Verprax"
        );
        assert_eq!(env_var("DB_PATH"), "VERPRAX_DB_PATH");
        assert_eq!(mcp_tool("get_server_status"), "verprax_get_server_status");
    }
}
