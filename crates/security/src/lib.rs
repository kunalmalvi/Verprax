use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use url::Url;
use verprax_domain::{DomainError, Environment};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedactionPolicy {
    pub blocked_keys: Vec<String>,
    pub custom_patterns: Vec<String>,
}

impl Default for RedactionPolicy {
    fn default() -> Self {
        Self {
            blocked_keys: vec![
                "password".into(),
                "passwd".into(),
                "secret".into(),
                "authorization".into(),
                "cookie".into(),
                "set-cookie".into(),
                "api_key".into(),
                "apikey".into(),
                "access_token".into(),
                "refresh_token".into(),
                "private_key".into(),
                "ssn".into(),
                "credit_card".into(),
            ],
            custom_patterns: vec![],
        }
    }
}

fn secret_value_patterns() -> &'static [(&'static str, Regex)] {
    static PATTERNS: OnceLock<Vec<(&'static str, Regex)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        vec![
            (
                "bearer_token",
                Regex::new(r"(?i)Bearer\s+[A-Za-z0-9\-._~+/]+=*").unwrap(),
            ),
            (
                "jwt",
                Regex::new(r"eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}")
                    .unwrap(),
            ),
            (
                "private_key",
                Regex::new(r"-----BEGIN [A-Z ]*PRIVATE KEY-----").unwrap(),
            ),
            (
                "api_key",
                Regex::new(r"(?i)(sk|pk|ghp|AIza)[A-Za-z0-9_\-]{12,}").unwrap(),
            ),
            (
                "email",
                Regex::new(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").unwrap(),
            ),
        ]
    })
}

/// Redacts sensitive keys and secret patterns in canonical event attribute maps.
/// Returns the redacted map along with the list of redacted field names for auditability.
pub fn redact_attributes(
    attrs: &BTreeMap<String, serde_json::Value>,
    policy: &RedactionPolicy,
) -> (BTreeMap<String, serde_json::Value>, Vec<String>) {
    let mut output = BTreeMap::new();
    let mut redacted_fields = Vec::new();

    for (key, value) in attrs {
        let lower = key.to_ascii_lowercase();
        let is_blocked = policy
            .blocked_keys
            .iter()
            .any(|blocked| lower.contains(blocked));

        if is_blocked {
            redacted_fields.push(key.clone());
            output.insert(
                key.clone(),
                serde_json::Value::String(format!("[REDACTED:{}]", lower)),
            );
            continue;
        }

        if let Some(raw_str) = value.as_str() {
            let mut sanitized = raw_str.to_string();
            let mut matched = false;
            for (label, re) in secret_value_patterns() {
                if re.is_match(&sanitized) {
                    sanitized = re
                        .replace_all(&sanitized, format!("[REDACTED:{}]", label))
                        .into_owned();
                    matched = true;
                }
            }
            if matched {
                redacted_fields.push(key.clone());
            }
            output.insert(key.clone(), serde_json::Value::String(sanitized));
        } else {
            output.insert(key.clone(), value.clone());
        }
    }

    (output, redacted_fields)
}

/// Enforces that active replay or scenario execution cannot target production by default.
pub fn enforce_replay_safety(
    env: &Environment,
    explicit_override_approved: bool,
) -> Result<(), DomainError> {
    if !env.kind.allows_active_execution() && !explicit_override_approved {
        return Err(DomainError::ProductionProtected(format!(
            "Environment '{}' is production; replay is blocked by default. Re-target a synthetic test sandbox.",
            env.name
        )));
    }
    if !env.replay_permitted && !explicit_override_approved {
        return Err(DomainError::Unauthorized(format!(
            "Replay is disabled for environment '{}'",
            env.name
        )));
    }
    Ok(())
}

