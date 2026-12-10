use serde::Deserialize;
use std::sync::OnceLock;

const RAW_BRAND_TOML: &str = include_str!("../../brand/brand.toml");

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
    pub abbreviation: String,
    pub tagline: String,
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
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrandDomains {
    pub primary_candidate: String,
    pub alternate_candidates: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct BrandVisual {
    pub primary_accent: String,
    pub surface_dark: String,
    pub surface_light: String,
    pub logo_mark: String,
}

static BRAND: OnceLock<BrandConfig> = OnceLock::new();

/// Loads the centralized brand identity from `brand/brand.toml`.
pub fn current() -> &'static BrandConfig {
    BRAND.get_or_init(|| {
        toml::from_str(RAW_BRAND_TOML).expect("brand/brand.toml must be valid TOML")
    })
}

/// Formats an environment variable name using the configured brand prefix.
pub fn env_var(key: &str) -> String {
    format!("{}{}", current().identifiers.env_prefix, key)
}

/// Formats an MCP tool name using the configured brand namespace.
pub fn mcp_tool(name: &str) -> String {
    format!("{}{}", current().identifiers.mcp_tool_prefix, name)
}
