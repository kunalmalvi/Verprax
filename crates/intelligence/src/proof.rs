use crate::discovery::RuntimeAnomaly;
use std::collections::{BTreeMap, BTreeSet};
use verprax_core::crypto::sha256_hex;
use verprax_core::json::Value;
use verprax_core::vjson;
use verprax_domain::{
    CanonicalEvent, EventStatus, EvidenceClass, StoredContract, VerificationRecord,
};

/// Canonicalized failure cluster aggregating duplicate exceptions, error logs, and failed test summaries.
#[derive(Debug, Clone)]
pub struct ErrorCluster {
    pub signature_id: String,
    pub canonical_pattern: String,
    pub classification: String, // new_regression | known_recurring | resolved
    pub occurrences: usize,
    pub sources: Vec<String>,
    pub services: Vec<String>,
    pub first_seen: String,
    pub last_seen: String,
    pub sample_trace_ids: Vec<String>,
}

impl ErrorCluster {
    pub fn to_json(&self) -> Value {
        vjson!({
            "signature_id": (&self.signature_id),
            "canonical_pattern": (&self.canonical_pattern),
            "classification": (&self.classification),
            "occurrences": (self.occurrences as i64),
            "sources": (&self.sources),
            "services": (&self.services),
            "first_seen": (&self.first_seen),
            "last_seen": (&self.last_seen),
            "sample_trace_ids": (&self.sample_trace_ids)
        })
    }
}

/// Stability classification for a verification command or scenario across recorded history.
#[derive(Debug, Clone)]
pub struct VerificationStability {
    pub command_or_scenario: String,
    pub classification: String, // flaky | regressed | persistently_failing | recovered | stable_passing
    pub total_runs: usize,
    pub passed_runs: usize,
    pub failed_runs: usize,
    pub flip_count: usize,
    pub same_commit_flap: bool,
    pub stability_score: f64,
    pub commits_seen: Vec<String>,
    pub flaky_test_names: Vec<String>,
}

impl VerificationStability {
    pub fn to_json(&self) -> Value {
        vjson!({
            "command_or_scenario": (&self.command_or_scenario),
            "classification": (&self.classification),
            "total_runs": (self.total_runs as i64),
            "passed_runs": (self.passed_runs as i64),
            "failed_runs": (self.failed_runs as i64),
            "flip_count": (self.flip_count as i64),
            "same_commit_flap": (self.same_commit_flap),
            "stability_score": ((self.stability_score * 1000.0).round() / 1000.0),
            "commits_seen": (&self.commits_seen),
            "flaky_test_names": (&self.flaky_test_names)
        })
    }
}

/// Auditable evidence-backed ship-readiness verdict combining code, runtime, contract, and verification signals.
#[derive(Debug, Clone)]
pub struct ShipReadinessReport {
    pub verdict: String, // ready | ready_with_warnings | blocked
    pub readiness_score: u32,
    pub blockers: Vec<String>,
    pub warnings: Vec<String>,
    pub proof_checklist: Vec<Value>,
    pub next_actions: Vec<String>,
}

impl ShipReadinessReport {
    pub fn to_json(&self) -> Value {
        vjson!({
            "verdict": (&self.verdict),
            "readiness_score": (self.readiness_score as i64),
            "blockers": (&self.blockers),
            "warnings": (&self.warnings),
            "proof_checklist": (Value::Array(self.proof_checklist.clone())),
            "next_actions": (&self.next_actions)
        })
    }
}

