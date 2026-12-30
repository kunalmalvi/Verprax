pub mod comparison;
pub mod contracts;
pub mod discovery;
pub mod proof;
pub mod retrieval;
pub mod scenarios;

pub use comparison::{
    assess_change_impact, compare_behaviour, compare_chronological_events,
    split_chronological_trace_windows,
};
pub use contracts::{
    ContractDocument, ContractValidationReport, evaluate_contract_against_runtime,
    parse_and_validate_contract, synthesize_contract_yaml,
};
pub use discovery::{
    RuntimeAnomaly, ServiceHealth, TraceSpanNode, TraceTimeline, build_behaviour_graph,
    build_trace_timeline, compute_service_health, detect_dependency_cycles,
    detect_runtime_anomalies, discover_workflows,
};
pub use proof::{
    ErrorCluster, ShipReadinessReport, VerificationStability, analyze_verification_stability,
    cluster_error_signatures, evaluate_ship_readiness, normalize_error_signature,
};
pub use retrieval::{
    ChangeRiskAssessment, PreparedScenarioExecution, RankedIntelligenceItem, RootCauseHypothesis,
    compute_change_risk, correlate_failure_evidence, prepare_scenario_for_harness,
    query_project_intelligence, rank_root_cause_hypotheses, tokenize_query,
};
pub use scenarios::{
    ScenarioCategory, ScenarioDefinition, generate_contract_scenarios,
    generate_deterministic_scenarios, generate_failure_reproduction_scenarios,
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use verprax_domain::{
        CanonicalEvent, EventCategory, EventStatus, EvidenceClass, VerificationRecord,
    };

    #[allow(clippy::too_many_arguments)]
    fn make_ev(
        trace_id: &str,
        span_id: &str,
        parent: Option<&str>,
        svc: &str,
        op: &str,
        ts_ms: i64,
        dur: u64,
        status: EventStatus,
    ) -> CanonicalEvent {
        CanonicalEvent {
            event_id: format!("ev-{span_id}"),
            workspace_id: "ws-1".into(),
            environment_name: "testing".into(),
            schema_version: "1.0".into(),
            event_type: "http.request".into(),
            category: EventCategory::HttpOperation,
            source: "opentelemetry".into(),
            timestamp: format!("2026-12-30T00:00:{:02}.000Z", (ts_ms / 1000) % 60),
            timestamp_unix_ms: ts_ms,
            trace_id: trace_id.into(),
            span_id: span_id.into(),
            parent_span_id: parent.map(String::from),
            service_name: svc.into(),
            operation_name: op.into(),
            normalized_operation: op.into(),
            duration_ms: dur,
            status,
            evidence_class: EvidenceClass::RuntimeObserved,
            attributes: BTreeMap::new(),
            redacted_fields: vec![],
            fingerprint: format!("{trace_id}:{span_id}"),
        }
    }

    #[test]
    fn trace_timeline_finds_critical_path_and_root_cause_leaf_error() {
        let events = vec![
            make_ev(
                "t1",
                "s1",
                None,
                "api-gw",
                "POST /orders",
                1000,
                100,
                EventStatus::Error,
            ),
            make_ev(
                "t1",
                "s2",
                Some("s1"),
                "inventory",
                "check",
                1010,
                20,
                EventStatus::Success,
            ),
            make_ev(
                "t1",
                "s3",
                Some("s1"),
                "order-db",
                "INSERT orders",
                1030,
                65,
                EventStatus::Error,
            ),
        ];
        let tl = build_trace_timeline("t1", &events).unwrap();
        assert_eq!(tl.span_count, 3);
        assert_eq!(tl.spans[0].self_time_ms, 15);
        assert_eq!(
            tl.critical_path,
            vec!["api-gw:POST /orders", "order-db:INSERT orders"]
        );
        assert_eq!(tl.root_cause_error_span.unwrap().service_name, "order-db");
    }

    #[test]
    fn evaluates_contract_against_real_spans_without_false_positives() {
        let yaml = r#"
schema_version: "1.0"
contract:
  id: "orders"
  name: "Order flow"
  version: 1
scope:
  services: ["order-service"]
  environments: ["testing"]
requirements:
  - id: "req-create"
    actions:
      - operation: "POST /orders"
    expected: ["Returns 201"]
    severity: "high"
verification:
  methods: ["api"]
"#;
        let parsed = parse_and_validate_contract(yaml);
        assert!(parsed.schema_valid);
        assert!(!parsed.runtime_verified);
        let doc = parsed.parsed.unwrap();

        let (v0, s0) = evaluate_contract_against_runtime(&doc, &[], &[]);
        assert!(!v0);
        assert_eq!(s0[0].status, "unobserved");

        let ok_events = vec![make_ev(
            "t1",
            "s1",
            None,
            "order-service",
            "POST /orders",
            1000,
            25,
            EventStatus::Success,
        )];
        let (v1, s1) = evaluate_contract_against_runtime(&doc, &ok_events, &[]);
        assert!(v1);
        assert_eq!(s1[0].status, "runtime_observed_pass");

        let bad_events = vec![make_ev(
            "t2",
            "s2",
            None,
            "order-service",
            "POST /orders",
            2000,
            25,
            EventStatus::Error,
        )];
        let (v2, s2) = evaluate_contract_against_runtime(&doc, &bad_events, &[]);
        assert!(!v2);
        assert_eq!(s2[0].status, "runtime_observed_fail");
    }

    #[test]
    fn chronological_window_comparison_never_splits_traces() {
        let events = vec![
            make_ev(
                "t1",
                "a1",
                None,
                "order-service",
                "POST /orders",
                1000,
                40,
                EventStatus::Success,
            ),
            make_ev(
                "t1",
                "a2",
                Some("a1"),
                "order-db",
                "INSERT",
                1005,
                10,
                EventStatus::Success,
            ),
            make_ev(
                "t2",
                "b1",
                None,
                "order-service",
                "POST /orders",
                2000,
                40,
                EventStatus::Error,
            ),
            make_ev(
                "t2",
                "b2",
                Some("b1"),
                "order-db",
                "INSERT",
                2005,
                10,
                EventStatus::Error,
            ),
        ];
        let findings = compare_chronological_events("ws-1", &events);
        assert!(!findings.is_empty());
        assert_eq!(findings[0].classification.as_str(), "confirmed_regression");
    }

    #[test]
    fn scenario_prep_and_root_cause_ranker_work() {
        let prep = prepare_scenario_for_harness("s1", "t", "prd", "high", &[], &[], &[], &[]);
        assert_eq!(prep.status, "blocked_production_readonly");

        let failed = VerificationRecord {
            id: "v1".into(),
            workspace_id: "ws-1".into(),
            source: "harness_test".into(),
            command_or_scenario: "cargo test".into(),
            working_directory: None,
            test_framework: Some("cargo-test".into()),
            status: "failed".into(),
            exit_code: Some(101),
            duration_ms: 100,
            git_branch: Some("main".into()),
            git_commit: Some("abc".into()),
            summary: "duplicate".into(),
            redacted_output: String::new(),
            affected_files: vec!["src/order_service.rs".into()],
            artifact_refs: vec![],
            artifact_sha256: None,
            artifact_tests_total: Some(1),
            artifact_tests_failed: Some(1),
            failing_test_names: vec!["dup".into()],
            evidence_class: EvidenceClass::HarnessReported,
            recorded_at: "2026-12-30T00:00:00Z".into(),
        };
        let err_ev = make_ev(
            "t1",
            "e1",
            None,
            "order-service",
            "POST /orders",
            1000,
            30,
            EventStatus::Error,
        );
        let hyp = rank_root_cause_hypotheses(
            &[("src/order_service.rs".into(), 12, 8.0)],
            &[&failed],
            &[&err_ev],
            &["src/order_service.rs".into()],
        );
        assert_eq!(hyp[0].candidate_file, "src/order_service.rs");
        assert_eq!(hyp[0].confidence, "high");
        assert_eq!(hyp[0].evidence_class, EvidenceClass::RuntimeObserved);
    }

    #[test]
    fn detects_n_plus_one_error_rate_latency_outlier_and_cycles() {
        let mut events = vec![
            make_ev(
                "tn1",
                "root",
                None,
                "api",
                "GET /items",
                1000,
                120,
                EventStatus::Success,
            ),
            make_ev(
                "tn1",
                "q1",
                Some("root"),
                "db",
                "SELECT item",
                1001,
                10,
                EventStatus::Success,
            ),
            make_ev(
                "tn1",
                "q2",
                Some("root"),
                "db",
                "SELECT item",
                1012,
                10,
                EventStatus::Success,
            ),
            make_ev(
                "tn1",
                "q3",
                Some("root"),
                "db",
                "SELECT item",
                1023,
                10,
                EventStatus::Error,
            ),
            make_ev(
                "tn1",
                "q4",
                Some("root"),
                "db",
                "SELECT item",
                1034,
                150,
                EventStatus::Success,
            ),
            make_ev(
                "tn1",
                "q5",
                Some("root"),
                "db",
                "SELECT item",
                1050,
                10,
                EventStatus::Success,
            ),
            // Cycle: svc-a -> svc-b -> svc-a
            make_ev(
                "tc1",
                "c1",
                None,
                "svc-a",
                "opA",
                2000,
                20,
                EventStatus::Success,
            ),
            make_ev(
                "tc1",
                "c2",
                Some("c1"),
                "svc-b",
                "opB",
                2005,
                15,
                EventStatus::Success,
            ),
            make_ev(
                "tc1",
                "c3",
                Some("c2"),
                "svc-a",
                "opA",
                2010,
                5,
                EventStatus::Success,
            ),
        ];
        // Add one more error on db so error rate >= 20%
        events.push(make_ev(
            "tn1",
            "q6",
            Some("root"),
            "db",
            "SELECT item",
            1065,
            10,
            EventStatus::Error,
        ));

        let health = compute_service_health("ws-1", &events);
        let db_health = health.iter().find(|h| h.service == "db").unwrap();
        assert_eq!(db_health.call_count, 6);
        assert_eq!(db_health.error_count, 2);
        assert_eq!(db_health.p99_ms, 150);

        let anomalies = detect_runtime_anomalies("ws-1", &events);
        assert!(anomalies.iter().any(|a| a.kind == "n_plus_one"));
        assert!(anomalies.iter().any(|a| a.kind == "high_error_rate"));
        assert!(anomalies.iter().any(|a| a.kind == "latency_outlier"));
        assert!(anomalies.iter().any(|a| a.kind == "dependency_cycle"));

        let graph = build_behaviour_graph("ws-1", &events);
        let cycles = detect_dependency_cycles(&graph);
        assert!(!cycles.is_empty());
    }

    #[test]
    fn enforces_contract_latency_sla_and_prohibited_secret_invariants() {
        let yaml = r#"
schema_version: "1.0"
contract:
  id: "checkout"
  name: "Checkout SLA"
  version: 1
scope:
  services: ["checkout-svc"]
  environments: ["testing"]
requirements:
  - id: "req-sla"
    actions:
      - operation: "POST /checkout"
    expected: ["Responds <= 50ms"]
    prohibited: ["Must not leak authorization secret"]
    severity: "critical"
verification:
  methods: ["api"]
"#;
        let doc = parse_and_validate_contract(yaml).parsed.unwrap();

        let slow_ev = make_ev(
            "t-slow",
            "s1",
            None,
            "checkout-svc",
            "POST /checkout",
            1000,
            120,
            EventStatus::Success,
        );
        let (v_slow, st_slow) = evaluate_contract_against_runtime(&doc, &[slow_ev], &[]);
        assert!(!v_slow);
        assert_eq!(st_slow[0].status, "runtime_observed_fail");
        assert!(st_slow[0].notes.contains("Latency SLA violated"));

        let mut leak_ev = make_ev(
            "t-leak",
            "s2",
            None,
            "checkout-svc",
            "POST /checkout",
            2000,
            20,
            EventStatus::Success,
        );
        leak_ev.attributes.insert(
            "debug.header".into(),
            verprax_core::json::Value::from("Bearer raw_unredacted_token_12345"),
        );
        let (v_leak, st_leak) = evaluate_contract_against_runtime(&doc, &[leak_ev], &[]);
        assert!(!v_leak);
        assert!(st_leak[0].notes.contains("unredacted secret"));
    }

    #[test]
    fn clusters_volatile_error_signatures_and_flags_new_regressions() {
        let mut e_old = make_ev(
            "to1",
            "s1",
            None,
            "auth",
            "POST /login",
            1000,
            15,
            EventStatus::Error,
        );
        e_old.attributes.insert(
            "otel.status_description".into(),
            verprax_core::json::Value::from(
                "Timeout connecting to db 550e8400-e29b-41d4-a716-446655440000 attempt=1",
            ),
        );
        let mut e_new1 = make_ev(
            "tn1",
            "s2",
            None,
            "orders",
            "POST /orders",
            5000,
            25,
            EventStatus::Error,
        );
        e_new1.attributes.insert(
            "otel.status_description".into(),
            verprax_core::json::Value::from(
                "Duplicate key order_id=101 uuid 550e8400-e29b-41d4-a716-446655440001",
            ),
        );
        let mut e_new2 = make_ev(
            "tn2",
            "s3",
            None,
            "orders",
            "POST /orders",
            6000,
            25,
            EventStatus::Error,
        );
        e_new2.attributes.insert(
            "otel.status_description".into(),
            verprax_core::json::Value::from(
                "Duplicate key order_id=202 uuid 550e8400-e29b-41d4-a716-446655440002",
            ),
        );

        let clusters = cluster_error_signatures(&[e_old, e_new1, e_new2], &[]);
        assert_eq!(clusters.len(), 2);
        let new_c = clusters
            .iter()
            .find(|c| c.classification == "new_regression")
            .unwrap();
        assert_eq!(new_c.occurrences, 2);
        assert!(clusters.iter().any(|c| c.classification == "resolved"));
    }

    #[test]
    fn detects_same_commit_flaky_tests_and_computes_ship_readiness() {
        let mk_ver = |id: &str, cmd: &str, status: &str, commit: &str, ts: &str, corr: bool| {
            VerificationRecord {
                id: id.into(),
                workspace_id: "ws-1".into(),
                source: if corr { "cli_verify" } else { "harness_test" }.into(),
                command_or_scenario: cmd.into(),
                working_directory: None,
                test_framework: Some("cargo-test".into()),
                status: status.into(),
                exit_code: Some(if status == "passed" { 0 } else { 1 }),
                duration_ms: 42,
                git_branch: Some("main".into()),
                git_commit: Some(commit.into()),
                summary: status.into(),
                redacted_output: String::new(),
                affected_files: vec!["src/lib.rs".into()],
                artifact_refs: if corr { vec!["out".into()] } else { vec![] },
                artifact_sha256: if corr { Some("a".repeat(64)) } else { None },
                artifact_tests_total: Some(1),
                artifact_tests_failed: Some(usize::from(status == "failed")),
                failing_test_names: if status == "failed" {
                    vec!["flaky_case".into()]
                } else {
                    vec![]
                },
                evidence_class: if corr {
                    EvidenceClass::ArtifactCorrelated
                } else {
                    EvidenceClass::HarnessReported
                },
                recorded_at: ts.into(),
            }
        };

        let runs = vec![
            mk_ver(
                "v1",
                "cargo test",
                "passed",
                "abc123",
                "2026-12-30T00:00:01Z",
                true,
            ),
            mk_ver(
                "v2",
                "cargo test",
                "failed",
                "abc123",
                "2026-12-30T00:00:02Z",
                true,
            ),
            mk_ver(
                "v3",
                "cargo lint",
                "passed",
                "abc123",
                "2026-12-30T00:00:03Z",
                true,
            ),
        ];
        let stability = analyze_verification_stability(&runs);
        let flaky = stability
            .iter()
            .find(|s| s.command_or_scenario == "cargo test")
            .unwrap();
        assert_eq!(flaky.classification, "flaky");
        assert!(flaky.same_commit_flap);
        assert_eq!(flaky.flaky_test_names, vec!["flaky_case"]);

        let blocked = evaluate_ship_readiness(
            &["src/lib.rs".into()],
            &[],
            &[],
            &[&runs[2]],
            0,
            &[&runs[1]],
            &[],
            &[],
            &stability,
            &[],
            0,
        );
        assert_eq!(blocked.verdict, "blocked");
        assert!(blocked.readiness_score < 70);

        let clean = evaluate_ship_readiness(
            &["src/lib.rs".into()],
            &[],
            &[],
            &[&runs[2]],
            0,
            &[],
            &[],
            &[],
            &[],
            &[],
            0,
        );
        assert_eq!(clean.verdict, "ready");
        assert_eq!(clean.readiness_score, 100);
    }

    #[test]
    fn synthesizes_calibrated_sla_and_enforces_seconds_budget() {
        let wf = verprax_domain::DiscoveredWorkflow {
            id: "wf-1".into(),
            name: "POST /checkout".into(),
            entry_operation: "checkout:POST /checkout".into(),
            steps: vec!["checkout:POST /checkout".into()],
            services: vec!["checkout".into()],
            critical_path: vec![],
            evidence_class: EvidenceClass::RuntimeObserved,
            confirmed_by_human: false,
            observation_count: 10,
            error_count: 0,
            error_rate: 0.0,
            p50_duration_ms: 40,
            p95_duration_ms: 100,
            p99_duration_ms: 120,
            sample_trace_ids: vec![],
        };
        let draft = synthesize_contract_yaml("checkout", None, &[wf]);
        assert!(draft.contains("<= 150ms"));
        assert!(draft.contains("N+1 duplicate operation bursts"));

        let yaml_sec = r#"
schema_version: "1.0"
contract:
  id: "slow-sec"
  name: "Seconds SLA"
  version: 1
scope:
  services: ["svc"]
  environments: ["testing"]
requirements:
  - id: "r1"
    actions:
      - operation: "GET /slow"
    expected: ["Responds within 2s"]
    severity: "high"
verification:
  methods: ["api"]
"#;
        let doc = parse_and_validate_contract(yaml_sec).parsed.unwrap();
        let ev = make_ev(
            "t1",
            "s1",
            None,
            "svc",
            "GET /slow",
            1000,
            2500,
            EventStatus::Success,
        );
        let (ok, st) = evaluate_contract_against_runtime(&doc, &[ev], &[]);
        assert!(!ok);
        assert!(st[0].notes.contains("2000ms"));
    }
}
