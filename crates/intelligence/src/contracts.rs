use std::collections::HashSet;
use verprax_core::json::Value;
use verprax_core::vjson;
use verprax_core::yaml::parse_yaml;
use verprax_domain::{
    CanonicalEvent, ContractRequirementStatus, DiscoveredWorkflow, EventStatus, VerificationRecord,
};

#[derive(Debug, Clone)]
pub struct ContractDocument {
    pub schema_version: String,
    pub contract: ContractMeta,
    pub scope: ContractScope,
    pub requirements: Vec<ContractRequirement>,
    pub verification_methods: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ContractMeta {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ContractScope {
    pub services: Vec<String>,
    pub environments: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ContractRequirement {
    pub id: String,
    pub preconditions: Vec<String>,
    pub actions: Vec<String>,
    pub expected: Vec<String>,
    pub prohibited: Vec<String>,
    pub severity: String,
}

#[derive(Debug, Clone)]
pub struct ContractValidationReport {
    pub schema_valid: bool,
    /// NEVER true solely because YAML parses cleanly; requires `evaluate_contract_against_runtime`.
    pub runtime_verified: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub parsed: Option<ContractDocument>,
}

impl ContractValidationReport {
    pub fn to_json(&self) -> Value {
        let doc_json = self.parsed.as_ref().map(|d| {
            let reqs: Vec<Value> = d
                .requirements
                .iter()
                .map(|r| {
                    vjson!({
                        "id": (&r.id),
                        "severity": (&r.severity),
                        "actions": (r.actions.clone()),
                        "expected": (r.expected.clone()),
                        "prohibited": (r.prohibited.clone())
                    })
                })
                .collect();
            vjson!({
                "schema_version": (&d.schema_version),
                "id": (&d.contract.id),
                "name": (&d.contract.name),
                "version": (d.contract.version),
                "description": (d.contract.description.clone()),
                "services": (d.scope.services.clone()),
                "environments": (d.scope.environments.clone()),
                "requirements": (reqs),
                "verification_methods": (d.verification_methods.clone())
            })
        });
        vjson!({
            "schema_valid": (self.schema_valid),
            "runtime_verified": (self.runtime_verified),
            "errors": (self.errors.clone()),
            "warnings": (self.warnings.clone()),
            "parsed": (doc_json)
        })
    }
}

/// Parses and validates a Reality Contract YAML document using zero-dependency safe YAML parser.
pub fn parse_and_validate_contract(raw_yaml: &str) -> ContractValidationReport {
    let val = match parse_yaml(raw_yaml) {
        Ok(v) => v,
        Err(e) => {
            return ContractValidationReport {
                schema_valid: false,
                runtime_verified: false,
                errors: vec![e.to_string()],
                warnings: vec![],
                parsed: None,
            };
        }
    };

    let mut errors = Vec::new();
    let mut warnings = Vec::new();

    let schema_version = val.get_str("schema_version").unwrap_or("").to_string();
    if schema_version != "1.0" {
        errors.push(format!(
            "Unsupported schema_version '{schema_version}'; expected '1.0'"
        ));
    }

    let c_obj = val.get("contract");
    let c_id = c_obj
        .and_then(|c| c.get_str("id"))
        .unwrap_or("")
        .trim()
        .to_string();
    let c_name = c_obj
        .and_then(|c| c.get_str("name"))
        .unwrap_or("")
        .trim()
        .to_string();
    let c_version = c_obj.and_then(|c| c.get_u64("version")).unwrap_or(0) as u32;
    let c_desc = c_obj
        .and_then(|c| c.get_str("description"))
        .map(String::from);

    if c_id.is_empty() {
        errors.push("contract.id must not be empty".into());
    }
    if c_name.is_empty() {
        errors.push("contract.name must not be empty".into());
    }
    if c_version == 0 {
        errors.push("contract.version must be >= 1".into());
    }

    let scope = val.get("scope");
    let services = scope
        .and_then(|s| s.get_array("services"))
        .map(extract_str_vec)
        .unwrap_or_default();
    let environments = scope
        .and_then(|s| s.get_array("environments"))
        .map(extract_str_vec)
        .unwrap_or_default();

    if services.is_empty() {
        errors.push("scope.services must declare at least one service".into());
    }
    if environments.is_empty() {
        errors.push("scope.environments must declare at least one target environment".into());
    }
    if environments.iter().any(|e| {
        let l = e.to_ascii_lowercase();
        l == "production" || l == "prod" || l == "live"
    }) {
        warnings.push(
            "Scope includes 'production': active execution remains blocked by default.".into(),
        );
    }

    let mut requirements = Vec::new();
    let valid_sev = ["critical", "high", "medium", "low"];
    let mut seen_ids = HashSet::new();
    if let Some(req_arr) = val.get_array("requirements") {
        for req in req_arr {
            let rid = req.get_str("id").unwrap_or("").trim().to_string();
            if rid.is_empty() {
                errors.push("requirement.id must not be empty".into());
            } else if !seen_ids.insert(rid.clone()) {
                errors.push(format!("Duplicate requirement id '{rid}'"));
            }
            let actions: Vec<String> = req
                .get_array("actions")
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| a.get_str("operation").or_else(|| a.as_str()))
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            let expected = req
                .get_array("expected")
                .map(extract_str_vec)
                .unwrap_or_default();
            let prohibited = req
                .get_array("prohibited")
                .map(extract_str_vec)
                .unwrap_or_default();
            let preconditions = req
                .get_array("preconditions")
                .map(extract_str_vec)
                .unwrap_or_default();
            let severity = req.get_str("severity").unwrap_or("").to_ascii_lowercase();

            if actions.is_empty() {
                errors.push(format!("Requirement '{rid}' has no actions"));
            }
            if expected.is_empty() {
                errors.push(format!("Requirement '{rid}' has no expected outcomes"));
            }
            if !valid_sev.contains(&severity.as_str()) {
                errors.push(format!(
                    "Requirement '{rid}' has invalid severity '{severity}'; expected critical|high|medium|low"
                ));
            }
            requirements.push(ContractRequirement {
                id: rid,
                preconditions,
                actions,
                expected,
                prohibited,
                severity,
            });
        }
    }
    if requirements.is_empty() {
        errors.push("requirements must contain at least one behaviour requirement".into());
    }

    let verification_methods = val
        .get("verification")
        .and_then(|v| v.get_array("methods"))
        .map(extract_str_vec)
        .unwrap_or_default();
    if verification_methods.is_empty() {
        errors.push(
            "verification.methods must list at least one method (api, browser, state_assertion)"
                .into(),
        );
    }

    let parsed = Some(ContractDocument {
        schema_version,
        contract: ContractMeta {
            id: c_id,
            name: c_name,
            version: c_version,
            description: c_desc,
        },
        scope: ContractScope {
            services,
            environments,
        },
        requirements,
        verification_methods,
    });

    ContractValidationReport {
        schema_valid: errors.is_empty(),
        runtime_verified: false,
        errors,
        warnings,
        parsed,
    }
}

/// Evaluates every requirement of a valid Reality Contract against REAL observed runtime telemetry
/// and independently corroborated verification records.
/// Only returns `runtime_verified = true` when EVERY requirement has real passing evidence with zero violations.
pub fn evaluate_contract_against_runtime(
    doc: &ContractDocument,
    events: &[CanonicalEvent],
    verifications: &[VerificationRecord],
) -> (bool, Vec<ContractRequirementStatus>) {
    let mut statuses = Vec::new();
    let mut all_verified = !doc.requirements.is_empty();

    for req in &doc.requirements {
        let mut matched_spans: Vec<&CanonicalEvent> = Vec::new();
        for op in &req.actions {
            let op_lower = op.to_ascii_lowercase();
            for ev in events {
                let svc_ok = doc
                    .scope
                    .services
                    .iter()
                    .any(|s| ev.service_name.eq_ignore_ascii_case(s));
                let op_match = ev.operation_name.to_ascii_lowercase().contains(&op_lower)
                    || ev
                        .normalized_operation
                        .to_ascii_lowercase()
                        .contains(&op_lower)
                    || op_lower.contains(&ev.normalized_operation.to_ascii_lowercase());
                if (svc_ok || doc.scope.services.is_empty()) && op_match {
                    matched_spans.push(ev);
                }
            }
        }

        if !matched_spans.is_empty() {
            let err_spans: Vec<&&CanonicalEvent> = matched_spans
                .iter()
                .filter(|e| e.status != EventStatus::Success)
                .collect();
            let refs: Vec<String> = matched_spans
                .iter()
                .take(5)
                .map(|e| e.trace_id.clone())
                .collect();

            // Evaluate prohibited invariants (unredacted secrets, duplicate key violations)
            let mut violations = Vec::new();
            for proh in &req.prohibited {
                let pl = proh.to_ascii_lowercase();
                if (pl.contains("secret") || pl.contains("authorization") || pl.contains("token"))
                    && matched_spans
                        .iter()
                        .any(|ev| span_has_unredacted_secret(ev))
                {
                    violations.push(format!("Prohibited invariant violated: '{proh}' (unredacted secret pattern detected)"));
                }
                if pl.contains("duplicate")
                    && matched_spans.iter().any(|ev| {
                        ev.attributes
                            .get("db.duplicate_key_violation")
                            .and_then(Value::as_bool)
                            == Some(true)
                    })
                {
                    violations.push(format!("Prohibited invariant violated: '{proh}' (db.duplicate_key_violation=true observed)"));
                }
            }

            // Evaluate explicit millisecond latency SLA parsed from `expected` strings (e.g., "<= 500ms")
            let mut durs: Vec<u64> = matched_spans.iter().map(|e| e.duration_ms).collect();
            durs.sort_unstable();
            let p95_idx = ((durs.len() as f64) * 0.95).ceil() as usize;
            let p95_ms = durs.get(p95_idx.saturating_sub(1)).copied().unwrap_or(0);
            for exp in &req.expected {
                if let Some(budget_ms) = extract_latency_budget_ms(exp)
                    && p95_ms > budget_ms
                {
                    violations.push(format!(
                        "Latency SLA violated: observed p95={p95_ms}ms exceeds declared budget <={budget_ms}ms ('{exp}')"
                    ));
                }
            }

            if !err_spans.is_empty() || !violations.is_empty() {
                all_verified = false;
                let mut note_parts = Vec::new();
                if !err_spans.is_empty() {
                    note_parts.push(format!(
                        "{} of {} matching runtime span(s) ended in error/timeout.",
                        err_spans.len(),
                        matched_spans.len()
                    ));
                }
                note_parts.extend(violations);
                statuses.push(ContractRequirementStatus {
                    requirement_id: req.id.clone(),
                    status: "runtime_observed_fail".into(),
                    evidence_refs: refs,
                    notes: note_parts.join(" "),
                });
            } else {
                statuses.push(ContractRequirementStatus {
                    requirement_id: req.id.clone(),
                    status: "runtime_observed_pass".into(),
                    evidence_refs: refs,
                    notes: format!(
                        "{} matching runtime span(s) succeeded (p95={p95_ms}ms) with zero prohibited violations.",
                        matched_spans.len()
                    ),
                });
            }
            continue;
        }

        // Check corroborated artifact verifications mentioning the requirement id or action
        let corr = verifications.iter().find(|v| {
            v.evidence_class.is_independently_verified()
                && (v
                    .summary
                    .to_ascii_lowercase()
                    .contains(&req.id.to_ascii_lowercase())
                    || v.command_or_scenario
                        .to_ascii_lowercase()
                        .contains(&doc.contract.id.to_ascii_lowercase()))
        });
        if let Some(v) = corr {
            if v.status == "passed" {
                statuses.push(ContractRequirementStatus {
                    requirement_id: req.id.clone(),
                    status: "artifact_verified".into(),
                    evidence_refs: vec![v.id.clone()],
                    notes: format!(
                        "Corroborated by verification run '{}' ({}).",
                        v.command_or_scenario,
                        v.evidence_class.as_str()
                    ),
                });
            } else {
                all_verified = false;
                statuses.push(ContractRequirementStatus {
                    requirement_id: req.id.clone(),
                    status: "runtime_observed_fail".into(),
                    evidence_refs: vec![v.id.clone()],
                    notes: format!(
                        "Corroborated verification '{}' failed.",
                        v.command_or_scenario
                    ),
                });
            }
            continue;
        }

        all_verified = false;
        statuses.push(ContractRequirementStatus {
            requirement_id: req.id.clone(),
            status: "unobserved".into(),
            evidence_refs: vec![],
            notes: "No matching runtime OTLP spans or corroborated test artifacts recorded yet."
                .into(),
        });
    }

    (all_verified, statuses)
}

/// Synthesizes a real candidate Reality Contract YAML draft from observed workflows and workspace context.
pub fn synthesize_contract_yaml(
    slug: &str,
    requested_workflow: Option<&str>,
    workflows: &[DiscoveredWorkflow],
) -> String {
    let target = if let Some(req) = requested_workflow {
        let l = req.to_ascii_lowercase();
        workflows
            .iter()
            .find(|w| {
                w.name.to_ascii_lowercase().contains(&l)
                    || w.entry_operation.to_ascii_lowercase().contains(&l)
            })
            .or_else(|| workflows.first())
    } else {
        workflows.first()
    };

    match target {
        Some(wf) => {
            let id = requested_workflow
                .unwrap_or(&wf.entry_operation)
                .to_ascii_lowercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                .collect::<String>()
                .trim_matches('-')
                .to_string();
            let contract_id = if id.is_empty() {
                format!("{slug}-flow")
            } else {
                id.chars().take(48).collect()
            };
            let services = wf
                .services
                .iter()
                .map(|s| format!("    - \"{s}\""))
                .collect::<Vec<_>>()
                .join("\n");
            let p95_budget = if wf.p95_duration_ms > 0 {
                let scaled = (wf.p95_duration_ms as f64 * 1.5).ceil() as u64;
                scaled.max(50).div_ceil(10) * 10
            } else {
                250
            };
            let op = wf
                .entry_operation
                .split_once(':')
                .map(|(_, o)| o)
                .unwrap_or(&wf.entry_operation);
            format!(
                "schema_version: \"1.0\"\n\
contract:\n\
  id: \"{contract_id}\"\n\
  name: \"Observed contract for {}\"\n\
  version: 1\n\
  description: \"Synthesized draft from {} observed trace(s); calibrated p95×1.5 SLA — review before enforcing.\"\n\
scope:\n\
  services:\n\
{services}\n\
  environments:\n\
    - \"local\"\n\
    - \"testing\"\n\
requirements:\n\
  - id: \"req-baseline-success\"\n\
    actions:\n\
      - operation: \"{op}\"\n\
    expected:\n\
      - \"Completes with status=success\"\n\
      - \"p95 latency remains <= {p95_budget}ms (calibrated from {} observed trace(s), observed p95: {}ms)\"\n\
    prohibited:\n\
      - \"Unredacted secrets, tokens, or credentials emitted in telemetry\"\n\
      - \"Duplicate side effects on retry\"\n\
      - \"N+1 duplicate operation bursts (>= 4x within a single trace)\"\n\
    severity: \"high\"\n\
verification:\n\
  methods:\n\
    - \"api\"\n\
    - \"state_assertion\"\n",
                wf.name, wf.observation_count, wf.observation_count, wf.p95_duration_ms
            )
        }
        None => {
            let wf_id = requested_workflow
                .map(str::to_string)
                .unwrap_or_else(|| format!("{slug}-core-flow"));
            format!(
                "schema_version: \"1.0\"\n\
contract:\n\
  id: \"{wf_id}\"\n\
  name: \"Candidate contract for {wf_id}\"\n\
  version: 1\n\
scope:\n\
  services:\n\
    - \"{slug}\"\n\
  environments:\n\
    - \"local\"\n\
    - \"testing\"\n\
requirements:\n\
  - id: \"req-primary-flow\"\n\
    actions:\n\
      - operation: \"POST /replace-with-endpoint\"\n\
    expected:\n\
      - \"Completes cleanly without unhandled errors\"\n\
    prohibited:\n\
      - \"Unredacted secrets emitted in telemetry or logs\"\n\
    severity: \"high\"\n\
verification:\n\
  methods:\n\
    - \"api\"\n\
    - \"state_assertion\"\n"
            )
        }
    }
}

fn extract_str_vec(arr: &[Value]) -> Vec<String> {
    arr.iter()
        .filter_map(Value::as_str)
        .map(String::from)
        .collect()
}

fn span_has_unredacted_secret(ev: &CanonicalEvent) -> bool {
    for (k, v) in &ev.attributes {
        let Some(s) = v.as_str() else {
            continue;
        };
        if s.starts_with("[REDACTED:") {
            continue;
        }
        let kl = k.to_ascii_lowercase();
        let sl = s.to_ascii_lowercase();
        if (kl.contains("authorization") && !s.is_empty())
            || sl.contains("bearer ")
            || s.contains("-----BEGIN ")
            || s.starts_with("sk-")
            || s.starts_with("sk_live_")
            || s.starts_with("ghp_")
            || s.starts_with("github_pat_")
            || s.starts_with("glpat-")
            || s.starts_with("xoxb-")
            || s.starts_with("AKIA")
            || s.starts_with("AIza")
            || (s.starts_with("eyJ") && s.matches('.').count() == 2)
        {
            return true;
        }
    }
    false
}

/// Parses an explicit latency SLA threshold from contract expectation prose
/// (e.g., `"p95 latency remains <= 500ms"`, `"responds under 250 ms"`, `"within 2s"`).
fn extract_latency_budget_ms(expectation: &str) -> Option<u64> {
    let lower = expectation.to_ascii_lowercase();
    if !(lower.contains("<=") || lower.contains("under ") || lower.contains("within ")) {
        return None;
    }
    let bytes = lower.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            let num: u64 = lower[start..i].parse().ok()?;
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            let tail = &lower[j..];
            if tail.starts_with("ms") && num > 0 {
                return Some(num);
            }
            if let Some(after_s) = tail.strip_prefix('s')
                && (after_s.is_empty() || !after_s.as_bytes()[0].is_ascii_alphabetic())
                && num > 0
            {
                return Some(num.saturating_mul(1000));
            }
        }
        i += 1;
    }
    None
}
