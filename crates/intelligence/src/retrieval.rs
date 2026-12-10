use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use verprax_domain::{
    BehaviourMemoryEntry, CanonicalEvent, DiscoveredWorkflow, EvidenceClass, VerificationRecord,
};

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RankedIntelligenceItem {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub summary: String,
    pub score: usize,
    pub evidence_class: EvidenceClass,
    pub evidence_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct PreparedScenarioExecution {
    pub status: String,
    pub scenario_id: String,
    pub title: String,
    pub target_environment: String,
    pub safety_classification: String,
    pub execution_mode: String,
    pub preconditions: Vec<String>,
    pub steps: Vec<String>,
    pub expected_outcomes: Vec<String>,
    pub prohibited_side_effects: Vec<String>,
    pub harness_instructions: String,
}

/// Real token-relevance retrieval across workflows, behaviour memory, contracts, failures, and workspace files.
/// Strictly honors `limit` and never fabricates matches.
#[allow(clippy::too_many_arguments)]
pub fn query_project_intelligence(
    query: Option<&str>,
    limit: usize,
    workflows: &[DiscoveredWorkflow],
    memory: &[BehaviourMemoryEntry],
    contracts: &[(String, String, bool, bool)], // (key, name, schema_valid, runtime_verified)
    verifications: &[VerificationRecord],
    matching_files: &[String],
) -> Vec<RankedIntelligenceItem> {
    let max_items = limit.clamp(1, 50);
    let tokens: Vec<String> = query
        .unwrap_or("")
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .filter(|t| t.len() >= 2)
        .map(String::from)
        .collect();

    let score_text = |text: &str| -> usize {
        if tokens.is_empty() {
            return 1;
        }
        let lower = text.to_ascii_lowercase();
        tokens.iter().filter(|t| lower.contains(t.as_str())).count()
    };

    let mut ranked: Vec<RankedIntelligenceItem> = Vec::new();

    for wf in workflows {
        let haystack = format!("{} {} {}", wf.name, wf.services.join(" "), wf.steps.join(" "));
        let score = score_text(&haystack);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: "workflow".into(),
                id: wf.id.to_string(),
                title: wf.name.clone(),
                summary: format!(
                    "{} observations, {:.1}% error rate, p95 {}ms, steps: {}",
                    wf.observation_count,
                    wf.error_rate * 100.0,
                    wf.p95_duration_ms,
                    wf.steps.join(" -> ")
                ),
                score: score + 3,
                evidence_class: wf.evidence_class,
                evidence_refs: wf.sample_trace_ids.clone(),
            });
        }
    }

    for mem in memory {
        let haystack = format!("{} {} {}", mem.kind, mem.title, mem.summary);
        let score = score_text(&haystack);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: format!("memory:{}", mem.kind),
                id: mem.id.clone(),
                title: mem.title.clone(),
                summary: mem.summary.clone(),
                score: score + if mem.stale { 0 } else { 2 },
                evidence_class: mem.evidence_class,
                evidence_refs: mem.evidence_refs.clone(),
            });
        }
    }

    for (key, name, schema_valid, runtime_verified) in contracts {
        let haystack = format!("{key} {name}");
        let score = score_text(&haystack);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: "reality_contract".into(),
                id: key.clone(),
                title: name.clone(),
                summary: format!(
                    "schema_valid={schema_valid}, runtime_verified={runtime_verified}"
                ),
                score: score + 2,
                evidence_class: if *runtime_verified {
                    EvidenceClass::RuntimeObserved
                } else {
                    EvidenceClass::Declared
                },
                evidence_refs: vec![key.clone()],
            });
        }
    }

    for ver in verifications {
        let haystack = format!(
            "{} {} {} {}",
            ver.command_or_scenario,
            ver.status,
            ver.summary,
            ver.affected_files.join(" ")
        );
        let score = score_text(&haystack);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: "verification_result".into(),
                id: ver.id.clone(),
                title: format!("{} ({})", ver.command_or_scenario, ver.status),
                summary: ver.summary.clone(),
                score: score + if ver.status == "failed" { 3 } else { 1 },
                evidence_class: ver.evidence_class,
                evidence_refs: if ver.artifact_refs.is_empty() {
                    vec![ver.id.clone()]
                } else {
                    ver.artifact_refs.clone()
                },
            });
        }
    }

    for file in matching_files {
        let score = score_text(file);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: "workspace_file".into(),
                id: file.clone(),
                title: file.clone(),
                summary: "Non-secret repository file matching query".into(),
                score,
                evidence_class: EvidenceClass::Inferred,
                evidence_refs: vec![file.clone()],
            });
        }
    }

    ranked.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.title.cmp(&b.title)));
    ranked.truncate(max_items);
    ranked
}

