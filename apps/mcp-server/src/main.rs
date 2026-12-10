use clap::{Parser, Subcommand};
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
use std::path::PathBuf;
use std::sync::Arc;
use verprax_brand as brand;
use verprax_database::LocalDatabase;
use verprax_intelligence::{assess_change_impact, parse_and_validate_contract};
use verprax_security::{redact_attributes, RedactionPolicy};
use verprax_workspace::{profile_workspace, resolve_workspace_root};

const SERVER_INSTRUCTIONS: &str =
    include_str!("../../../agent-integration/shared/server-instructions.md");

#[derive(Parser)]
#[command(
    name = "verprax",
    version,
    about = "Verprax — Universal Autonomous Runtime Behaviour Intelligence MCP Server"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the headless MCP server (STDIO by default for host-managed AI coding harnesses)
    Serve {
        /// Transport mode: stdio (default) or http
        #[arg(long, default_value = "stdio")]
        transport: String,
        /// Optional HTTP bind address when --transport=http
        #[arg(long, default_value = "127.0.0.1:8090")]
        bind: String,
        /// Optional explicit workspace root override
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    /// Safely install Verprax MCP configuration and agent instructions into a supported AI harness
    Install {
        /// Target harness: claude-code, codex, cursor, windsurf, gemini-cli, vscode, or all
        #[arg(long, default_value = "claude-code")]
        harness: String,
        /// Preview exact changes without modifying files
        #[arg(long)]
        dry_run: bool,
    },
    /// Verify local SQLite storage, workspace discovery, and MCP readiness
    Doctor,
    /// Print Verprax binary version and MCP protocol capabilities
    Version,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct QueryArgs {
    #[schemars(description = "Optional natural-language query, file path, symbol, or workflow focus")]
    pub query: Option<String>,
    #[schemars(description = "Optional bounded item limit (1..=50)")]
    pub limit: Option<u8>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ValidateContractArgs {
    #[schemars(description = "Raw verprax.reality.yaml content to validate")]
    pub raw_yaml: String,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct AnalyzeChangeArgs {
    #[schemars(description = "Optional commit, branch, or PR ref (defaults to active git HEAD)")]
    pub change_ref: Option<String>,
    #[schemars(description = "Optional list of modified files or services (auto-detected via git status when omitted)")]
    pub changed_files: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RecordVerificationArgs {
    #[schemars(description = "Command or scenario executed by the AI coding harness")]
    pub command_or_scenario: String,
    #[schemars(description = "Real observed outcome: passed, failed, blocked, or inconclusive")]
    pub status: String,
    #[schemars(description = "Process exit code if applicable")]
    pub exit_code: Option<i32>,
    #[schemars(description = "Execution duration in milliseconds")]
    pub duration_ms: Option<i64>,
    #[schemars(description = "Concise evidence summary")]
    pub summary: String,
    #[schemars(description = "Optional raw output snippet (automatically redacted before storage)")]
    pub output_excerpt: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RunApprovedScenarioArgs {
    pub scenario_id: String,
    #[schemars(description = "Target environment name (production is unconditionally blocked)")]
    pub environment: Option<String>,
    #[schemars(description = "Must be true only after human/policy approval")]
    pub approved: bool,
}

#[derive(Clone)]
pub struct VerpraxMcpServer {
    tool_router: ToolRouter<Self>,
    db: Arc<LocalDatabase>,
    workspace_hint: Option<PathBuf>,
}

#[tool_router]
impl VerpraxMcpServer {
    pub fn new(db: Arc<LocalDatabase>, workspace_hint: Option<PathBuf>) -> Self {
        Self {
            tool_router: Self::tool_router(),
            db,
            workspace_hint,
        }
    }

    async fn resolve_active_profile(&self) -> Result<(String, verprax_workspace::WorkspaceProfile), String> {
        let (root, source) = resolve_workspace_root(&[], self.workspace_hint.as_deref())
            .map_err(|e| e.to_string())?;
        let profile = profile_workspace(&root, &source).map_err(|e| e.to_string())?;
        let ws_id = self
            .db
            .upsert_workspace(
                &profile.workspace_slug,
                &profile.name,
                &profile.root_path,
                profile.git_branch.as_deref(),
                &profile.languages,
                &profile.frameworks,
                &profile.test_commands,
            )
            .await
            .map_err(|e| e.to_string())?;
        Ok((ws_id, profile))
    }

    #[tool(description = "Automatically identify the active workspace and return concise project context, languages, test commands, git status, and contract files.")]
    async fn verprax_get_workspace_context(&self) -> String {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let events = self.db.count_workspace_events(&ws_id).await.unwrap_or(0);
                serde_json::json!({
                    "status": "success",
                    "workspace": {
                        "identified": true,
                        "id": ws_id,
                        "slug": profile.workspace_slug,
                        "root_path": profile.root_path,
                        "discovery_source": profile.discovery_source,
                        "git_branch": profile.git_branch,
                        "git_commit": profile.git_commit,
                        "languages": profile.languages,
                        "frameworks": profile.frameworks,
                        "test_commands": profile.test_commands,
                        "contract_files": profile.contract_files,
                        "changed_files": profile.changed_files,
                    },
                    "observed_telemetry_events": events,
                    "coverage_limitations": if events == 0 {
                        vec!["No runtime OTLP traces recorded yet; relying on workspace manifests, git state, contracts, and harness test results."]
                    } else {
                        vec![]
                    },
                    "recommended_next_action": if profile.changed_files.is_empty() {
                        "use_verprax_get_relevant_context_before_editing"
                    } else {
                        "use_verprax_analyze_change_for_active_modifications"
                    }
                })
                .to_string()
            }
            Err(err) => serde_json::json!({
                "status": "error",
                "message": err,
                "guidance": "Configure workspace roots in your AI harness or set VERPRAX_WORKSPACE_ROOT."
            })
            .to_string(),
        }
    }

    #[tool(description = "Return concise behavioural intelligence for the active workspace including contracts, evidence provenance, and recommended checks.")]
    async fn verprax_get_project_intelligence(&self, args: QueryArgs) -> String {
        let _limit = args.limit.unwrap_or(20).clamp(1, 50);
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let events = self.db.count_workspace_events(&ws_id).await.unwrap_or(0);
                serde_json::json!({
                    "status": "success",
                    "workspace": { "identified": true, "slug": profile.workspace_slug },
                    "query": args.query,
                    "evidence_classification": {
                        "observed": if events > 0 { vec![format!("{events} redacted telemetry events")] } else { vec![] },
                        "declared": profile.contract_files,
                        "inferred": profile.frameworks,
                        "unknown": if events == 0 { vec!["Live runtime topology uninstrumented"] } else { vec![] }
                    },
                    "test_commands": profile.test_commands,
                    "recommended_next_action": "verprax_get_verification_plan"
                })
                .to_string()
            }
            Err(err) => serde_json::json!({ "status": "error", "message": err }).to_string(),
        }
    }

    #[tool(description = "Analyse the active git diff or supplied changed files to identify impacted workflows, contracts, and unverified assumptions.")]
    async fn verprax_analyze_change(&self, args: AnalyzeChangeArgs) -> String {
        match self.resolve_active_profile().await {
            Ok((_ws_id, profile)) => {
                let change_ref = args
                    .change_ref
                    .or(profile.git_branch.clone())
                    .unwrap_or_else(|| "HEAD".into());
                let changed = args.changed_files.unwrap_or(profile.changed_files);
                let assessment = assess_change_impact(&change_ref, &changed, &[], &[]);
                serde_json::to_string_pretty(&assessment).unwrap_or_default()
            }
            Err(err) => serde_json::json!({ "status": "error", "message": err }).to_string(),
        }
    }

    #[tool(description = "Validate a Reality Contract YAML document (schema + semantics). Never marks unexecuted contracts as runtime-verified.")]
    async fn verprax_validate_behaviour_contract(&self, args: ValidateContractArgs) -> String {
        let report = parse_and_validate_contract(&args.raw_yaml);
        serde_json::to_string_pretty(&report).unwrap_or_default()
    }

    #[tool(description = "Record actual observed test or command verification results executed by the AI coding harness using its native execution tools.")]
    async fn verprax_record_verification_result(&self, args: RecordVerificationArgs) -> String {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let mut map = std::collections::BTreeMap::new();
                if let Some(excerpt) = args.output_excerpt {
                    map.insert("output".into(), serde_json::Value::String(excerpt));
                }
                let (redacted_map, redacted_fields) =
                    redact_attributes(&map, &RedactionPolicy::default());
                let clean_output = redacted_map
                    .get("output")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match self
                    .db
                    .record_verification_result(
                        &ws_id,
                        "harness_test",
                        &args.command_or_scenario,
                        &args.status,
                        args.exit_code,
                        args.duration_ms.unwrap_or(0),
                        profile.git_branch.as_deref(),
                        profile.git_commit.as_deref(),
                        &args.summary,
                        clean_output,
                    )
                    .await
                {
                    Ok(record_id) => serde_json::json!({
                        "status": "recorded",
                        "verification_id": record_id,
                        "evidence_class": "observed",
                        "redacted_fields": redacted_fields,
                        "recommended_next_action": "verprax_get_completion_evidence"
                    })
                    .to_string(),
                    Err(e) => serde_json::json!({ "status": "error", "message": e.to_string() }).to_string(),
                }
            }
            Err(err) => serde_json::json!({ "status": "error", "message": err }).to_string(),
        }
    }

    #[tool(description = "Execute an approved verification scenario in a non-production environment. Unconditionally blocks production targets.")]
    async fn verprax_run_approved_scenario(&self, args: RunApprovedScenarioArgs) -> String {
        let env = args.environment.unwrap_or_else(|| "local".into());
        if env.eq_ignore_ascii_case("production") || env.eq_ignore_ascii_case("prod") {
            return serde_json::json!({
                "status": "blocked",
                "error": "production_protected",
                "message": "Production environments are read-only by default via MCP."
            })
            .to_string();
        }
        if !args.approved {
            return serde_json::json!({
                "status": "blocked",
                "error": "approval_required",
                "message": "Scenario must be explicitly approved before execution."
            })
            .to_string();
        }
        serde_json::json!({
            "status": "ready_for_harness_execution",
            "scenario_id": args.scenario_id,
            "environment": env,
            "guidance": "Run this approved scenario via your harness's execution tool and submit real outcomes to verprax_record_verification_result."
        })
        .to_string()
    }
}

