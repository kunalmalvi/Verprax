use crate::contracts::ContractDocument;
use verprax_core::crypto::short_id;
use verprax_domain::{DiscoveredWorkflow, EvidenceClass, VerificationRecord};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScenarioCategory {
    NormalOperation,
    DuplicateOperation,
    Timeout,
    ContractInvariant,
    HistoricalIncidentReproduction,
}

impl ScenarioCategory {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::NormalOperation => "normal_operation",
            Self::DuplicateOperation => "duplicate_operation",
            Self::Timeout => "timeout",
            Self::ContractInvariant => "contract_invariant",
            Self::HistoricalIncidentReproduction => "historical_incident_reproduction",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScenarioDefinition {
    pub id: String,
    pub title: String,
    pub category: ScenarioCategory,
    pub source_workflow: String,
    pub risk_level: String,
    pub evidence_class: EvidenceClass,
    pub steps: Vec<String>,
    pub assertions: Vec<String>,
    pub prohibited_side_effects: Vec<String>,
}

/// Generates deterministic baseline, idempotency, and timeout scenarios from observed workflows.
pub fn generate_deterministic_scenarios(workflow: &DiscoveredWorkflow) -> Vec<ScenarioDefinition> {
    let base_steps = workflow.steps.clone();
    vec![
        ScenarioDefinition {
            id: short_id("scn"),
            title: format!("{} — Normal baseline execution", workflow.name),
            category: ScenarioCategory::NormalOperation,
            source_workflow: workflow.name.clone(),
            risk_level: "low".into(),
            evidence_class: EvidenceClass::Declared,
            steps: base_steps.clone(),
            assertions: vec![
                "All workflow spans finish with status=success".into(),
                format!(
                    "Total duration remains within p95 budget ({}ms)",
                    workflow.p95_duration_ms.max(250)
                ),
            ],
            prohibited_side_effects: vec!["No unredacted secrets emitted in telemetry".into()],
        },
        ScenarioDefinition {
            id: short_id("scn"),
            title: format!("{} — Duplicate idempotency check", workflow.name),
            category: ScenarioCategory::DuplicateOperation,
            source_workflow: workflow.name.clone(),
            risk_level: "medium".into(),
            evidence_class: EvidenceClass::Declared,
            steps: base_steps.clone(),
            assertions: vec![
                "Repeated submission with same key does not create duplicate state mutations"
                    .into(),
            ],
            prohibited_side_effects: vec!["Double-charge or duplicate persistent records".into()],
        },
        ScenarioDefinition {
            id: short_id("scn"),
            title: format!("{} — Dependency timeout & recovery", workflow.name),
            category: ScenarioCategory::Timeout,
            source_workflow: workflow.name.clone(),
            risk_level: "high".into(),
            evidence_class: EvidenceClass::Declared,
            steps: base_steps,
            assertions: vec![
                "Downstream timeout surfaces cleanly without hanging worker threads".into(),
                "Partial state transitions roll back cleanly".into(),
            ],
            prohibited_side_effects: vec!["Orphaned records or leaked credentials".into()],
        },
    ]
}

/// Generates concrete verification scenarios directly from Reality Contract invariants (even without OTLP traces).
pub fn generate_contract_scenarios(doc: &ContractDocument) -> Vec<ScenarioDefinition> {
    doc.requirements
        .iter()
        .map(|req| ScenarioDefinition {
            id: short_id("scn"),
            title: format!("Contract {} — Verify {}", doc.contract.id, req.id),
            category: ScenarioCategory::ContractInvariant,
            source_workflow: format!("contract:{}", doc.contract.id),
            risk_level: req.severity.clone(),
            evidence_class: EvidenceClass::Declared,
            steps: req
                .actions
                .iter()
                .map(|a| format!("Execute operation: {a}"))
                .collect(),
            assertions: req.expected.clone(),
            prohibited_side_effects: req.prohibited.clone(),
        })
        .collect()
}

/// Generates incident-reproduction scenarios from prior failed verification records.
pub fn generate_failure_reproduction_scenarios(
    verifications: &[VerificationRecord],
) -> Vec<ScenarioDefinition> {
    verifications
        .iter()
        .filter(|v| v.status == "failed")
        .take(5)
        .map(|v| {
            let mut steps = vec![format!("Re-run failing check: {}", v.command_or_scenario)];
            if !v.failing_test_names.is_empty() {
                steps.push(format!(
                    "Focus failing tests: {}",
                    v.failing_test_names.join(", ")
                ));
            }
            ScenarioDefinition {
                id: short_id("scn"),
                title: format!("Regression check: {}", v.command_or_scenario),
                category: ScenarioCategory::HistoricalIncidentReproduction,
                source_workflow: v.command_or_scenario.clone(),
                risk_level: "high".into(),
                evidence_class: v.evidence_class,
                steps,
                assertions: vec![
                    "Exit code 0 with zero failing assertions".into(),
                    "Attach workspace artifact (e.g., JUnit XML) for independent corroboration"
                        .into(),
                ],
                prohibited_side_effects: vec!["No skipped or weakened assertions".into()],
            }
        })
        .collect()
}
