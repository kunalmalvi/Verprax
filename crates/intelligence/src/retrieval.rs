use std::collections::BTreeMap;
use verprax_core::json::Value;
use verprax_core::vjson;
use verprax_domain::{
    BehaviourMemoryEntry, CanonicalEvent, DiscoveredWorkflow, EnvironmentKind, EventStatus,
    EvidenceClass, VerificationRecord,
};

const QUERY_STOP_WORDS: &[&str] = &[
    "the", "and", "for", "with", "why", "how", "what", "when", "where", "this", "that", "from",
    "into", "have", "does", "not", "are", "was", "were", "bug", "issue", "fix", "error", "fail",
    "failed", "failing", "check", "test", "code", "file", "function",
];

#[derive(Debug, Clone)]
pub struct RankedIntelligenceItem {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub summary: String,
    pub score: f64,
    pub evidence_class: EvidenceClass,
    pub evidence_refs: Vec<String>,
}

impl RankedIntelligenceItem {
    pub fn to_json(&self) -> Value {
        vjson!({
            "kind": (&self.kind),
            "id": (&self.id),
            "title": (&self.title),
            "summary": (&self.summary),
            "score": ((self.score * 100.0).round() / 100.0),
            "evidence_class": (self.evidence_class.as_str()),
            "evidence_refs": (self.evidence_refs.clone())
        })
    }
}

#[derive(Debug, Clone)]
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

impl PreparedScenarioExecution {
    pub fn to_json(&self) -> Value {
        vjson!({
            "status": (&self.status),
            "scenario_id": (&self.scenario_id),
            "title": (&self.title),
            "target_environment": (&self.target_environment),
            "safety_classification": (&self.safety_classification),
            "execution_mode": (&self.execution_mode),
            "preconditions": (self.preconditions.clone()),
            "steps": (self.steps.clone()),
            "expected_outcomes": (self.expected_outcomes.clone()),
            "prohibited_side_effects": (self.prohibited_side_effects.clone()),
            "harness_instructions": (&self.harness_instructions)
        })
    }
}

#[derive(Debug, Clone)]
pub struct ChangeRiskAssessment {
    pub risk_level: String,
    pub risk_score: u32,
    pub risk_factors: Vec<String>,
    pub blast_radius_files: Vec<String>,
}

impl ChangeRiskAssessment {
    pub fn to_json(&self) -> Value {
        vjson!({
            "risk_level": (&self.risk_level),
            "risk_score": (self.risk_score),
            "risk_factors": (self.risk_factors.clone()),
            "blast_radius_files": (self.blast_radius_files.clone())
        })
    }
}

#[derive(Debug, Clone)]
pub struct RootCauseHypothesis {
    pub candidate_file: String,
    pub confidence: String,
    pub score: f64,
    pub evidence_class: EvidenceClass,
    pub reasons: Vec<String>,
    pub line_hints: Vec<usize>,
}

impl RootCauseHypothesis {
    pub fn to_json(&self) -> Value {
        vjson!({
            "candidate_file": (&self.candidate_file),
            "confidence": (&self.confidence),
            "score": ((self.score * 100.0).round() / 100.0),
            "evidence_class": (self.evidence_class.as_str()),
            "reasons": (self.reasons.clone()),
            "line_hints": (self.line_hints.clone())
        })
    }
}

/// Splits natural-language queries and camelCase/snake_case identifiers into stemmed search tokens.
pub fn tokenize_query(query: Option<&str>) -> Vec<String> {
    let raw = query.unwrap_or("");
    let mut expanded = String::with_capacity(raw.len() + 16);
    let chars: Vec<char> = raw.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_uppercase()
            && idx > 0
            && (chars[idx - 1].is_ascii_lowercase() || chars[idx - 1].is_ascii_digit())
        {
            expanded.push(' ');
        }
        expanded.push(ch.to_ascii_lowercase());
    }
    let mut tokens: Vec<String> = expanded
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() >= 2 && !QUERY_STOP_WORDS.contains(t))
        .map(light_stem)
        .collect();
    tokens.sort();
    tokens.dedup();
    tokens
}

fn light_stem(word: &str) -> String {
    let w = word.to_ascii_lowercase();
    if w.len() <= 4 {
        return w;
    }
    if let Some(stem) = w.strip_suffix("ies")
        && stem.len() >= 2
    {
        return format!("{stem}y");
    }
    if let Some(stem) = w.strip_suffix("ing")
        && stem.len() >= 4
    {
        return stem.to_string();
    }
    if let Some(stem) = w.strip_suffix("ed")
        && stem.len() >= 4
    {
        return stem.to_string();
    }
    if let Some(stem) = w.strip_suffix('s')
        && !w.ends_with("ss")
        && stem.len() >= 3
    {
        return stem.to_string();
    }
    w
}

