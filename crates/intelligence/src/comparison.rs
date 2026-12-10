use std::collections::{BTreeMap, BTreeSet};
use verprax_domain::{
    BehaviourFinding, ChangeAssessment, DiscoveredWorkflow, RegressionKind,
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
                    summary: format!("Previously observed workflow '{}' was absent in candidate sample", name),
                    workflow_name: (*name).to_string(),
                    baseline_value: format!("{} observations", base_wf.observation_count),
                    candidate_value: "0 observations".into(),
                    evidence_trace_ids: base_wf.sample_trace_ids.clone(),
                    confidence_notes: "Could be sampling omission or removed execution path; verify coverage.".into(),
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
                        confidence_notes: "Observed error increase exceeds 5% deterministic threshold.".into(),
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
                        confidence_notes: "Check whether modified step sequence matches an intentional contract change.".into(),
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
                        confidence_notes: "Latency shifts may reflect environment variance; re-run in isolated sandbox.".into(),
                    });
                }
            }
        }
    }

    findings
}

/// Evaluates a proposed commit, branch, or change description against known workflows and contracts.
pub fn assess_change_impact(
    change_ref: &str,
    changed_services: &[String],
    workflows: &[DiscoveredWorkflow],
    contract_names: &[String],
) -> ChangeAssessment {
    let target_set: BTreeSet<String> = changed_services
        .iter()
        .map(|s| s.to_ascii_lowercase())
        .collect();

    let affected_workflows: Vec<String> = workflows
        .iter()
        .filter(|w| {
            w.services
                .iter()
                .any(|svc| target_set.contains(&svc.to_ascii_lowercase()))
        })
        .map(|w| w.name.clone())
        .collect();

    let historical_failures: Vec<String> = workflows
        .iter()
        .filter(|w| w.error_rate > 0.0)
        .map(|w| format!("{} ({:.1}% historical error rate)", w.name, w.error_rate * 100.0))
        .collect();

    ChangeAssessment {
        change_ref: change_ref.to_string(),
        affected_services: changed_services.to_vec(),
        affected_workflows: affected_workflows.clone(),
        related_contracts: contract_names.to_vec(),
        historical_failures,
        suggested_scenarios: affected_workflows
            .iter()
            .map(|wf| format!("Run baseline + boundary regression suite for {wf}"))
            .collect(),
        unverified_assumptions: vec![
            "Uninstrumented background jobs or external webhooks may not appear in observed traces.".into(),
            "Schema migrations require isolated test database verification before staging rollout.".into(),
        ],
        disclaimer: "Assessment reflects currently observed runtime evidence and registered contracts; it does not guarantee exhaustive coverage of uninstrumented paths.".into(),
    }
}
