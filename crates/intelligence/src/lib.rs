pub mod comparison;
pub mod contracts;
pub mod discovery;
pub mod retrieval;
pub mod scenarios;

pub use comparison::{assess_change_impact, compare_behaviour};
pub use contracts::{parse_and_validate_contract, ContractDocument, ContractValidationReport};
pub use discovery::{build_behaviour_graph, discover_workflows};
pub use retrieval::{
    compute_change_risk, correlate_failure_evidence, prepare_scenario_for_harness,
    query_project_intelligence, rank_root_cause_hypotheses, tokenize_query, ChangeRiskAssessment,
    PreparedScenarioExecution, RankedIntelligenceItem, RootCauseHypothesis,
};
pub use scenarios::{generate_deterministic_scenarios, ScenarioCategory, ScenarioDefinition};

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use verprax_domain::{
        BehaviourMemoryEntry, DiscoveredWorkflow, EnvironmentId, EvidenceClass, ProjectId,
        VerificationRecord, WorkflowId,
    };

    #[test]
    fn query_intelligence_filters_by_query_and_enforces_limit() {
        let wf = DiscoveredWorkflow {
            id: WorkflowId::new(),
            project_id: ProjectId::new(),
            environment_id: EnvironmentId::new(),
            name: "Workflow: order-service:POST /orders".into(),
            steps: vec!["order-service:POST /orders".into()],
            services: vec!["order-service".into()],
            evidence_class: EvidenceClass::RuntimeObserved,
            confirmed_by_human: false,
            observation_count: 12,
            error_rate: 0.25,
            p95_duration_ms: 85,
            sample_trace_ids: vec!["tr-1".into()],
        };
        let mem = BehaviourMemoryEntry {
            id: "mem-1".into(),
            workspace_id: "ws-1".into(),
            kind: "failure_pattern".into(),
            title: "Duplicate order records on retry".into(),
            summary: "POST /orders lacked idempotency key check".into(),
            evidence_class: EvidenceClass::RuntimeObserved,
            evidence_refs: vec!["tr-1".into()],
            confidence: "high".into(),
            stale: false,
            updated_at: Utc::now(),
        };

        let results = query_project_intelligence(
            Some("duplicate order"),
            1,
            &[wf],
            &[mem],
            &[],
            &[],
            &["src/orders.rs".into(), "src/auth.rs".into()],
        );
        assert_eq!(results.len(), 1);
        assert!(results[0].title.to_ascii_lowercase().contains("order"));
    }

    #[test]
    fn scenario_preparation_blocks_production_unconditionally() {
        let prep = prepare_scenario_for_harness(
            "scn-1",
            "Duplicate order check",
            "production",
            "high",
            &["POST /orders twice".into()],
            &["Only one record persisted".into()],
            &[],
            &["cargo test".into()],
        );
        assert_eq!(prep.status, "blocked_production_readonly");
        assert_eq!(prep.execution_mode, "blocked");
    }

    #[test]
    fn change_risk_and_root_cause_hypotheses_score_evidence() {
        let risk = compute_change_risk(
            &["src/auth/token_validator.rs".into()],
            &["src/api/middleware.rs".into(), "src/api/routes.rs".into()],
            2,
            1,
            1,
        );
        assert!(risk.risk_score >= 70);
        assert_eq!(risk.risk_level, "critical");
        assert!(!risk.risk_factors.is_empty());

        let failed = VerificationRecord {
            id: "ver-1".into(),
            workspace_id: "ws-1".into(),
            source: "harness_test".into(),
            command_or_scenario: "cargo test -p auth".into(),
            working_directory: None,
            test_framework: Some("cargo-test".into()),
            status: "failed".into(),
            exit_code: Some(101),
            duration_ms: 420,
            git_branch: Some("main".into()),
            git_commit: Some("abc1234".into()),
            summary: "Token expiry validation failed".into(),
            redacted_output: String::new(),
            affected_files: vec!["src/auth/token_validator.rs".into()],
            artifact_refs: vec![],
            artifact_sha256: None,
            evidence_class: EvidenceClass::HarnessReported,
            recorded_at: Utc::now(),
        };

        let hypotheses = rank_root_cause_hypotheses(
            &[("src/auth/token_validator.rs".into(), 42, 8)],
            &[&failed],
            &["src/auth/token_validator.rs".into()],
        );
        assert_eq!(hypotheses.len(), 1);
        assert_eq!(hypotheses[0].candidate_file, "src/auth/token_validator.rs");
        assert_eq!(hypotheses[0].confidence, "high");
        assert_eq!(hypotheses[0].line_hints, vec![42]);
    }
}