/// Real BM25-ranked intelligence retrieval across workflows, behaviour memory, Reality Contracts,
/// verification runs, and non-secret workspace files. Strictly enforces `limit`.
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

    // Collect candidate corpus for genuine IDF weighting.
    struct Candidate {
        kind: String,
        id: String,
        title: String,
        summary: String,
        haystack: String,
        boost: f64,
        evidence_class: EvidenceClass,
        evidence_refs: Vec<String>,
    }

    let mut corpus: Vec<Candidate> = Vec::new();
    for wf in workflows {
        let hay = format!(
            "{} {} {}",
            wf.name,
            wf.services.join(" "),
            wf.steps.join(" ")
        );
        corpus.push(Candidate {
            kind: "workflow".into(),
            id: wf.id.clone(),
            title: wf.name.clone(),
            summary: format!(
                "{} traces, {:.1}% error rate, p50 {}ms / p95 {}ms / p99 {}ms, steps: {}",
                wf.observation_count,
                wf.error_rate * 100.0,
                wf.p50_duration_ms,
                wf.p95_duration_ms,
                wf.p99_duration_ms,
                wf.steps.join(" -> ")
            ),
            haystack: hay,
            boost: if wf.error_count > 0 { 1.4 } else { 1.2 },
            evidence_class: wf.evidence_class,
            evidence_refs: wf.sample_trace_ids.clone(),
        });
    }
    for mem in memory {
        corpus.push(Candidate {
            kind: format!("memory:{}", mem.kind),
            id: mem.id.clone(),
            title: mem.title.clone(),
            summary: mem.summary.clone(),
            haystack: format!("{} {} {}", mem.kind, mem.title, mem.summary),
            boost: if mem.stale { 0.7 } else { 1.25 },
            evidence_class: mem.evidence_class,
            evidence_refs: mem.evidence_refs.clone(),
        });
    }
    for (key, name, schema_valid, runtime_verified) in contracts {
        corpus.push(Candidate {
            kind: "reality_contract".into(),
            id: key.clone(),
            title: name.clone(),
            summary: format!("schema_valid={schema_valid}, runtime_verified={runtime_verified}"),
            haystack: format!("{key} {name}"),
            boost: 1.15,
            evidence_class: if *runtime_verified {
                EvidenceClass::RuntimeObserved
            } else {
                EvidenceClass::Declared
            },
            evidence_refs: vec![key.clone()],
        });
    }
    for ver in verifications {
        corpus.push(Candidate {
            kind: "verification_result".into(),
            id: ver.id.clone(),
            title: format!("{} ({})", ver.command_or_scenario, ver.status),
            summary: ver.summary.clone(),
            haystack: format!(
                "{} {} {} {} {}",
                ver.command_or_scenario,
                ver.status,
                ver.summary,
                ver.affected_files.join(" "),
                ver.failing_test_names.join(" ")
            ),
            boost: if ver.status == "failed" { 1.35 } else { 1.0 },
            evidence_class: ver.evidence_class,
            evidence_refs: if ver.artifact_refs.is_empty() {
                vec![ver.id.clone()]
            } else {
                ver.artifact_refs.clone()
            },
        });
    }
    for file in matching_files {
        corpus.push(Candidate {
            kind: "workspace_file".into(),
            id: file.clone(),
            title: file.clone(),
            summary: "Non-secret repository file matching query".into(),
            haystack: file.clone(),
            boost: 0.85,
            evidence_class: EvidenceClass::Inferred,
            evidence_refs: vec![file.clone()],
        });
    }

    if corpus.is_empty() {
        return Vec::new();
    }

    if tokens.is_empty() {
        let mut out: Vec<RankedIntelligenceItem> = corpus
            .into_iter()
            .map(|c| RankedIntelligenceItem {
                kind: c.kind,
                id: c.id,
                title: c.title,
                summary: c.summary,
                score: c.boost,
                evidence_class: c.evidence_class,
                evidence_refs: c.evidence_refs,
            })
            .collect();
        out.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| a.title.cmp(&b.title))
        });
        out.truncate(max_items);
        return out;
    }

    let n = corpus.len() as f64;
    let avg_dl = corpus
        .iter()
        .map(|c| c.haystack.split_whitespace().count().max(1) as f64)
        .sum::<f64>()
        / n;
    let mut df: BTreeMap<&str, usize> = BTreeMap::new();
    for c in &corpus {
        let low = c.haystack.to_ascii_lowercase();
        for t in &tokens {
            if low.contains(t.as_str()) {
                *df.entry(t.as_str()).or_insert(0) += 1;
            }
        }
    }

    let mut ranked = Vec::new();
    for c in corpus {
        let low = c.haystack.to_ascii_lowercase();
        let dl = c.haystack.split_whitespace().count().max(1) as f64;
        let mut score = 0.0f64;
        for t in &tokens {
            let doc_freq = *df.get(t.as_str()).unwrap_or(&0) as f64;
            if doc_freq == 0.0 {
                continue;
            }
            let tf = low.matches(t.as_str()).count() as f64;
            if tf == 0.0 {
                continue;
            }
            let idf = ((n - doc_freq + 0.5) / (doc_freq + 0.5) + 1.0).ln();
            let k1 = 1.5;
            let b = 0.75;
            score += idf * ((tf * (k1 + 1.0)) / (tf + k1 * (1.0 - b + b * dl / avg_dl.max(1.0))));
        }
        if score > 0.0 {
            ranked.push(RankedIntelligenceItem {
                kind: c.kind,
                id: c.id,
                title: c.title,
                summary: c.summary,
                score: score * c.boost,
                evidence_class: c.evidence_class,
                evidence_refs: c.evidence_refs,
            });
        }
    }

    ranked.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.title.cmp(&b.title))
    });
    ranked.truncate(max_items);
    ranked
}

