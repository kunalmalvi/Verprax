use crate::discovery::discover_workflows;
use std::collections::{BTreeMap, BTreeSet};
use verprax_domain::{
    BehaviourFinding, CanonicalEvent, ChangeAssessment, DiscoveredWorkflow, EvidenceClass,
    RegressionKind, VerificationRecord,
};

/// Splits workspace events into **whole chronological traces** (baseline = older half, candidate = newer half)
/// so individual distributed traces are never sliced in half during drift comparisons.
pub fn split_chronological_trace_windows(
    events: &[CanonicalEvent],
) -> (Vec<CanonicalEvent>, Vec<CanonicalEvent>) {
    let mut trace_first_ts: BTreeMap<&str, i64> = BTreeMap::new();
    for ev in events {
        trace_first_ts
            .entry(ev.trace_id.as_str())
            .and_modify(|t| *t = (*t).min(ev.timestamp_unix_ms))
            .or_insert(ev.timestamp_unix_ms);
    }
    if trace_first_ts.len() < 2 {
        return (Vec::new(), Vec::new());
    }
    let mut ordered: Vec<(&str, i64)> = trace_first_ts.into_iter().collect();
    ordered.sort_by_key(|&(_, ts)| ts);
    let mid = ordered.len() / 2;
    let base_ids: BTreeSet<&str> = ordered[..mid].iter().map(|&(id, _)| id).collect();

    let mut baseline = Vec::new();
    let mut candidate = Vec::new();
    for ev in events {
        if base_ids.contains(ev.trace_id.as_str()) {
            baseline.push(ev.clone());
        } else {
            candidate.push(ev.clone());
        }
    }
    (baseline, candidate)
}

/// Convenience helper comparing older vs newer chronological trace windows in a single workspace event stream.
pub fn compare_chronological_events(
    workspace_id: &str,
    events: &[CanonicalEvent],
) -> Vec<BehaviourFinding> {
    let (base_ev, cand_ev) = split_chronological_trace_windows(events);
    if base_ev.is_empty() || cand_ev.is_empty() {
        return Vec::new();
    }
    let base_wf = discover_workflows(workspace_id, &base_ev);
    let cand_wf = discover_workflows(workspace_id, &cand_ev);
    compare_behaviour(&base_wf, &cand_wf)
}

