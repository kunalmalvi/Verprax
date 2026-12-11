use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use verprax_domain::{
    BehaviourMemoryEntry, CanonicalEvent, DiscoveredWorkflow, EvidenceClass, VerificationRecord,
};

const QUERY_STOP_WORDS: &[&str] = &[
    "the", "and", "for", "with", "why", "how", "what", "when", "where", "this", "that", "from",
    "into", "have", "does", "not", "are", "was", "were", "bug", "issue", "fix", "error", "fail",
    "failed", "failing", "check", "test", "code", "file",
];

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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ChangeRiskAssessment {
    pub risk_level: String,
    pub risk_score: u32,
    pub risk_factors: Vec<String>,
    pub blast_radius_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RootCauseHypothesis {
    pub candidate_file: String,
    pub confidence: String,
    pub score: usize,
    pub evidence_class: EvidenceClass,
    pub reasons: Vec<String>,
    pub line_hints: Vec<usize>,
}

/// Splits natural-language queries and camelCase/snake_case identifiers into clean search tokens.
pub fn tokenize_query(query: Option<&str>) -> Vec<String> {
    let raw = query.unwrap_or("");
    let mut expanded = String::with_capacity(raw.len() + 16);
    let chars: Vec<char> = raw.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_uppercase() && idx > 0 && chars[idx - 1].is_ascii_lowercase() {
            expanded.push(' ');
        }
        expanded.push(ch.to_ascii_lowercase());
    }
    let mut tokens: Vec<String> = expanded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 2 && !QUERY_STOP_WORDS.contains(t))
        .map(String::from)
        .collect();
    tokens.sort();
    tokens.dedup();
    tokens
}

fn score_tokens(tokens: &[String], text: &str) -> usize {
    if tokens.is_empty() {
        return 1;
    }
    let lower = text.to_ascii_lowercase();
    tokens.iter().filter(|t| lower.contains(t.as_str())).count()
}