/// Computes an evidence-backed risk score (0..=100) integrating sensitive subsystems,
/// transitive blast radius, git co-change coupling, runtime workflows, historical failures, and contracts.
pub fn compute_change_risk(
    changed_files: &[String],
    blast_radius_files: &[String],
    co_change_count: usize,
    affected_workflows_count: usize,
    historical_failures_count: usize,
    unverified_contracts_count: usize,
) -> ChangeRiskAssessment {
    let mut score: u32 = 0;
    let mut factors: Vec<String> = Vec::new();

    const SENSITIVE: &[&str] = &[
        "auth",
        "security",
        "crypto",
        "token",
        "migration",
        "schema",
        "store",
        "database",
        "db",
        "sql",
        "payment",
        "billing",
        "order",
        "mcp",
        "install",
    ];
    let sensitive_hits: Vec<String> = changed_files
        .iter()
        .filter(|f| {
            let l = f.to_ascii_lowercase();
            SENSITIVE.iter().any(|k| l.contains(k))
        })
        .cloned()
        .collect();
    if !sensitive_hits.is_empty() {
        score += 28;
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
        score += (blast_radius_files.len() as u32 * 5).min(24);
        factors.push(format!(
            "{} downstream file(s) transitively import modified module(s)",
            blast_radius_files.len()
        ));
    }
    if co_change_count > 0 {
        score += (co_change_count as u32 * 4).min(12);
        factors.push(format!(
            "{co_change_count} file(s) show strong historical git co-change coupling"
        ));
    }
    if affected_workflows_count > 0 {
        score += (affected_workflows_count as u32 * 8).min(20);
        factors.push(format!(
            "Impacts {affected_workflows_count} observed runtime workflow(s)"
        ));
    }
    if historical_failures_count > 0 {
        score += 18;
        factors.push(format!(
            "{historical_failures_count} historical failure(s) overlap modified area"
        ));
    }
    if unverified_contracts_count > 0 {
        score += 8;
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

/// Multi-signal root-cause hypothesis ranker combining BM25 source hits, failed verifications,
/// runtime error spans, and active git changes.
pub fn rank_root_cause_hypotheses(
    code_hits: &[(String, usize, f64)],
    failed_verifications: &[&VerificationRecord],
    runtime_errors: &[&CanonicalEvent],
    changed_files: &[String],
) -> Vec<RootCauseHypothesis> {
    let mut map: BTreeMap<String, (f64, Vec<String>, Vec<usize>, EvidenceClass)> = BTreeMap::new();

    for (path, line, score) in code_hits {
        let entry = map
            .entry(path.clone())
            .or_insert_with(|| (0.0, Vec::new(), Vec::new(), EvidenceClass::Inferred));
        entry.0 += *score;
        entry.2.push(*line);
        entry
            .1
            .push(format!("BM25 symbol/source match at line {line}"));
    }

    for ver in failed_verifications {
        for f in &ver.affected_files {
            let entry = map
                .entry(f.clone())
                .or_insert_with(|| (0.0, Vec::new(), Vec::new(), ver.evidence_class));
            entry.0 += 6.0;
            if ver.evidence_class < entry.3 {
                entry.3 = ver.evidence_class;
            }
            entry.1.push(format!(
                "Implicated in failed verification '{}' ({})",
                ver.command_or_scenario,
                ver.evidence_class.as_str()
            ));
        }
    }

    for ev in runtime_errors {
        let svc = ev.service_name.to_ascii_lowercase();
        let norm_svc = svc.replace('-', "_");
        for (path, entry) in map.iter_mut() {
            let pl = path.to_ascii_lowercase();
            if pl.contains(&svc) || pl.contains(&norm_svc) {
                entry.0 += 5.0;
                entry.3 = EvidenceClass::RuntimeObserved;
                let msg = format!(
                    "Service '{}' recorded runtime error on '{}' (trace {})",
                    ev.service_name, ev.normalized_operation, ev.trace_id
                );
                if !entry.1.contains(&msg) {
                    entry.1.push(msg);
                }
            }
        }
    }

    for f in changed_files {
        if let Some(entry) = map.get_mut(f) {
            entry.0 += 4.0;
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
                let confidence = if score >= 12.0 {
                    "high"
                } else if score >= 6.0 {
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
            .total_cmp(&a.score)
            .then_with(|| a.candidate_file.cmp(&b.candidate_file))
    });
    out.truncate(8);
    out
}

/// Prepares structured scenario instructions for native harness execution WITHOUT executing commands
/// and unconditionally blocking production targets.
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
    let env_kind = EnvironmentKind::parse(target_environment);
    if !env_kind.allows_active_execution() {
        return PreparedScenarioExecution {
            status: "blocked_production_readonly".into(),
            scenario_id: scenario_id.to_string(),
            title: title.to_string(),
            target_environment: target_environment.to_string(),
            safety_classification: "production_blocked".into(),
            execution_mode: "blocked".into(),
            preconditions: vec![
                "Re-target an isolated local, test, or staging sandbox environment.".into(),
            ],
            steps: vec![],
            expected_outcomes: vec![],
            prohibited_side_effects: vec![
                "Active scenario execution against production environments is unconditionally blocked by default.".into(),
            ],
            harness_instructions: "Do not execute against production. Re-target a local or test environment and obtain explicit host/user approval.".into(),
        };
    }

    let cmd_hint = if recommended_test_commands.is_empty() {
        "Run the relevant test command via your native harness terminal tool.".to_string()
    } else {
        format!(
            "Execute via your native harness tools (e.g., `{}`), verify assertions, then submit real exit code, summary, and any test artifact (JUnit XML/TAP/JSON) to `verprax_record_verification_result`.",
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
        .filter(|e| e.status != EventStatus::Success)
        .filter_map(|e| {
            let hay = format!(
                "{} {} {} {}",
                e.service_name,
                e.operation_name,
                e.trace_id,
                e.attributes
                    .get("otel.status_description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            )
            .to_ascii_lowercase();
            let s = if tokens.is_empty() {
                1
            } else {
                tokens.iter().filter(|t| hay.contains(t.as_str())).count()
            };
            (s > 0).then_some((s, e))
        })
        .collect();
    scored_events.sort_by_key(|a| std::cmp::Reverse(a.0));
    let error_events = scored_events.into_iter().take(15).map(|(_, e)| e).collect();

    let mut scored_vers: Vec<(usize, &'a VerificationRecord)> = verifications
        .iter()
        .filter(|v| v.status == "failed")
        .filter_map(|v| {
            let hay = format!(
                "{} {} {} {} {}",
                v.command_or_scenario,
                v.summary,
                v.redacted_output,
                v.affected_files.join(" "),
                v.failing_test_names.join(" ")
            )
            .to_ascii_lowercase();
            let s = if tokens.is_empty() {
                1
            } else {
                tokens.iter().filter(|t| hay.contains(t.as_str())).count()
            };
            (s > 0).then_some((s, v))
        })
        .collect();
    scored_vers.sort_by_key(|a| std::cmp::Reverse(a.0));
    let failed_verifications = scored_vers.into_iter().take(10).map(|(_, v)| v).collect();

    (error_events, failed_verifications)
}