/// Normalizes volatile runtime tokens (UUIDs, long hex strings, timestamps, numbers, quoted literals)
/// so duplicate errors collapse into a stable canonical failure signature.
pub fn normalize_error_signature(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(200));
    for token in raw.split_whitespace().take(32) {
        if !out.is_empty() {
            out.push(' ');
        }
        let cleaned = token.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '[' | ']'));
        if is_iso_timestamp(cleaned) {
            out.push_str("<ts>");
        } else if is_uuid(cleaned) {
            out.push_str("<uuid>");
        } else if cleaned.len() >= 12 && cleaned.bytes().all(|b| b.is_ascii_hexdigit()) {
            out.push_str("<hex>");
        } else if let Some((prefix, _)) = cleaned.split_once("0x")
            && cleaned.len() > prefix.len() + 2
            && cleaned[prefix.len() + 2..]
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            out.push_str(prefix);
            out.push_str("<addr>");
        } else if !cleaned.is_empty() && cleaned.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            out.push_str("<num>");
        } else if let Some((k, v)) = cleaned.split_once('=')
            && !k.is_empty()
            && !v.is_empty()
        {
            let norm_v = if v.bytes().all(|b| b.is_ascii_digit()) {
                "<num>"
            } else if is_uuid(v.trim_matches(['"', '\''])) {
                "<uuid>"
            } else {
                "<val>"
            };
            out.push_str(k);
            out.push('=');
            out.push_str(norm_v);
        } else if cleaned.starts_with('"') && cleaned.ends_with('"') && cleaned.len() > 2 {
            out.push_str("\"<str>\"");
        } else if cleaned.starts_with('\'') && cleaned.ends_with('\'') && cleaned.len() > 2 {
            out.push_str("'<str>'");
        } else {
            out.push_str(&cleaned.to_ascii_lowercase());
        }
        if out.len() >= 180 {
            break;
        }
    }
    if out.is_empty() {
        "unspecified_error".into()
    } else {
        out
    }
}

fn is_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, &c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit())
}

fn is_iso_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 19
        && b[4] == b'-'
        && b[7] == b'-'
        && (b[10] == b'T' || b[10] == b't')
        && b[13] == b':'
        && b[16] == b':'
}

struct ClusterAcc {
    pattern: String,
    occurrences: usize,
    sources: BTreeSet<String>,
    services: BTreeSet<String>,
    first_seen: String,
    last_seen: String,
    trace_ids: Vec<String>,
    in_older_half: bool,
    in_newer_half: bool,
}

/// Clusters duplicate runtime errors, exception logs, and failed verifications by canonical signature
/// and classifies each cluster as `new_regression`, `known_recurring`, or `resolved`.
pub fn cluster_error_signatures(
    events: &[CanonicalEvent],
    verifications: &[VerificationRecord],
) -> Vec<ErrorCluster> {
    let mut min_ts = i64::MAX;
    let mut max_ts = i64::MIN;
    let mut distinct_ts = BTreeSet::new();
    for ev in events {
        min_ts = min_ts.min(ev.timestamp_unix_ms);
        max_ts = max_ts.max(ev.timestamp_unix_ms);
        distinct_ts.insert(ev.timestamp_unix_ms);
    }
    let has_split = distinct_ts.len() >= 2 && max_ts > min_ts;
    let mid_ts = if has_split {
        min_ts + (max_ts - min_ts) / 2
    } else {
        i64::MIN
    };

    let mut clusters: BTreeMap<String, ClusterAcc> = BTreeMap::new();

    for ev in events.iter().filter(|e| e.status != EventStatus::Success) {
        let raw_msg = ev
            .attributes
            .get("otel.exceptions")
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .or_else(|| {
                ev.attributes
                    .get("otel.status_description")
                    .and_then(Value::as_str)
            })
            .or_else(|| ev.attributes.get("log.body").and_then(Value::as_str))
            .unwrap_or(&ev.normalized_operation);
        let pattern = format!(
            "{}: {}",
            ev.service_name,
            normalize_error_signature(raw_msg)
        );
        let sig_id = format!("sig-{}", &sha256_hex(pattern.as_bytes())[..8]);
        let is_newer = !has_split || ev.timestamp_unix_ms > mid_ts;

        let acc = clusters.entry(sig_id).or_insert_with(|| ClusterAcc {
            pattern,
            occurrences: 0,
            sources: BTreeSet::new(),
            services: BTreeSet::new(),
            first_seen: ev.timestamp.clone(),
            last_seen: ev.timestamp.clone(),
            trace_ids: Vec::new(),
            in_older_half: false,
            in_newer_half: false,
        });
        acc.occurrences += 1;
        acc.sources.insert("runtime_event".into());
        acc.services.insert(ev.service_name.clone());
        if ev.timestamp < acc.first_seen {
            acc.first_seen = ev.timestamp.clone();
        }
        if ev.timestamp > acc.last_seen {
            acc.last_seen = ev.timestamp.clone();
        }
        if acc.trace_ids.len() < 5 && !acc.trace_ids.contains(&ev.trace_id) {
            acc.trace_ids.push(ev.trace_id.clone());
        }
        if has_split {
            if is_newer {
                acc.in_newer_half = true;
            } else {
                acc.in_older_half = true;
            }
        } else {
            acc.in_newer_half = true;
        }
    }

    for ver in verifications.iter().filter(|v| v.status == "failed") {
        let raw_msg = if !ver.failing_test_names.is_empty() {
            ver.failing_test_names.join(", ")
        } else {
            ver.summary.clone()
        };
        let pattern = format!(
            "verify({}): {}",
            ver.command_or_scenario,
            normalize_error_signature(&raw_msg)
        );
        let sig_id = format!("sig-{}", &sha256_hex(pattern.as_bytes())[..8]);
        let acc = clusters.entry(sig_id).or_insert_with(|| ClusterAcc {
            pattern,
            occurrences: 0,
            sources: BTreeSet::new(),
            services: BTreeSet::new(),
            first_seen: ver.recorded_at.clone(),
            last_seen: ver.recorded_at.clone(),
            trace_ids: Vec::new(),
            in_older_half: false,
            in_newer_half: true,
        });
        acc.occurrences += 1;
        acc.sources.insert("verification".into());
        if ver.recorded_at < acc.first_seen {
            acc.first_seen = ver.recorded_at.clone();
        }
        if ver.recorded_at > acc.last_seen {
            acc.last_seen = ver.recorded_at.clone();
        }
        acc.in_newer_half = true;
    }

    let mut out: Vec<ErrorCluster> = clusters
        .into_iter()
        .map(|(signature_id, acc)| {
            let classification = if !has_split {
                "active"
            } else if acc.in_newer_half && !acc.in_older_half {
                "new_regression"
            } else if acc.in_older_half && !acc.in_newer_half {
                "resolved"
            } else {
                "known_recurring"
            };
            ErrorCluster {
                signature_id,
                canonical_pattern: acc.pattern,
                classification: classification.into(),
                occurrences: acc.occurrences,
                sources: acc.sources.into_iter().collect(),
                services: acc.services.into_iter().collect(),
                first_seen: acc.first_seen,
                last_seen: acc.last_seen,
                sample_trace_ids: acc.trace_ids,
            }
        })
        .collect();

    out.sort_by(|a, b| {
        let rank = |c: &str| match c {
            "new_regression" => 0u8,
            "active" => 1,
            "known_recurring" => 2,
            _ => 3,
        };
        rank(&a.classification)
            .cmp(&rank(&b.classification))
            .then_with(|| b.occurrences.cmp(&a.occurrences))
            .then_with(|| a.signature_id.cmp(&b.signature_id))
    });
    out.truncate(25);
    out
}

