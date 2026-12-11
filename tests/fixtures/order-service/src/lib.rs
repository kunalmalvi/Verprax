//! Controlled internal test fixture simulating a multi-step order creation service
//! with a toggleable duplicate-record idempotency bug (`allow_duplicate_bug = true`).
//! Used strictly inside automated Verprax tests; never treated as external customer telemetry.

use chrono::Utc;
use std::collections::{BTreeMap, HashMap};
use verprax_domain::EventStatus;
use verprax_telemetry::RawOtlpSpan;

#[derive(Debug, Clone)]
pub struct OrderRecord {
    pub order_id: String,
    pub idempotency_key: String,
    pub amount_cents: u64,
}

#[derive(Default)]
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

    /// Executes a 3-step workflow (`validate_order` -> `reserve_inventory` -> `persist_order`)
    /// and emits correlated OTLP spans for Verprax telemetry ingestion tests.
    pub fn create_order(
        &mut self,
        trace_id: &str,
        idempotency_key: &str,
        amount_cents: u64,
    ) -> (Result<OrderRecord, String>, Vec<RawOtlpSpan>) {
        let now = Utc::now();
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
            timestamp: now,
            duration_ms: 45,
            status: Some(EventStatus::Success),
            attributes: BTreeMap::from([
                (
                    "http.header.authorization".into(),
                    serde_json::json!("Bearer fixture-secret-token"),
                ),
                (
                    "order.idempotency_key".into(),
                    serde_json::json!(idempotency_key),
                ),
            ]),
        }];

        if amount_cents == 0 {
            spans[0].status = Some(EventStatus::Error);
            return (Err("amount must be positive".into()), spans);
        }

        spans.push(RawOtlpSpan {
            event_id: None,
            trace_id: trace_id.into(),
            span_id: inv_span.clone(),
            parent_span_id: Some(root_span.clone()),
            service_name: "inventory-service".into(),
            operation_name: "reserve_stock".into(),
            event_type: Some("dep.rpc".into()),
            timestamp: now,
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
            timestamp: now,
            duration_ms: 12,
            status: Some(if duplicate {
                EventStatus::Error
            } else {
                EventStatus::Success
            }),
            attributes: BTreeMap::from([(
                "db.duplicate_key_violation".into(),
                serde_json::json!(duplicate),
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
    use uuid::Uuid;
    use verprax_database::LocalDatabase;
    use verprax_domain::{
        EnvironmentId, EvidenceClass, ProjectId, RegressionKind, VerificationRecord,
    };
    use verprax_intelligence::{
        assess_change_impact, compare_behaviour, discover_workflows, parse_and_validate_contract,
        prepare_scenario_for_harness,
    };
    use verprax_security::RedactionPolicy;
    use verprax_telemetry::ingest_otlp_batch;

    #[tokio::test]
    async fn end_to_end_verprax_intelligence_detects_duplicate_order_regression() {
        let db = LocalDatabase::open_in_memory().await.unwrap();
        let ws_id = db
            .upsert_workspace(
                "ws-fixture-order",
                "order-service",
                "order-service",
                "/fixtures/order-service",
                None,
                Some("main"),
                &["Rust".into()],
                &[],
                &[],
                &["cargo test".into()],
            )
            .await
            .unwrap();

        // 1. Validate fixture Reality Contract (schema valid, runtime_verified remains false)
        let contract_yaml = include_str!("../verprax.reality.yaml");
        let report = parse_and_validate_contract(contract_yaml);
        assert!(report.schema_valid);
        assert!(!report.runtime_verified);

        // 2. Baseline run (bug disabled: idempotent retries succeed with 0% error rate)
        let mut healthy = InMemoryOrderService::new(false);
        let (_, s1) = healthy.create_order("tr-base-1", "key-1", 1500);
        let (_, s2) = healthy.create_order("tr-base-2", "key-1", 1500);
        assert_eq!(healthy.orders.len(), 1);

        let mut seen = HashSet::new();
        let base_ingest = ingest_otlp_batch(
            ProjectId(Uuid::nil()),
            EnvironmentId(Uuid::nil()),
            [s1, s2].concat(),
            &mut seen,
            &RedactionPolicy::default(),
        );
        assert!(base_ingest.redacted_field_count >= 2);
        let baseline_wf = discover_workflows(
            ProjectId(Uuid::nil()),
            EnvironmentId(Uuid::nil()),
            &base_ingest.accepted,
        );

        // 3. Regressed run (bug enabled: duplicate retry creates 2nd record and error span)
        let mut buggy = InMemoryOrderService::new(true);
        let (_, b1) = buggy.create_order("tr-cand-1", "key-2", 1500);
        let (_, b2) = buggy.create_order("tr-cand-2", "key-2", 1500);
        assert_eq!(buggy.orders.len(), 2);

        let cand_ingest = ingest_otlp_batch(
            ProjectId(Uuid::nil()),
            EnvironmentId(Uuid::nil()),
            [b1, b2].concat(),
            &mut seen,
            &RedactionPolicy::default(),
        );
        db.insert_telemetry_events(&ws_id, "testing", &cand_ingest.accepted)
            .await
            .unwrap();
        let candidate_wf = discover_workflows(
            ProjectId(Uuid::nil()),
            EnvironmentId(Uuid::nil()),
            &cand_ingest.accepted,
        );

        // 4. Compare baseline vs candidate -> detects ConfirmedRegression
        let findings = compare_behaviour(&baseline_wf, &candidate_wf);
        assert!(
            findings
                .iter()
                .any(|f| f.classification == RegressionKind::ConfirmedRegression)
        );

        // 5. Change impact consumes real persisted workflows & contracts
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

        // 6. Scenario preparation blocks production and guides harness execution in testing
        let prod_prep = prepare_scenario_for_harness(
            "scn-dup",
            "Duplicate order idempotency",
            "production",
            "high",
            &["POST /orders twice with same key".into()],
            &["Only 1 order record persisted".into()],
            &[],
            &["cargo test".into()],
        );
        assert_eq!(prod_prep.status, "blocked_production_readonly");

        // 7. Record harness verification outcome with truthful HarnessReported provenance
        db.record_verification_result(&VerificationRecord {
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
            git_commit: Some("abc1234".into()),
            summary: "Verified idempotent order creation".into(),
            redacted_output: "".into(),
            affected_files: vec!["src/order_service.rs".into()],
            artifact_refs: vec![],
            artifact_sha256: None,
            evidence_class: EvidenceClass::HarnessReported,
            recorded_at: Utc::now(),
        })
        .await
        .unwrap();

        let stored = db.list_verification_results(&ws_id, 5).await.unwrap();
        assert_eq!(stored[0].evidence_class, EvidenceClass::HarnessReported);
    }
}
