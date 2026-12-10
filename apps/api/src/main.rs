use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::{Arc, RwLock};
use tower_http::trace::TraceLayer;
use verprax_brand as brand;
use verprax_domain::{
    BehaviourGraph, CanonicalEvent, EnvironmentId, Project, ProjectId,
};
use verprax_intelligence::{
    build_behaviour_graph, discover_workflows, parse_and_validate_contract,
    ContractValidationReport,
};
use verprax_security::RedactionPolicy;
use verprax_telemetry::{ingest_otlp_batch, IngestionBatchReport, RawOtlpSpan};

#[derive(Clone)]
struct AppState {
    projects: Arc<RwLock<Vec<Project>>>,
    events: Arc<RwLock<Vec<CanonicalEvent>>>,
    seen_hashes: Arc<RwLock<HashSet<String>>>,
    redaction_policy: RedactionPolicy,
}

#[derive(Serialize)]
struct HealthResponse {
    brand: &'static str,
    status: &'static str,
    version: &'static str,
}

#[derive(Deserialize)]
struct CreateProjectReq {
    slug: String,
    name: String,
    repository_url: Option<String>,
    languages: Vec<String>,
    retention_days: Option<u32>,
}

#[derive(Deserialize)]
struct IngestReq {
    environment_id: EnvironmentId,
    spans: Vec<RawOtlpSpan>,
}

#[derive(Deserialize)]
struct ValidateContractReq {
    raw_yaml: String,
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        brand: &brand::current().brand.name,
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

async fn list_projects(State(state): State<AppState>) -> Json<Vec<Project>> {
    let projects = state.projects.read().expect("lock poisoned").clone();
    Json(projects)
}

async fn create_project(
    State(state): State<AppState>,
    Json(req): Json<CreateProjectReq>,
) -> (StatusCode, Json<Project>) {
    let project = Project {
        id: ProjectId::new(),
        slug: req.slug,
        name: req.name,
        repository_url: req.repository_url,
        languages: req.languages,
        retention_days: req.retention_days.unwrap_or(90),
        created_at: chrono::Utc::now(),
    };
    state
        .projects
        .write()
        .expect("lock poisoned")
        .push(project.clone());
    (StatusCode::CREATED, Json(project))
}

async fn ingest_spans(
    State(state): State<AppState>,
    Path(project_id): Path<ProjectId>,
    Json(req): Json<IngestReq>,
) -> Json<IngestionBatchReport> {
    let mut hashes = state.seen_hashes.write().expect("lock poisoned");
    let report = ingest_otlp_batch(
        project_id,
        req.environment_id,
        req.spans,
        &mut hashes,
        &state.redaction_policy,
    );
    state
        .events
        .write()
        .expect("lock poisoned")
        .extend(report.accepted.clone());
    Json(report)
}

async fn get_graph(
    State(state): State<AppState>,
    Path(project_id): Path<ProjectId>,
) -> Json<BehaviourGraph> {
    let events = state.events.read().expect("lock poisoned");
    Json(build_behaviour_graph(project_id, &events))
}

async fn get_workflows(
    State(state): State<AppState>,
    Path((project_id, environment_id)): Path<(ProjectId, EnvironmentId)>,
) -> Json<Vec<verprax_domain::DiscoveredWorkflow>> {
    let events = state.events.read().expect("lock poisoned");
    Json(discover_workflows(project_id, environment_id, &events))
}

async fn validate_contract(
    Json(req): Json<ValidateContractReq>,
) -> Json<ContractValidationReport> {
    Json(parse_and_validate_contract(&req.raw_yaml))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let cfg = brand::current();
    let bind_addr = std::env::var(brand::env_var("API_ADDR"))
        .unwrap_or_else(|_| "0.0.0.0:8080".into());

    let state = AppState {
        projects: Arc::new(RwLock::new(Vec::new())),
        events: Arc::new(RwLock::new(Vec::new())),
        seen_hashes: Arc::new(RwLock::new(HashSet::new())),
        redaction_policy: RedactionPolicy::default(),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/api/v1/projects", get(list_projects).post(create_project))
        .route("/api/v1/projects/{project_id}/ingest/otlp", post(ingest_spans))
        .route("/api/v1/projects/{project_id}/graph", get(get_graph))
        .route(
            "/api/v1/projects/{project_id}/environments/{environment_id}/workflows",
            get(get_workflows),
        )
        .route("/api/v1/contracts/validate", post(validate_contract))
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    tracing::info!("{} API listening on {}", cfg.brand.name, bind_addr);
    axum::serve(listener, app).await?;
    Ok(())
}
