use std::collections::{BTreeMap, BTreeSet};
use verprax_domain::{
    BehaviourFinding, ChangeAssessment, DiscoveredWorkflow, EvidenceClass, RegressionKind,
    VerificationRecord,
};

/// Compares baseline vs candidate discovered workflows and classifies behavioural drift
/// with explicit evidence references and conservative uncertainty handling.
pub fn compare_behaviour(
    baseline: &[DiscoveredWorkflow],
    candidate: &[DiscoveredWorkflow],
) -> Vec<BehaviourFinding> {
    let base_map: BTreeMap<&str, &DiscoveredWorkflow> =
        baseline.iter().map(|w| (w.name.as_str(), w)).collect();
    let cand_map: BTreeMap<&str, &DiscoveredWorkflow> =
        candidate.iter().map(|w| (w.name.as_str(), w)).collect();

    let mut findings = Vec::new();

    for (name, base_wf) in &base_map {
        match cand_map.get(name) {
            None => {
                findings.push(BehaviourFinding {
                    id: format!("diff-missing-{}", findings.len() + 1),
                    classification: RegressionKind::PotentialRegression,
                    summary: format!(
                        "Previously observed workflow '{}' was absent in candidate sample",
                        name
                    ),
                    workflow_name: (*name).to_string(),
                    baseline_value: format!("{} observations", base_wf.observation_count),
                    candidate_value: "0 observations".into(),
                    evidence_trace_ids: base_wf.sample_trace_ids.clone(),
                    confidence_notes:
                        "Could be sampling omission or removed execution path; verify coverage."
                            .into(),
                });
            }
            Some(cand_wf) => {
                if cand_wf.error_rate > base_wf.error_rate + 0.05 {
                    let mut traces = base_wf.sample_trace_ids.clone();
                    traces.extend(cand_wf.sample_trace_ids.clone());
                    findings.push(BehaviourFinding {
                        id: format!("diff-err-{}", findings.len() + 1),
                        classification: RegressionKind::ConfirmedRegression,
                        summary: format!(
                            "Error rate increased from {:.1}% to {:.1}% in '{}'",
                            base_wf.error_rate * 100.0,
                            cand_wf.error_rate * 100.0,
                            name
                        ),
                        workflow_name: (*name).to_string(),
                        baseline_value: format!("{:.1}% error rate", base_wf.error_rate * 100.0),
                        candidate_value: format!("{:.1}% error rate", cand_wf.error_rate * 100.0),
                        evidence_trace_ids: traces.into_iter().take(8).collect(),
                        confidence_notes:
                            "Observed error increase exceeds 5% deterministic threshold.".into(),
                    });
                }

                if cand_wf.steps != base_wf.steps {
                    findings.push(BehaviourFinding {
                        id: format!("diff-seq-{}", findings.len() + 1),
                        classification: RegressionKind::PotentialRegression,
                        summary: format!("Operation sequence altered in '{}'", name),
                        workflow_name: (*name).to_string(),
                        baseline_value: base_wf.steps.join(" -> "),
                        candidate_value: cand_wf.steps.join(" -> "),
                        evidence_trace_ids: cand_wf.sample_trace_ids.clone(),
                        confidence_notes:
                            "Check whether modified step sequence matches an intentional contract change."
                                .into(),
                    });
                }

                if cand_wf.p95_duration_ms > base_wf.p95_duration_ms.saturating_mul(2)
                    && cand_wf.p95_duration_ms > 150
                {
                    findings.push(BehaviourFinding {
                        id: format!("diff-lat-{}", findings.len() + 1),
                        classification: RegressionKind::PotentialRegression,
                        summary: format!(
                            "p95 latency regressed >2x ({}ms -> {}ms) in '{}'",
                            base_wf.p95_duration_ms, cand_wf.p95_duration_ms, name
                        ),
                        workflow_name: (*name).to_string(),
                        baseline_value: format!("{}ms p95", base_wf.p95_duration_ms),
                        candidate_value: format!("{}ms p95", cand_wf.p95_duration_ms),
                        evidence_trace_ids: cand_wf.sample_trace_ids.clone(),
                        confidence_notes:
                            "Latency shifts may reflect environment variance; re-run in isolated sandbox."
                                .into(),
                    });
                }
            }
        }
    }

    findings
}