/// Blocks SSRF targets (non-http(s), loopback, RFC1918 private networks, cloud metadata endpoints)
/// unless explicitly listed in a project's test allowlist.
pub fn validate_replay_target_url(
    raw_url: &str,
    allowed_hosts: &[String],
) -> Result<Url, DomainError> {
    let parsed = Url::parse(raw_url)
        .map_err(|e| DomainError::Validation(format!("invalid target URL: {e}")))?;

    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return Err(DomainError::Validation(format!(
                "unsupported URL scheme '{other}'; only http and https are permitted"
            )));
        }
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| DomainError::Validation("URL missing host".into()))?;

    if allowed_hosts
        .iter()
        .any(|allowed| allowed.eq_ignore_ascii_case(host))
    {
        return Ok(parsed);
    }

    if host.eq_ignore_ascii_case("localhost") || host == "169.254.169.254" {
        return Err(DomainError::Unauthorized(format!(
            "target host '{host}' blocked by SSRF guard (not in approved sandbox allowlist)"
        )));
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        let is_restricted = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
            }
            IpAddr::V6(v6) => v6.is_loopback() || v6.is_unspecified(),
        };
        if is_restricted {
            return Err(DomainError::Unauthorized(format!(
                "private or loopback IP '{ip}' blocked by SSRF guard"
            )));
        }
    }

    Err(DomainError::Unauthorized(format!(
        "target host '{host}' is not in the project's approved replay allowlist"
    )))
}

/// Confines artifact or contract file paths strictly within a base workspace root.
pub fn confine_path(base_dir: &Path, candidate: &Path) -> Result<PathBuf, DomainError> {
    let base = base_dir
        .canonicalize()
        .map_err(|e| DomainError::Validation(format!("invalid base dir: {e}")))?;
    let joined = base.join(candidate);
    let normalized = joined
        .canonicalize()
        .map_err(|e| DomainError::Validation(format!("invalid path: {e}")))?;
    if !normalized.starts_with(&base) {
        return Err(DomainError::Unauthorized(
            "path traversal outside workspace root denied".into(),
        ));
    }
    Ok(normalized)
}

/// Returns true if a file path points to a credential, environment secret, or private key file
/// that autonomous workspace discovery must never read or expose to an AI harness.
pub fn is_secret_file_path(path: &Path) -> bool {
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    if file_name == ".env"
        || (file_name.starts_with(".env.")
            && !file_name.ends_with(".example")
            && !file_name.ends_with(".sample"))
        || file_name == ".npmrc"
        || file_name == ".netrc"
        || file_name == ".pypirc"
        || file_name == "id_rsa"
        || file_name == "id_ed25519"
        || file_name == "credentials.json"
        || file_name == "secrets.yaml"
        || file_name == "secrets.yml"
        || file_name.ends_with(".pem")
        || file_name.ends_with(".key")
        || file_name.ends_with(".p12")
        || file_name.ends_with(".pfx")
    {
        return true;
    }

    path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_ascii_lowercase();
        s == ".ssh" || s == ".aws" || s == ".gnupg"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use verprax_domain::{EnvironmentId, EnvironmentKind, ProjectId};

    #[test]
    fn redacts_secrets_and_bearer_tokens() {
        let mut attrs = BTreeMap::new();
        attrs.insert(
            "http.header.authorization".into(),
            serde_json::json!("Bearer secret_token_12345"),
        );
        attrs.insert(
            "user.note".into(),
            serde_json::json!("Contact alice@example.com"),
        );
        attrs.insert("http.status_code".into(), serde_json::json!(200));

        let (redacted, fields) = redact_attributes(&attrs, &RedactionPolicy::default());
        assert_eq!(
            redacted["http.header.authorization"],
            "[REDACTED:http.header.authorization]"
        );
        assert_eq!(redacted["user.note"], "Contact [REDACTED:email]");
        assert_eq!(redacted["http.status_code"], 200);
        assert_eq!(fields.len(), 2);
    }

    #[test]
    fn blocks_production_replay_by_default() {
        let prod = Environment {
            id: EnvironmentId::new(),
            project_id: ProjectId::new(),
            name: "prod-us-east".into(),
            kind: EnvironmentKind::Production,
            capture_bodies: false,
            replay_permitted: false,
        };
        assert!(enforce_replay_safety(&prod, false).is_err());
    }

    #[test]
    fn blocks_metadata_ssrf() {
        assert!(
            validate_replay_target_url("http://169.254.169.254/latest/meta-data", &[]).is_err()
        );
        assert!(
            validate_replay_target_url(
                "http://sandbox.local:8080/health",
                &["sandbox.local".into()]
            )
            .is_ok()
        );
    }
}