/// Analyzes historical verification runs to detect true flaky tests (same-commit flip-flops or
/// repeated pass/fail oscillation), regressions, persistent failures, and recoveries.
pub fn analyze_verification_stability(
    verifications: &[VerificationRecord],
) -> Vec<VerificationStability> {
    let mut by_cmd: BTreeMap<String, Vec<&VerificationRecord>> = BTreeMap::new();
    for v in verifications {
        by_cmd
            .entry(v.command_or_scenario.clone())
            .or_default()
            .push(v);
    }

    let mut out = Vec::new();
    for (cmd, mut runs) in by_cmd {
        // Sort chronologically oldest -> newest
        runs.sort_by(|a, b| {
            a.recorded_at
                .cmp(&b.recorded_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        let total = runs.len();
        let passed = runs.iter().filter(|r| r.status == "passed").count();
        let failed = runs.iter().filter(|r| r.status == "failed").count();

        let mut flip_count = 0usize;
        let mut prev_status: Option<&str> = None;
        let mut commit_outcomes: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        let mut commits_seen = BTreeSet::new();
        let mut failing_tests_set = BTreeSet::new();

        for r in &runs {
            if matches!(r.status.as_str(), "passed" | "failed") {
                if let Some(prev) = prev_status
                    && prev != r.status
                {
                    flip_count += 1;
                }
                prev_status = Some(r.status.as_str());
            }
            if let Some(ref c) = r.git_commit {
                commits_seen.insert(c.clone());
                commit_outcomes
                    .entry(c.clone())
                    .or_default()
                    .insert(r.status.as_str());
            }
            if r.status == "failed" {
                for name in &r.failing_test_names {
                    failing_tests_set.insert(name.clone());
                }
            }
        }

        let same_commit_flap = commit_outcomes
            .values()
            .any(|outcomes| outcomes.contains("passed") && outcomes.contains("failed"));
        let last_status = runs.last().map(|r| r.status.as_str()).unwrap_or("unknown");

        let classification = if same_commit_flap || flip_count >= 2 {
            "flaky"
        } else if last_status == "failed" && passed > 0 {
            "regressed"
        } else if last_status == "failed" {
            "persistently_failing"
        } else if last_status == "passed" && failed > 0 {
            "recovered"
        } else {
            "stable_passing"
        };

        let stability_score = if total == 0 {
            0.0
        } else if same_commit_flap {
            (1.0 - (flip_count as f64 / total as f64)).clamp(0.05, 0.65)
        } else if total == 1 {
            if passed == 1 { 0.9 } else { 0.2 }
        } else {
            (1.0 - (flip_count as f64 / (total as f64 - 1.0)) * 0.6
                - (failed as f64 / total as f64) * 0.35)
                .clamp(0.0, 1.0)
        };

        out.push(VerificationStability {
            command_or_scenario: cmd,
            classification: classification.into(),
            total_runs: total,
            passed_runs: passed,
            failed_runs: failed,
            flip_count,
            same_commit_flap,
            stability_score,
            commits_seen: commits_seen.into_iter().collect(),
            flaky_test_names: if classification == "flaky" {
                failing_tests_set.into_iter().collect()
            } else {
                Vec::new()
            },
        });
    }

    out.sort_by(|a, b| {
        let rank = |c: &str| match c {
            "flaky" => 0u8,
            "regressed" => 1,
            "persistently_failing" => 2,
            "recovered" => 3,
            _ => 4,
        };
        rank(&a.classification)
            .cmp(&rank(&b.classification))
            .then_with(|| b.flip_count.cmp(&a.flip_count))
            .then_with(|| a.command_or_scenario.cmp(&b.command_or_scenario))
    });
    out
}

/// Computes an auditable, deterministic ship-readiness gate across verification results,
/// contracts, runtime anomalies, flaky tests, error clusters, and untested modified symbols.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_ship_readiness(
    changed_files: &[String],
    uncovered_files: &[String],
    untested_symbols: &[String],
    current_head_passed: &[&VerificationRecord],
    stale_passed_count: usize,
    failed_verifications: &[&VerificationRecord],
    contracts: &[StoredContract],
    anomalies: &[RuntimeAnomaly],
    stability: &[VerificationStability],
    error_clusters: &[ErrorCluster],
    runtime_event_count: usize,
) -> ShipReadinessReport {
    let mut score: i32 = 100;
    let mut blockers = Vec::new();
    let mut warnings = Vec::new();
    let mut next_actions = Vec::new();
    let mut checklist = Vec::new();

    // 1. Failing verifications
    let fail_ok = failed_verifications.is_empty();
    if !fail_ok {
        score -= 40;
        blockers.push(format!(
            "{} failing or contradicted verification run(s) remain unresolved.",
            failed_verifications.len()
        ));
        next_actions.push("verprax_investigate_failure".into());
    }
    checklist.push(vjson!({
        "check": "no_failing_verifications",
        "passed": fail_ok,
        "evidence": (format!("{} failing", failed_verifications.len()))
    }));

    // 2. Reality Contract verification
    let violated_contracts: Vec<&str> = contracts
        .iter()
        .filter(|c| {
            c.requirement_statuses
                .iter()
                .any(|rs| rs.status == "runtime_observed_fail")
        })
        .map(|c| c.contract_key.as_str())
        .collect();
    let unverified_contracts = contracts.iter().filter(|c| !c.runtime_verified).count();
    if !violated_contracts.is_empty() {
        score -= 35;
        blockers.push(format!(
            "Reality Contract violation(s) observed in: {}.",
            violated_contracts.join(", ")
        ));
        next_actions.push("verprax_list_behaviour_contracts".into());
    } else if unverified_contracts > 0 {
        score -= 10;
        warnings.push(format!(
            "{unverified_contracts} declared Reality Contract(s) lack runtime/artifact verification."
        ));
    }
    checklist.push(vjson!({
        "check": "reality_contracts_clean",
        "passed": (violated_contracts.is_empty()),
        "evidence": (format!("{} violated, {} unverified, {} total", violated_contracts.len(), unverified_contracts, contracts.len()))
    }));

    // 3. Critical/high runtime anomalies
    let critical_anomalies: Vec<&RuntimeAnomaly> = anomalies
        .iter()
        .filter(|a| a.severity == "critical" || a.kind == "dependency_cycle")
        .collect();
    let other_anomalies = anomalies.len().saturating_sub(critical_anomalies.len());
    if !critical_anomalies.is_empty() {
        score -= 30;
        blockers.push(format!(
            "{} critical runtime anomaly/anomalies detected ({}).",
            critical_anomalies.len(),
            critical_anomalies
                .iter()
                .map(|a| a.kind.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    } else if other_anomalies > 0 {
        score -= 10;
        warnings.push(format!(
            "{other_anomalies} non-critical runtime anomaly/anomalies detected (N+1 or tail latency)."
        ));
    }
    checklist.push(vjson!({
        "check": "no_critical_runtime_anomalies",
        "passed": (critical_anomalies.is_empty()),
        "evidence": (format!("{} critical, {} other", critical_anomalies.len(), other_anomalies))
    }));

    // 4. Independent corroboration (anti-hallucination proof)
    let corroborated_passed = current_head_passed
        .iter()
        .filter(|v| v.evidence_class.is_independently_verified())
        .count();
    let has_corroboration = corroborated_passed > 0 || runtime_event_count > 0;
    if current_head_passed.is_empty() {
        score -= 25;
        blockers.push("No passing verification recorded on current HEAD.".into());
        next_actions.push("verprax_get_verification_plan".into());
    } else if !has_corroboration {
        score -= 15;
        warnings.push("Passing runs are harness_reported only; run `verprax verify -- <cmd>`, attach JUnit/TAP/JSON artifacts, or ingest OTLP traces for independent corroboration.".into());
    }
    checklist.push(vjson!({
        "check": "independent_corroboration",
        "passed": has_corroboration,
        "evidence": (format!("{corroborated_passed} corroborated run(s), {runtime_event_count} OTLP event(s)"))
    }));

    // 5. Coverage of changed files & modified symbols
    if !changed_files.is_empty() && !uncovered_files.is_empty() {
        score -= 15;
        warnings.push(format!(
            "{} changed file(s) lack passing verification coverage on HEAD.",
            uncovered_files.len()
        ));
    }
    if !untested_symbols.is_empty() {
        score -= 10;
        warnings.push(format!(
            "{} modified function symbol(s) have zero test references.",
            untested_symbols.len()
        ));
    }
    checklist.push(vjson!({
        "check": "changed_files_covered",
        "passed": (uncovered_files.is_empty()),
        "evidence": (format!("{}/{} changed file(s) covered", changed_files.len().saturating_sub(uncovered_files.len()), changed_files.len()))
    }));

    // 6. Flaky tests & new error clusters
    let flaky_count = stability
        .iter()
        .filter(|s| s.classification == "flaky")
        .count();
    if flaky_count > 0 {
        score -= 12;
        warnings.push(format!(
            "{flaky_count} verification command(s) exhibit flaky pass/fail oscillation."
        ));
    }
    let new_reg_clusters = error_clusters
        .iter()
        .filter(|c| c.classification == "new_regression")
        .count();
    if new_reg_clusters > 0 {
        score -= 20;
        blockers.push(format!(
            "{new_reg_clusters} new runtime/verification error signature(s) emerged in the latest window."
        ));
    }
    if stale_passed_count > 0 {
        score -= 5;
        warnings.push(format!(
            "{stale_passed_count} passing run(s) belong to older git commits."
        ));
    }
    checklist.push(vjson!({
        "check": "no_flaky_or_new_error_clusters",
        "passed": (flaky_count == 0 && new_reg_clusters == 0),
        "evidence": (format!("{flaky_count} flaky, {new_reg_clusters} new error cluster(s)"))
    }));

    let verdict = if !blockers.is_empty() {
        "blocked"
    } else if !warnings.is_empty() {
        "ready_with_warnings"
    } else {
        "ready"
    };
    if next_actions.is_empty() {
        next_actions.push(if verdict == "ready" {
            "ready_to_ship".into()
        } else {
            "verprax_get_verification_plan".into()
        });
    }

    ShipReadinessReport {
        verdict: verdict.into(),
        readiness_score: score.clamp(0, 100) as u32,
        blockers,
        warnings,
        proof_checklist: checklist,
        next_actions,
    }
}

/// Filters `VerificationRecord` slice to those relevant to `EvidenceClass` sanity (used by callers/tests).
#[allow(dead_code)]
pub fn count_independently_verified(verifications: &[VerificationRecord]) -> usize {
    verifications
        .iter()
        .filter(|v| v.evidence_class != EvidenceClass::HarnessReported)
        .count()
}