/// Real token-relevance retrieval across workflows, behaviour memory, contracts, failures, and workspace files.
/// Strictly honors `limit` and never fabricates matches.
#[allow(clippy::too_many_arguments)]
pub fn query_project_intelligence(
    query: Option<&str>,
    limit: usize,
    workflows: &[DiscoveredWorkflow],
    memory: &[BehaviourMemoryEntry],
    contracts: &[(String, String, bool, bool)],
    verifications: &[VerificationRecord],
    matching_files: &[String],
) -> Vec<RankedIntelligenceItem> {
    let max_items = limit.clamp(1, 50);
    let tokens = tokenize_query(query);
    let mut ranked: Vec<RankedIntelligenceItem> = Vec::new();

    for wf in workflows {
        let haystack = format!(
            "{} {} {}",
            wf.name,
            wf.services.join(" "),
            wf.steps.join(" ")
        );
        let score = score_tokens(&tokens, &haystack);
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
                score: score * 2 + 3,
                evidence_class: wf.evidence_class,
                evidence_refs: wf.sample_trace_ids.clone(),
            });
        }
    }

    for mem in memory {
        let haystack = format!("{} {} {}", mem.kind, mem.title, mem.summary);
        let score = score_tokens(&tokens, &haystack);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: format!("memory:{}", mem.kind),
                id: mem.id.clone(),
                title: mem.title.clone(),
                summary: mem.summary.clone(),
                score: score * 2 + if mem.stale { 0 } else { 2 },
                evidence_class: mem.evidence_class,
                evidence_refs: mem.evidence_refs.clone(),
            });
        }
    }

    for (key, name, schema_valid, runtime_verified) in contracts {
        let haystack = format!("{key} {name}");
        let score = score_tokens(&tokens, &haystack);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: "reality_contract".into(),
                id: key.clone(),
                title: name.clone(),
                summary: format!(
                    "schema_valid={schema_valid}, runtime_verified={runtime_verified}"
                ),
                score: score * 2 + 2,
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
        let score = score_tokens(&tokens, &haystack);
        if score > 0 {
            ranked.push(RankedIntelligenceItem {
                kind: "verification_result".into(),
                id: ver.id.clone(),
                title: format!("{} ({})", ver.command_or_scenario, ver.status),
                summary: ver.summary.clone(),
                score: score * 2 + if ver.status == "failed" { 3 } else { 1 },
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
        let score = score_tokens(&tokens, file);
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

/// Computes an evidence-backed risk classification for active or proposed code changes.
pub fn compute_change_risk(
    changed_files: &[String],
    blast_radius_files: &[String],
    affected_workflows_count: usize,
    historical_failures_count: usize,
    unverified_contracts_count: usize,
) -> ChangeRiskAssessment {
    let mut score: u32 = 0;
    let mut factors: Vec<String> = Vec::new();

    let high_risk_keywords = [
        "auth",
        "security",
        "crypto",
        "token",
        "migration",
        "schema",
        "database",
        "db",
        "sql",
        "payment",
        "billing",
        "order",
        "executor",
        "mcp",
    ];
    let sensitive_hits: Vec<String> = changed_files
        .iter()
        .filter(|f| {
            let l = f.to_ascii_lowercase();
            high_risk_keywords.iter().any(|k| l.contains(k))
        })
        .cloned()
        .collect();
    if !sensitive_hits.is_empty() {
        score += 30;
        factors.push(format!(
            "Touches sensitive subsystem files ({})",
            sensitive_hits
                .iter()
                .take(4)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    if !blast_radius_files.is_empty() {
        score += (blast_radius_files.len() as u32 * 5).min(25);
        factors.push(format!(
            "{} downstream file(s) statically import modified module(s)",
            blast_radius_files.len()
        ));
    }
    if affected_workflows_count > 0 {
        score += (affected_workflows_count as u32 * 8).min(20);
        factors.push(format!(
            "Impacts {affected_workflows_count} observed runtime workflow(s)"
        ));
    }
    if historical_failures_count > 0 {
        score += 20;
        factors.push(format!(
            "{historical_failures_count} historical failure pattern(s) overlap modified area"
        ));
    }
    if unverified_contracts_count > 0 {
        score += 10;
        factors.push(format!(
            "{unverified_contracts_count} Reality Contract(s) remain unverified against runtime"
        ));
    }

    let risk_level = match score {
        0..=19 => "low",
        20..=44 => "medium",
        45..=69 => "high",
        _ => "critical",
    };

    ChangeRiskAssessment {
        risk_level: risk_level.into(),
        risk_score: score.min(100),
        risk_factors: factors,
        blast_radius_files: blast_radius_files.to_vec(),
    }
}

/// Ranks candidate root-cause files by combining content hits, failed verification files,
/// active git changes, and runtime error correlations.
pub fn rank_root_cause_hypotheses(
    code_hits: &[(String, usize, usize)], // (path, line, score)
    failed_verifications: &[&VerificationRecord],
    changed_files: &[String],
) -> Vec<RootCauseHypothesis> {
    let mut map: BTreeMap<String, (usize, Vec<String>, Vec<usize>, EvidenceClass)> =
        BTreeMap::new();

    for (path, line, score) in code_hits {
        let entry = map
            .entry(path.clone())
            .or_insert_with(|| (0, Vec::new(), Vec::new(), EvidenceClass::Inferred));
        entry.0 += *score;
        entry.2.push(*line);
        entry.1.push(format!("Source/symbol match at line {line}"));
    }

    for ver in failed_verifications {
        for f in &ver.affected_files {
            let entry = map
                .entry(f.clone())
                .or_insert_with(|| (0, Vec::new(), Vec::new(), ver.evidence_class));
            entry.0 += 6;
            entry.3 = ver.evidence_class;
            entry.1.push(format!(
                "Implicated in failed verification '{}' ({})",
                ver.command_or_scenario,
                ver.evidence_class.as_str()
            ));
        }
    }

    for f in changed_files {
        if let Some(entry) = map.get_mut(f) {
            entry.0 += 4;
            entry
                .1
                .push("Recently modified in active git working tree".into());
        }
    }

    let mut out: Vec<RootCauseHypothesis> = map
        .into_iter()
        .map(
            |(candidate_file, (score, reasons, mut line_hints, evidence_class))| {
                line_hints.sort_unstable();
                line_hints.dedup();
                let confidence = if score >= 12 {
                    "high"
                } else if score >= 6 {
                    "medium"
                } else {
                    "low"
                };
                RootCauseHypothesis {
                    candidate_file,
                    confidence: confidence.into(),
                    score,
                    evidence_class,
                    reasons,
                    line_hints,
                }
            },
        )
        .collect();
    out.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| a.candidate_file.cmp(&b.candidate_file))
    });
    out.truncate(8);
    out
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
    if env_lower == "production" || env_lower == "prod" || env_lower.contains("prod") {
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
            format!(
                "Verify target environment '{target_environment}' is non-production and isolated."
            ),
            "Obtain explicit host/user permission before executing mutating or network commands."
                .into(),
        ],
        steps: steps.to_vec(),
        expected_outcomes: assertions.to_vec(),
        prohibited_side_effects: prohibited.to_vec(),
        harness_instructions: cmd_hint,
    }
}

/// Correlates runtime error spans and failed verifications matching multi-token bug queries.
pub fn correlate_failure_evidence<'a>(
    query: &str,
    events: &'a [CanonicalEvent],
    verifications: &'a [VerificationRecord],
) -> (Vec<&'a CanonicalEvent>, Vec<&'a VerificationRecord>) {
    let tokens = tokenize_query(Some(query));
    let mut scored_events: Vec<(usize, &'a CanonicalEvent)> = events
        .iter()
        .filter(|e| e.status != verprax_domain::EventStatus::Success)
        .filter_map(|e| {
            let hay = format!("{} {} {}", e.service_name, e.operation_name, e.trace_id);
            let s = score_tokens(&tokens, &hay);
            if s > 0 { Some((s, e)) } else { None }
        })
        .collect();
    scored_events.sort_by_key(|a| std::cmp::Reverse(a.0));
    let error_events = scored_events.into_iter().take(15).map(|(_, e)| e).collect();

    let mut scored_vers: Vec<(usize, &'a VerificationRecord)> = verifications
        .iter()
        .filter(|v| v.status == "failed")
        .filter_map(|v| {
            let hay = format!(
                "{} {} {} {}",
                v.command_or_scenario,
                v.summary,
                v.redacted_output,
                v.affected_files.join(" ")
            );
            let s = score_tokens(&tokens, &hay);
            if s > 0 { Some((s, v)) } else { None }
        })
        .collect();
    scored_vers.sort_by_key(|a| std::cmp::Reverse(a.0));
    let failed_verifications = scored_vers.into_iter().take(10).map(|(_, v)| v).collect();

    (error_events, failed_verifications)
}
