pub mod comparison;
pub mod contracts;
pub mod discovery;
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
    TraceSpanNode, TraceTimeline, build_behaviour_graph, build_trace_timeline, discover_workflows,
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
}