/// Evaluates changed files against real observed workflows, Reality Contracts, and historical
/// verification failures. Never fabricates confirmed impact when runtime telemetry is absent.
pub fn assess_change_impact(
    change_ref: &str,
    changed_files: &[String],
    workflows: &[DiscoveredWorkflow],
    contracts: &[(String, Vec<String>)], // (contract_key_or_name, mapped_services)
    recent_verifications: &[VerificationRecord],
) -> ChangeAssessment {
    const PATH_STOPWORDS: &[&str] = &[
        "src", "lib", "mod", "index", "main", "test", "tests", "crates", "apps", "pkg", "cmd",
    ];
    let tokens: BTreeSet<String> = changed_files
        .iter()
        .flat_map(|f| {
            f.to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|t| t.len() >= 3 && !PATH_STOPWORDS.contains(t))
                .map(String::from)
                .collect::<Vec<_>>()
        })
        .collect();

    let mut affected_services: BTreeSet<String> = BTreeSet::new();
    let mut affected_workflows: Vec<String> = Vec::new();

    for wf in workflows {
        let matched = wf.services.iter().any(|svc| {
            let s = svc.to_ascii_lowercase();
            tokens.iter().any(|t| s.contains(t) || t.contains(&s))
        }) || wf.steps.iter().any(|step| {
            let st = step.to_ascii_lowercase();
            tokens.iter().any(|t| st.contains(t))
        });

        if matched || tokens.is_empty() {
            affected_workflows.push(wf.name.clone());
            for svc in &wf.services {
                affected_services.insert(svc.clone());
            }
        }
    }

    let related_contracts: Vec<String> = contracts
        .iter()
        .filter(|(name, svcs)| {
            let n = name.to_ascii_lowercase();
            tokens.is_empty()
                || tokens.iter().any(|t| n.contains(t))
                || svcs.iter().any(|s| {
                    let sl = s.to_ascii_lowercase();
                    affected_services.iter().any(|a| a.eq_ignore_ascii_case(s))
                        || tokens.iter().any(|t| sl.contains(t) || t.contains(&sl))
                })
        })
        .map(|(name, _)| name.clone())
        .collect();

    let mut historical_failures: Vec<String> = workflows
        .iter()
        .filter(|w| w.error_rate > 0.0)
        .map(|w| {
            format!(
                "{} ({:.1}% observed error rate)",
                w.name,
                w.error_rate * 100.0
            )
        })
        .collect();

    for ver in recent_verifications.iter().filter(|v| v.status == "failed") {
        let touches_file = ver.affected_files.iter().any(|f| changed_files.contains(f))
            || tokens
                .iter()
                .any(|t| ver.command_or_scenario.to_ascii_lowercase().contains(t));
        if touches_file || tokens.is_empty() {
            historical_failures.push(format!(
                "[{}] {} failed: {}",
                ver.evidence_class.as_str(),
                ver.command_or_scenario,
                ver.summary
            ));
        }
    }

    let mut verification_gaps = Vec::new();
    if workflows.is_empty() {
        verification_gaps.push(
            "No runtime OTLP traces recorded yet; affected workflow mapping is inferred from changed files and contracts only.".into(),
        );
    }
    if recent_verifications.is_empty() {
        verification_gaps.push(
            "No verification runs recorded for this workspace; run native tests and submit results via verprax_record_verification_result.".into(),
        );
    }
    if contracts.is_empty() {
        verification_gaps.push(
            "No Reality Contracts found; critical behavioural invariants are undeclared.".into(),
        );
    }

    let mut suggested_scenarios: Vec<String> = affected_workflows
        .iter()
        .map(|wf| format!("Verify baseline, error-handling, and idempotency paths for {wf}"))
        .collect();
    if suggested_scenarios.is_empty() && !changed_files.is_empty() {
        suggested_scenarios.push(format!(
            "Run targeted unit & integration tests covering modified files ({})",
            changed_files
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }

    let evidence_class = if !affected_workflows.is_empty() {
        EvidenceClass::RuntimeObserved
    } else if !related_contracts.is_empty() {
        EvidenceClass::Declared
    } else {
        EvidenceClass::Inferred
    };

    ChangeAssessment {
        change_ref: change_ref.to_string(),
        changed_files: changed_files.to_vec(),
        affected_services: affected_services.into_iter().collect(),
        affected_workflows,
        related_contracts,
        historical_failures,
        suggested_scenarios,
        verification_gaps,
        unverified_assumptions: vec![
            "Uninstrumented background jobs, cron tasks, or external webhooks may not appear in local traces.".into(),
            "Schema or storage changes require isolated test database verification before deployment.".into(),
        ],
        evidence_class,
        disclaimer: "Impact reflects actual persisted workflows, contracts, changed files, and historical failures; missing runtime telemetry is explicitly flagged.".into(),
    }
}