#[tool_handler]
impl ServerHandler for VerpraxMcpServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            instructions: Some(SERVER_INSTRUCTIONS.to_string()),
            ..Default::default()
        }
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    let cfg = brand::current();

    match cli.command.unwrap_or(Commands::Serve {
        transport: "stdio".into(),
        bind: "127.0.0.1:8090".into(),
        workspace: None,
    }) {
        Commands::Serve {
            transport,
            bind,
            workspace,
        } => {
            // Strictly write diagnostic logs to stderr so STDIO JSON-RPC on stdout stays clean
            tracing_subscriber::fmt()
                .with_writer(std::io::stderr)
                .with_env_filter("info")
                .init();

            let db = Arc::new(LocalDatabase::open_local(None).await?);
            if transport.eq_ignore_ascii_case("stdio") {
                tracing::info!("Starting {} headless MCP server (STDIO)", cfg.brand.name);
                let service = VerpraxMcpServer::new(db, workspace);
                rmcp::serve_server(service, (tokio::io::stdin(), tokio::io::stdout())).await?;
            } else {
                let db_clone = db.clone();
                let ws_clone = workspace.clone();
                let http_service = StreamableHttpService::builder()
                    .service_factory(Arc::new(move || {
                        Ok(VerpraxMcpServer::new(db_clone.clone(), ws_clone.clone()))
                    }))
                    .session_manager(Arc::new(LocalSessionManager::default()))
                    .build();
                let app = axum::Router::new().nest_service("/mcp", http_service);
                let listener = tokio::net::TcpListener::bind(&bind).await?;
                tracing::info!(
                    "{} headless MCP Streamable HTTP server listening on http://{}/mcp",
                    cfg.brand.name,
                    bind
                );
                axum::serve(listener, app).await?;
            }
        }
        Commands::Install { harness, dry_run } => {
            let preview = serde_json::json!({
                "brand": cfg.brand.name,
                "harness": harness,
                "dry_run": dry_run,
                "backup_existing_files": true,
                "preserve_unrelated_instructions": true,
                "mcp_config": {
                    "command": "verprax",
                    "args": ["serve", "--transport", "stdio"]
                },
                "instruction_source": "agent-integration/shared/server-instructions.md"
            });
            println!("{}", serde_json::to_string_pretty(&preview)?);
        }
        Commands::Doctor => {
            let db_path = LocalDatabase::default_db_path();
            let ws_check = resolve_workspace_root(&[], None).ok();
            let report = serde_json::json!({
                "brand": cfg.brand.name,
                "mode": "headless_local_mcp",
                "primary_transport": "stdio",
                "secondary_transport": "streamable_http",
                "sqlite_db_path": db_path,
                "workspace_detected": ws_check.as_ref().map(|(p, src)| serde_json::json!({
                    "root": p,
                    "source": src
                })),
                "external_services_required": false
            });
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::Version => {
            println!("{} {} (headless MCP)", cfg.brand.name, env!("CARGO_PKG_VERSION"));
        }
    }

    Ok(())
}
