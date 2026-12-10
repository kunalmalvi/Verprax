use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;
use uuid::Uuid;

macro_rules! id_newtype {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            pub fn new() -> Self {
                Self(Uuid::new_v4())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "{}", self.0)
            }
        }
    };
}

id_newtype!(ProjectId);
id_newtype!(EnvironmentId);
id_newtype!(WorkflowId);
id_newtype!(ContractId);
id_newtype!(ScenarioId);
id_newtype!(ExecutionRunId);

#[derive(Debug, Error)]
pub enum DomainError {
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("project isolation violation: resource does not belong to project {0}")]
    IsolationViolation(ProjectId),
    #[error("production safety lock: {0}")]
    ProductionProtected(String),
    #[error("unauthorized action: {0}")]
    Unauthorized(String),
    #[error("resource not found: {0}")]
    NotFound(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnvironmentKind {
    Local,
    Development,
    Testing,
    Staging,
    Production,
    Custom,
}

impl EnvironmentKind {
    /// Production environments are read-only by default for replay and active scenario execution.
    pub fn allows_active_execution(&self) -> bool {
        !matches!(self, Self::Production)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceClass {
    Observed,
    Declared,
    Simulated,
    Inferred,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventCategory {
    Trace,
    Span,
    Log,
    Metric,
    HttpOperation,
    BrowserInteraction,
    StateTransition,
    DependencyInteraction,
    CustomApplication,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EventStatus {
    Success,
    Error,
    Timeout,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Project {
    pub id: ProjectId,
    pub slug: String,
    pub name: String,
    pub repository_url: Option<String>,
    pub languages: Vec<String>,
    pub retention_days: u32,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Environment {
    pub id: EnvironmentId,
    pub project_id: ProjectId,
    pub name: String,
    pub kind: EnvironmentKind,
    pub capture_bodies: bool,
    pub replay_permitted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CanonicalEvent {
    pub event_id: String,
    pub schema_version: String,
    pub project_id: ProjectId,
    pub environment_id: EnvironmentId,
    pub event_type: String,
    pub category: EventCategory,
    pub source: String,
    pub timestamp: DateTime<Utc>,
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub service_name: String,
    pub operation_name: String,
    pub duration_ms: u64,
    pub status: EventStatus,
    pub evidence_class: EvidenceClass,
    pub attributes: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RelationshipKind {
    Calls,
    DependsOn,
    Reads,
    Writes,
    Triggers,
    Emits,
    Receives,
    PartOf,
    VerifiedBy,
    AffectedBy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GraphNodeKind {
    Project,
    Service,
    Operation,
    Api,
    Workflow,
    Event,
    Resource,
    Dependency,
    Contract,
    Scenario,
    StateTransition,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BehaviourNode {
    pub id: String,
    pub label: String,
    pub kind: GraphNodeKind,
    pub evidence_class: EvidenceClass,
    pub service: Option<String>,
    pub trace_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BehaviourEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub relation: RelationshipKind,
    pub evidence_class: EvidenceClass,
    pub observation_count: u64,
    pub trace_refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BehaviourGraph {
    pub project_id: ProjectId,
    pub nodes: Vec<BehaviourNode>,
    pub edges: Vec<BehaviourEdge>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct DiscoveredWorkflow {
    pub id: WorkflowId,
    pub project_id: ProjectId,
    pub environment_id: EnvironmentId,
    pub name: String,
    pub steps: Vec<String>,
    pub services: Vec<String>,
    pub evidence_class: EvidenceClass,
    pub confirmed_by_human: bool,
    pub observation_count: u64,
    pub error_rate: f64,
    pub p95_duration_ms: u64,
    pub sample_trace_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RegressionKind {
    ConfirmedRegression,
    PotentialRegression,
    ExpectedDifference,
    Inconclusive,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BehaviourFinding {
    pub id: String,
    pub classification: RegressionKind,
    pub summary: String,
    pub workflow_name: String,
    pub baseline_value: String,
    pub candidate_value: String,
    pub evidence_trace_ids: Vec<String>,
    pub confidence_notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ChangeAssessment {
    pub change_ref: String,
    pub affected_services: Vec<String>,
    pub affected_workflows: Vec<String>,
    pub related_contracts: Vec<String>,
    pub historical_failures: Vec<String>,
    pub suggested_scenarios: Vec<String>,
    pub unverified_assumptions: Vec<String>,
    pub disclaimer: String,
}
