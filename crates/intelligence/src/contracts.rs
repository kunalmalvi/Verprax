use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContractDocument {
    pub schema_version: String,
    pub contract: ContractMeta,
    pub scope: ContractScope,
    pub requirements: Vec<ContractRequirement>,
    pub verification: ContractVerification,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContractMeta {
    pub id: String,
    pub name: String,
    pub version: u32,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContractScope {
    pub services: Vec<String>,
    pub environments: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContractRequirement {
    pub id: String,
    #[serde(default)]
    pub preconditions: Vec<String>,
    pub actions: Vec<ContractAction>,
    pub expected: Vec<String>,
    #[serde(default)]
    pub prohibited: Vec<String>,
    pub severity: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContractAction {
    pub operation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContractVerification {
    pub methods: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContractValidationReport {
    pub schema_valid: bool,
    /// A contract is NEVER marked verified merely because its YAML parses cleanly.
    pub runtime_verified: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub parsed: Option<ContractDocument>,
}

pub fn parse_and_validate_contract(raw_yaml: &str) -> ContractValidationReport {
    let parsed: ContractDocument = match serde_yaml_ng::from_str(raw_yaml) {
        Ok(doc) => doc,
        Err(err) => {
            return ContractValidationReport {
                schema_valid: false,
                runtime_verified: false,
                errors: vec![format!("YAML parse/schema error: {err}")],
                warnings: vec![],
                parsed: None,
            };
        }
    };

    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    if parsed.schema_version != "1.0" {
        errors.push(format!(
            "Unsupported schema_version '{}'; expected '1.0'",
            parsed.schema_version
        ));
    }
    if parsed.contract.id.trim().is_empty() {
        errors.push("contract.id must not be empty".into());
    }
    if parsed.contract.version == 0 {
        errors.push("contract.version must be >= 1".into());
    }
    if parsed.scope.services.is_empty() {
        errors.push("scope.services must declare at least one service".into());
    }
    if parsed.scope.environments.is_empty() {
        errors.push("scope.environments must declare at least one target environment".into());
    }
    if parsed
        .scope
        .environments
        .iter()
        .any(|e| e.eq_ignore_ascii_case("production"))
    {
        warnings.push(
            "Scope includes 'production': active execution remains blocked by default unless explicitly overridden.".into(),
        );
    }
    if parsed.requirements.is_empty() {
        errors.push("requirements must contain at least one behaviour requirement".into());
    }

    let valid_severities = ["critical", "high", "medium", "low"];
    let mut seen_ids = HashSet::new();
    for req in &parsed.requirements {
        if !seen_ids.insert(req.id.clone()) {
            errors.push(format!("Duplicate requirement id '{}'", req.id));
        }
        if req.actions.is_empty() {
            errors.push(format!("Requirement '{}' has no actions", req.id));
        }
        if req.expected.is_empty() {
            errors.push(format!("Requirement '{}' has no expected outcomes", req.id));
        }
        if !valid_severities.contains(&req.severity.as_str()) {
            errors.push(format!(
                "Requirement '{}' has invalid severity '{}'; expected critical|high|medium|low",
                req.id, req.severity
            ));
        }
    }

    if parsed.verification.methods.is_empty() {
        errors.push(
            "verification.methods must list at least one method (api, browser, state_assertion)"
                .into(),
        );
    }

    ContractValidationReport {
        schema_valid: errors.is_empty(),
        runtime_verified: false,
        errors,
        warnings,
        parsed: Some(parsed),
    }
}
