use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use verprax_domain::{DiscoveredWorkflow, EvidenceClass, ScenarioId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScenarioCategory {
    NormalOperation,
    BoundaryCondition,
    InvalidInput,
    MissingData,
    DuplicateOperation,
    ConcurrentExecution,
    NetworkInterruption,
    Timeout,
    DependencyFailure,
    DatabaseFailure,
    PartialTransactionFailure,
    Recovery,
    AuthenticationFailure,
    PermissionFailure,
    UnexpectedStateTransition,
    PerformanceThreshold,
    HistoricalIncidentReproduction,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ScenarioDefinition {
    pub id: ScenarioId,
    pub title: String,
    pub category: ScenarioCategory,
    pub source_workflow: String,
    pub environment_restriction: String,
    pub risk_level: String,
    pub approved: bool,
    pub evidence_class: EvidenceClass,
    pub steps: Vec<String>,
    pub assertions: Vec<String>,
    pub prohibited_side_effects: Vec<String>,
}

/// Generates baseline deterministic verification scenarios from observed workflows.
/// All generated proposals start with `approved = false` until reviewed.
pub fn generate_deterministic_scenarios(workflow: &DiscoveredWorkflow) -> Vec<ScenarioDefinition> {
    let base_steps = workflow.steps.clone();
    vec![
        ScenarioDefinition {
            id: ScenarioId::new(),
            title: format!("{} — Normal baseline execution", workflow.name),
            category: ScenarioCategory::NormalOperation,
            source_workflow: workflow.name.clone(),
            environment_restriction: "test_only".into(),
            risk_level: "low".into(),
            approved: false,
            evidence_class: EvidenceClass::Declared,
            steps: base_steps.clone(),
            assertions: vec![
                "All workflow spans finish with status=success".into(),
                format!(
                    "Total duration remains within p95 threshold ({}ms)",
                    workflow.p95_duration_ms.max(250)
                ),
            ],
            prohibited_side_effects: vec!["No unredacted secrets emitted in telemetry".into()],
        },
        ScenarioDefinition {
            id: ScenarioId::new(),
            title: format!("{} — Duplicate idempotency check", workflow.name),
            category: ScenarioCategory::DuplicateOperation,
            source_workflow: workflow.name.clone(),
            environment_restriction: "test_only".into(),
            risk_level: "medium".into(),
            approved: false,
            evidence_class: EvidenceClass::Declared,
            steps: base_steps.clone(),
            assertions: vec![
                "Repeated submission does not create duplicate state mutations".into(),
            ],
            prohibited_side_effects: vec!["Double-charge or duplicate session record".into()],
        },
        ScenarioDefinition {
            id: ScenarioId::new(),
            title: format!("{} — Dependency timeout & recovery", workflow.name),
            category: ScenarioCategory::Timeout,
            source_workflow: workflow.name.clone(),
            environment_restriction: "test_only".into(),
            risk_level: "high".into(),
            approved: false,
            evidence_class: EvidenceClass::Declared,
            steps: base_steps,
            assertions: vec![
                "Downstream timeout is surfaced cleanly without hanging worker threads".into(),
                "Partial state transitions roll back deterministically".into(),
            ],
            prohibited_side_effects: vec![
                "Orphaned uncommitted records or leaked credentials".into(),
            ],
        },
    ]
}