/// Prepares a structured scenario for native AI harness execution WITHOUT executing it
/// and WITHOUT trusting an AI-supplied `approved` boolean as human authorization.
#[allow(clippy::too_many_arguments)]
pub fn prepare_scenario_for_harness(
    scenario_id: &str,
    title: &str,
    target_environment: &str,
    risk_level: &str,
    steps: &[String],
    assertions: &[String],
    prohibited: &[String],
    recommended_test_commands: &[String],
) -> PreparedScenarioExecution {
    let env_lower = target_environment.trim().to_ascii_lowercase();
    if env_lower == "production" || env_lower == "prod" {
        return PreparedScenarioExecution {
            status: "blocked_production_readonly".into(),
            scenario_id: scenario_id.to_string(),
            title: title.to_string(),
            target_environment: target_environment.to_string(),
            safety_classification: "production_blocked".into(),
            execution_mode: "blocked".into(),
            preconditions: vec!["Re-target an isolated local, test, or staging sandbox environment.".into()],
            steps: vec![],
            expected_outcomes: vec![],
            prohibited_side_effects: vec![
                "Active scenario execution against production environments is unconditionally blocked by default.".into(),
            ],
            harness_instructions: "Do not execute against production. Re-target a local or test environment and obtain explicit human/host approval.".into(),
        };
    }

    let cmd_hint = if recommended_test_commands.is_empty() {
        "Run the relevant test command via your native harness terminal tool.".to_string()
    } else {
        format!(
            "Execute via your native harness tools (e.g., `{}`), verify assertions, then submit real exit code and redacted output to `verprax_record_verification_result`.",
            recommended_test_commands.join("` or `")
        )
    };

    PreparedScenarioExecution {
        status: "prepared_for_harness_execution".into(),
        scenario_id: scenario_id.to_string(),
        title: title.to_string(),
        target_environment: target_environment.to_string(),
        safety_classification: format!("non_production_{risk_level}_risk"),
        execution_mode: "native_harness_with_host_approval".into(),
        preconditions: vec![
            format!("Verify target environment '{target_environment}' is non-production and isolated."),
            "Obtain explicit host/user permission before executing mutating or network commands.".into(),
        ],
        steps: steps.to_vec(),
        expected_outcomes: assertions.to_vec(),
        prohibited_side_effects: prohibited.to_vec(),
        harness_instructions: cmd_hint,
    }
}

/// Correlates runtime error spans and failed verifications matching a bug query.
pub fn correlate_failure_evidence<'a>(
    query: &str,
    events: &'a [CanonicalEvent],
    verifications: &'a [VerificationRecord],
) -> (Vec<&'a CanonicalEvent>, Vec<&'a VerificationRecord>) {
    let needle = query.trim().to_ascii_lowercase();
    let error_events: Vec<&CanonicalEvent> = events
        .iter()
        .filter(|e| e.status != verprax_domain::EventStatus::Success)
        .filter(|e| {
            needle.is_empty()
                || e.service_name.to_ascii_lowercase().contains(&needle)
                || e.operation_name.to_ascii_lowercase().contains(&needle)
                || e.trace_id.to_ascii_lowercase().contains(&needle)
        })
        .take(15)
        .collect();

    let failed_verifications: Vec<&VerificationRecord> = verifications
        .iter()
        .filter(|v| v.status == "failed")
        .filter(|v| {
            needle.is_empty()
                || v.command_or_scenario.to_ascii_lowercase().contains(&needle)
                || v.summary.to_ascii_lowercase().contains(&needle)
                || v.redacted_output.to_ascii_lowercase().contains(&needle)
        })
        .take(10)
        .collect();

    (error_events, failed_verifications)
}