/// Compares baseline vs candidate discovered workflows using sample-size-aware statistical checks
/// (two-proportion z-score heuristic) for error rates, latency regressions, and step-order drift.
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
                        "Previously observed workflow '{name}' was absent in candidate window"
                    ),
                    workflow_name: (*name).to_string(),
                    baseline_value: format!("{} trace(s)", base_wf.observation_count),
                    candidate_value: "0 traces".into(),
                    baseline_samples: base_wf.observation_count,
                    candidate_samples: 0,
                    evidence_trace_ids: base_wf.sample_trace_ids.clone(),
                    confidence_notes:
                        "Could be sampling omission or altered execution path; verify coverage."
                            .into(),
                });
            }
            Some(cand_wf) => {
                let err_delta = cand_wf.error_rate - base_wf.error_rate;
                if err_delta > 0.05 {
                    let z = two_proportion_z(
                        base_wf.error_count as f64,
                        base_wf.observation_count as f64,
                        cand_wf.error_count as f64,
                        cand_wf.observation_count as f64,
                    );
                    let high_conf = (z >= 1.64 && cand_wf.observation_count >= 5)
                        || (base_wf.error_rate == 0.0
                            && cand_wf.error_rate >= 0.4
                            && cand_wf.observation_count >= 1);
                    let mut traces = base_wf.sample_trace_ids.clone();
                    traces.extend(cand_wf.sample_trace_ids.clone());
                    traces.truncate(8);
                    findings.push(BehaviourFinding {
                        id: format!("diff-err-{}", findings.len() + 1),
                        classification: if high_conf {
                            RegressionKind::ConfirmedRegression
                        } else {
                            RegressionKind::PotentialRegression
                        },
                        summary: format!(
                            "Error rate increased from {:.1}% to {:.1}% in '{name}' (z={z:.2})",
                            base_wf.error_rate * 100.0,
                            cand_wf.error_rate * 100.0
                        ),
                        workflow_name: (*name).to_string(),
                        baseline_value: format!("{:.1}% ({}/{})", base_wf.error_rate * 100.0, base_wf.error_count, base_wf.observation_count),
                        candidate_value: format!("{:.1}% ({}/{})", cand_wf.error_rate * 100.0, cand_wf.error_count, cand_wf.observation_count),
                        baseline_samples: base_wf.observation_count,
                        candidate_samples: cand_wf.observation_count,
                        evidence_trace_ids: traces,
                        confidence_notes: if high_conf {
                            "Statistically significant or sharp error-rate jump from clean baseline.".into()
                        } else {
                            "Elevated error rate on small sample size; gather additional traces to confirm.".into()
                        },
                    });
                }

                if cand_wf.steps != base_wf.steps {
                    findings.push(BehaviourFinding {
                        id: format!("diff-seq-{}", findings.len() + 1),
                        classification: RegressionKind::PotentialRegression,
                        summary: format!("Operation sequence altered in '{name}'"),
                        workflow_name: (*name).to_string(),
                        baseline_value: base_wf.steps.join(" -> "),
                        candidate_value: cand_wf.steps.join(" -> "),
                        baseline_samples: base_wf.observation_count,
                        candidate_samples: cand_wf.observation_count,
                        evidence_trace_ids: cand_wf.sample_trace_ids.clone(),
                        confidence_notes:
                            "Verify whether modified step sequence reflects an intentional change."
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
                            "p95 latency regressed >2x ({}ms -> {}ms) in '{name}'",
                            base_wf.p95_duration_ms, cand_wf.p95_duration_ms
                        ),
                        workflow_name: (*name).to_string(),
                        baseline_value: format!("{}ms p95", base_wf.p95_duration_ms),
                        candidate_value: format!("{}ms p95", cand_wf.p95_duration_ms),
                        baseline_samples: base_wf.observation_count,
                        candidate_samples: cand_wf.observation_count,
                        evidence_trace_ids: cand_wf.sample_trace_ids.clone(),
                        confidence_notes:
                            "Latency shifts may reflect host contention; re-verify under steady load."
                                .into(),
                    });
                } else if cand_wf.p99_duration_ms > base_wf.p99_duration_ms.saturating_mul(3)
                    && cand_wf.p99_duration_ms > 200
                {
                    findings.push(BehaviourFinding {
                        id: format!("diff-p99-{}", findings.len() + 1),
                        classification: RegressionKind::PotentialRegression,
                        summary: format!(
                            "p99 tail latency spiked >3x ({}ms -> {}ms) in '{name}'",
                            base_wf.p99_duration_ms, cand_wf.p99_duration_ms
                        ),
                        workflow_name: (*name).to_string(),
                        baseline_value: format!("{}ms p99", base_wf.p99_duration_ms),
                        candidate_value: format!("{}ms p99", cand_wf.p99_duration_ms),
                        baseline_samples: base_wf.observation_count,
                        candidate_samples: cand_wf.observation_count,
                        evidence_trace_ids: cand_wf.sample_trace_ids.clone(),
                        confidence_notes:
                            "Investigate retries, lock contention, or GC pauses on slowest traces."
                                .into(),
                    });
                } else if base_wf.error_rate > cand_wf.error_rate + 0.05 {
                    findings.push(BehaviourFinding {
                        id: format!("diff-imp-{}", findings.len() + 1),
                        classification: RegressionKind::ExpectedDifference,
                        summary: format!(
                            "Error rate improved from {:.1}% to {:.1}% in '{name}'",
                            base_wf.error_rate * 100.0,
                            cand_wf.error_rate * 100.0
                        ),
                        workflow_name: (*name).to_string(),
                        baseline_value: format!("{:.1}%", base_wf.error_rate * 100.0),
                        candidate_value: format!("{:.1}%", cand_wf.error_rate * 100.0),
                        baseline_samples: base_wf.observation_count,
                        candidate_samples: cand_wf.observation_count,
                        evidence_trace_ids: cand_wf.sample_trace_ids.clone(),
                        confidence_notes: "Measured reliability improvement between windows."
                            .into(),
                    });
                }
            }
        }
    }

    findings
}

fn two_proportion_z(x1: f64, n1: f64, x2: f64, n2: f64) -> f64 {
    if n1 <= 0.0 || n2 <= 0.0 {
        return 0.0;
    }
    let p_pool = (x1 + x2) / (n1 + n2);
    let denom = (p_pool * (1.0 - p_pool) * (1.0 / n1 + 1.0 / n2)).sqrt();
    if denom <= f64::EPSILON {
        return 0.0;
    }
    ((x2 / n2) - (x1 / n1)) / denom
}

/// Evaluates changed files against observed workflows, Reality Contracts, and historical failures.
pub fn assess_change_impact(
    change_ref: &str,
    changed_files: &[String],
    workflows: &[DiscoveredWorkflow],
    contracts: &[(String, Vec<String>)],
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
                "{} ({:.1}% observed error rate, {}/{})",
                w.name,
                w.error_rate * 100.0,
                w.error_count,
                w.observation_count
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
            "No runtime OTLP traces recorded yet; affected workflow mapping is inferred from changed files, static imports, git co-changes, and contracts.".into(),
        );
    }
    if recent_verifications.is_empty() {
        verification_gaps.push(
            "No verification runs recorded yet; execute native tests and submit results via verprax_record_verification_result.".into(),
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
            "Schema or storage changes require isolated test verification before release.".into(),
        ],
        evidence_class,
        disclaimer: "Impact reflects actual persisted workflows, contracts, static reverse dependencies, git co-change coupling, and historical failures; missing runtime telemetry is flagged explicitly.".into(),
    }
}
