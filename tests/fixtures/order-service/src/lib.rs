//! Controlled internal test fixture simulating a multi-step order creation service
//! with a toggleable duplicate-record idempotency bug (`allow_duplicate_bug = true`).

use std::collections::{BTreeMap, HashMap};
use verprax_core::json::Value;
use verprax_core::time::{now_rfc3339, now_unix_ms};
use verprax_domain::EventStatus;
use verprax_telemetry::RawOtlpSpan;

#[derive(Debug, Clone)]
pub struct OrderRecord {
    pub order_id: String,
    pub idempotency_key: String,
    pub amount_cents: u64,
}

#[derive(Debug, Default)]
pub struct InMemoryOrderService {
    pub orders: Vec<OrderRecord>,
    by_key: HashMap<String, String>,
    pub allow_duplicate_bug: bool,
}

impl InMemoryOrderService {
    pub fn new(allow_duplicate_bug: bool) -> Self {
        Self {
            orders: Vec::new(),
            by_key: HashMap::new(),
            allow_duplicate_bug,
        }
    }

    pub fn create_order(
        &mut self,
        trace_id: &str,
        idempotency_key: &str,
        amount_cents: u64,
        ts_offset_ms: i64,
    ) -> (Result<OrderRecord, String>, Vec<RawOtlpSpan>) {
        let ts = now_rfc3339();
        let ts_ms = now_unix_ms() + ts_offset_ms;
        let root_span = format!("{trace_id}-sp1");
        let inv_span = format!("{trace_id}-sp2");
        let db_span = format!("{trace_id}-sp3");

        let mut spans = vec![RawOtlpSpan {
            event_id: None,
            trace_id: trace_id.into(),
            span_id: root_span.clone(),
            parent_span_id: None,
            service_name: "order-service".into(),
            operation_name: "POST /orders".into(),
            event_type: Some("http.request".into()),
            timestamp: ts.clone(),
            timestamp_unix_ms: ts_ms,
            duration_ms: 45,
            status: Some(EventStatus::Success),
            attributes: BTreeMap::from([
                (
                    "http.header.authorization".into(),
                    Value::from("Bearer fixture-secret-token"),
                ),
                ("order.idempotency_key".into(), Value::from(idempotency_key)),
            ]),
        }];

        if amount_cents == 0 {
            spans[0].status = Some(EventStatus::Error);
            return (Err("amount must be positive".into()), spans);
        }

        spans.push(RawOtlpSpan {
            event_id: None,
            trace_id: trace_id.into(),
            span_id: inv_span,
            parent_span_id: Some(root_span.clone()),
            service_name: "inventory-service".into(),
            operation_name: "reserve_stock".into(),
            event_type: Some("dep.rpc".into()),
            timestamp: ts.clone(),
            timestamp_unix_ms: ts_ms + 5,
            duration_ms: 18,
            status: Some(EventStatus::Success),
            attributes: BTreeMap::new(),
        });

        let duplicate = self.by_key.contains_key(idempotency_key);
        if duplicate && !self.allow_duplicate_bug {
            let existing_id = self.by_key[idempotency_key].clone();
            let existing = self
                .orders
                .iter()
                .find(|o| o.order_id == existing_id)
                .cloned()
                .unwrap();
            return (Ok(existing), spans);
        }

        let order = OrderRecord {
            order_id: format!("ord-{}", self.orders.len() + 1),
            idempotency_key: idempotency_key.into(),
            amount_cents,
        };
        self.orders.push(order.clone());
        self.by_key
            .insert(idempotency_key.into(), order.order_id.clone());

        spans.push(RawOtlpSpan {
            event_id: None,
            trace_id: trace_id.into(),
            span_id: db_span,
            parent_span_id: Some(root_span),
            service_name: "order-db".into(),
            operation_name: "INSERT orders".into(),
            event_type: Some("db.query".into()),
            timestamp: ts,
            timestamp_unix_ms: ts_ms + 25,
            duration_ms: 12,
            status: Some(if duplicate {
                EventStatus::Error
            } else {
                EventStatus::Success
            }),
            attributes: BTreeMap::from([(
                "db.duplicate_key_violation".into(),
                Value::Bool(duplicate),
            )]),
        });

        if duplicate {
            spans[0].status = Some(EventStatus::Error);
        }

        (Ok(order), spans)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use verprax_domain::{EvidenceClass, RegressionKind, VerificationRecord, WorkspaceRecord};
    use verprax_intelligence::{
        assess_change_impact, compare_behaviour, discover_workflows,
        evaluate_contract_against_runtime, parse_and_validate_contract,
        prepare_scenario_for_harness,
    };
    use verprax_security::RedactionPolicy;
    use verprax_store::LocalStore;
    use verprax_telemetry::ingest_otlp_batch;

    #[test]
    fn end_to_end_zero_dep_intelligence_detects_duplicate_order_regression() {
        let store = LocalStore::open_in_memory();
        let now = now_rfc3339();
        let ws_id = store
            .upsert_workspace(WorkspaceRecord {
                id: "ws-fixture-order".into(),
                slug: "order-service".into(),
                name: "order-service".into(),
                root_path: "/fixtures/order-service".into(),
                git_root: None,
                git_branch: Some("main".into()),
                git_commit: Some("abc".into()),
                languages: vec!["Rust".into()],
                frameworks: vec![],
                monorepo_packages: vec![],
                test_commands: vec!["cargo test".into()],
                allowed_replay_hosts: vec!["localhost".into()],
                retention_days: 30,
                last_indexed_at: now.clone(),
                created_at: now.clone(),
            })
            .unwrap();

        let contract_yaml = include_str!("../verprax.reality.yaml");
        let report = parse_and_validate_contract(contract_yaml);
        assert!(report.schema_valid);
        assert!(!report.runtime_verified);
        let doc = report.parsed.unwrap();

        // Healthy baseline
        let mut healthy = InMemoryOrderService::new(false);
        let (_, s1) = healthy.create_order("tr-base-1", "key-1", 1500, 0);
        let (_, s2) = healthy.create_order("tr-base-2", "key-1", 1500, 100);
        assert_eq!(healthy.orders.len(), 1);

        let mut seen = HashSet::new();
        let base_ingest = ingest_otlp_batch(
            &ws_id,
            "testing",
            [s1, s2].concat(),
            &mut seen,
            &RedactionPolicy::default(),
        );
        assert!(base_ingest.redacted_field_count >= 2);
        let (ok_verified, _) = evaluate_contract_against_runtime(&doc, &base_ingest.accepted, &[]);
        assert!(ok_verified);
        let baseline_wf = discover_workflows(&ws_id, &base_ingest.accepted);

        // Buggy candidate
        let mut buggy = InMemoryOrderService::new(true);
        let (_, b1) = buggy.create_order("tr-cand-1", "key-2", 1500, 1000);
        let (_, b2) = buggy.create_order("tr-cand-2", "key-2", 1500, 1100);
        assert_eq!(buggy.orders.len(), 2);

        let cand_ingest = ingest_otlp_batch(
            &ws_id,
            "testing",
            [b1, b2].concat(),
            &mut seen,
            &RedactionPolicy::default(),
        );
        let (fail_verified, _) =
            evaluate_contract_against_runtime(&doc, &cand_ingest.accepted, &[]);
        assert!(!fail_verified);
        store
            .insert_telemetry_events(&ws_id, "testing", &cand_ingest.accepted)
            .unwrap();
        let candidate_wf = discover_workflows(&ws_id, &cand_ingest.accepted);

        let findings = compare_behaviour(&baseline_wf, &candidate_wf);
        assert!(
            findings
                .iter()
                .any(|f| f.classification == RegressionKind::ConfirmedRegression)
        );

        let impact = assess_change_impact(
            "fix/idempotency",
            &["src/order_service.rs".into()],
            &candidate_wf,
            &[("order-idempotency".into(), vec!["order-service".into()])],
            &[],
        );
        assert!(!impact.affected_workflows.is_empty());
        assert!(
            impact
                .related_contracts
                .contains(&"order-idempotency".to_string())
        );

        let prod_prep = prepare_scenario_for_harness(
            "scn-dup",
            "Duplicate order idempotency",
            "production",
            "high",
            &["POST /orders twice".into()],
            &["Only 1 row".into()],
            &[],
            &["cargo test".into()],
        );
        assert_eq!(prod_prep.status, "blocked_production_readonly");

        store
            .record_verification_result(&VerificationRecord {
                id: "ver-fix-1".into(),
                workspace_id: ws_id.clone(),
                source: "harness_test".into(),
                command_or_scenario: "cargo test -p verprax-fixture-order-service".into(),
                working_directory: Some("/fixtures/order-service".into()),
                test_framework: Some("cargo-test".into()),
                status: "passed".into(),
                exit_code: Some(0),
                duration_ms: 85,
                git_branch: Some("fix/idempotency".into()),
                git_commit: Some("abc".into()),
                summary: "Verified idempotent order creation".into(),
                redacted_output: String::new(),
                affected_files: vec!["src/order_service.rs".into()],
                artifact_refs: vec![],
                artifact_sha256: None,
                artifact_tests_total: None,
                artifact_tests_failed: None,
                failing_test_names: vec![],
                evidence_class: EvidenceClass::HarnessReported,
                recorded_at: now,
            })
            .unwrap();

        let stored = store.list_verification_results(&ws_id, 5);
        assert_eq!(stored[0].evidence_class, EvidenceClass::HarnessReported);
    }
}
