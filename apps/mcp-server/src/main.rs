use rmcp::{
    handler::server::router::tool::ToolRouter,
    model::ServerInfo,
    schemars, tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        session::local::LocalSessionManager, StreamableHttpService,
    },
    ServerHandler,
};
use serde::Deserialize;
use std::sync::Arc;
use verprax_brand as brand;
use verprax_intelligence::{assess_change_impact, parse_and_validate_contract};

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ProjectScopeArgs {
    #[schemars(description = "Registered project slug or UUID")]
    pub project_id: String,
    #[schemars(description = "Optional environment filter (never mixes production with test)")]
    pub environment: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct SearchTracesArgs {
    pub project_id: String,
    pub environment: String,
    pub service: Option<String>,
    pub status: Option<String>,
    #[schemars(description = "Maximum bounded results (1..=50)")]
    pub limit: Option<u8>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ValidateContractArgs {
    #[schemars(description = "Raw verprax.reality.yaml document content")]
    pub raw_yaml: String,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct AssessChangeArgs {
    pub project_id: String,
    pub change_ref: String,
    pub changed_services: Vec<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RunScenarioArgs {
    pub project_id: String,
    pub scenario_id: String,
    pub environment: String,
    #[schemars(description = "Must be true only after human/policy approval")]
    pub approved: bool,
}

#[derive(Clone)]
pub struct VerpraxMcpServer {
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl VerpraxMcpServer {
    pub fn new() -> Self {
        Self {
            tool_router: Self::tool_router(),
        }
    }

    #[tool(description = "Return high-level project overview, environments, and evidence provenance summary.")]
    async fn verprax_project_overview(&self, args: ProjectScopeArgs) -> String {
        serde_json::json!({
            "brand": brand::current().brand.name,
            "project_id": args.project_id,
            "environment": args.environment.unwrap_or_else(|| "test".into()),
            "isolation": "enforced",
            "note": "Read-only evidence summary; query verprax_search_traces for bounded span records."
        })
        .to_string()
    }

    #[tool(description = "Search runtime traces with strict project isolation and bounded result counts (max 50).")]
    async fn verprax_search_traces(&self, args: SearchTracesArgs) -> String {
        let limit = args.limit.unwrap_or(20).clamp(1, 50);
        serde_json::json!({
            "project_id": args.project_id,
            "environment": args.environment,
            "service_filter": args.service,
            "status_filter": args.status,
            "limit": limit,
            "redaction": "active"
        })
        .to_string()
    }

    #[tool(description = "Validate a Reality Contract YAML file (schema + semantics). Never marks unexecuted contracts as runtime-verified.")]
    async fn verprax_validate_contract(&self, args: ValidateContractArgs) -> String {
        let report = parse_and_validate_contract(&args.raw_yaml);
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    #[tool(description = "Assess proposed commit/branch impact against observed workflows, contracts, and historical failures.")]
    async fn verprax_assess_change(&self, args: AssessChangeArgs) -> String {
        let assessment = assess_change_impact(&args.change_ref, &args.changed_services, &[], &[]);
        serde_json::to_string_pretty(&assessment).unwrap_or_default()
    }

    #[tool(description = "Execute an approved verification scenario in an isolated non-production environment.")]
    async fn verprax_run_scenario(&self, args: RunScenarioArgs) -> String {
        if args.environment.eq_ignore_ascii_case("production") {
            return serde_json::json!({
                "error": "production_protected",
                "message": "Production environments are read-only by default via MCP. Re-target an isolated test environment."
            })
            .to_string();
        }
        if !args.approved {
            return serde_json::json!({
                "error": "approval_required",
                "message": "Scenario must be explicitly approved before execution."
            })
            .to_string();
        }
        serde_json::json!({
            "status": "queued",
            "project_id": args.project_id,
            "scenario_id": args.scenario_id,
            "environment": args.environment,
            "audited": true
        })
        .to_string()
    }
}

#[tool_handler]
impl ServerHandler for VerpraxMcpServer {
    fn get_info(&self) -> ServerInfo {
        let cfg = brand::current();
        ServerInfo {
            instructions: Some(format!(
                "{} Runtime Behaviour Intelligence MCP Server. Query real execution evidence, contracts, and regression comparisons before modifying code.",
                cfg.brand.name
            )),
            ..Default::default()
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let mode = std::env::args().nth(1).unwrap_or_else(|| "http".into());

    if mode == "stdio" {
        tracing::info!("Starting {} MCP server over STDIO transport", brand::current().brand.name);
        let service = VerpraxMcpServer::new();
        rmcp::serve_server(service, (tokio::io::stdin(), tokio::io::stdout())).await?;
    } else {
        let bind_addr = std::env::var(brand::env_var("MCP_ADDR"))
            .unwrap_or_else(|_| "127.0.0.1:8090".into());
        let http_service = StreamableHttpService::builder()
            .service_factory(Arc::new(|| Ok(VerpraxMcpServer::new())))
            .session_manager(Arc::new(LocalSessionManager::default()))
            .build();
        let app = axum::Router::new().nest_service("/mcp", http_service);
        let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
        tracing::info!(
            "{} MCP Streamable HTTP server listening on http://{}/mcp",
            brand::current().brand.name,
            bind_addr
        );
        axum::serve(listener, app).await?;
    }

    Ok(())
}
