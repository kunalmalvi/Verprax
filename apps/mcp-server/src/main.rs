use axum::extract::DefaultBodyLimit;
use chrono::Utc;
use clap::{Parser, Subcommand};
use rmcp::{
    RoleServer, ServerHandler,
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{
        CallToolResult, ContentBlock, ErrorData as McpError, GetPromptRequestParams,
        GetPromptResponse, GetPromptResult, Implementation, ListPromptsResult, ListResourcesResult,
        PaginatedRequestParams, Prompt, PromptArgument, PromptMessage, ReadResourceRequestParams,
        ReadResourceResponse, ReadResourceResult, Resource, ResourceContents, Role,
        ServerCapabilities, ServerConfig,
    },
    schemars,
    service::RequestContext,
    tool, tool_handler, tool_router,
    transport::streamable_http_server::{
        StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
    },
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;
use uuid::Uuid;
use verprax_database::{LocalDatabase, StoredContract, StoredScenario};
use verprax_domain::{
    BehaviourMemoryEntry, EnvironmentId, EventStatus, EvidenceClass, ProjectId,
    UntrustedEvidenceEnvelope, VerificationRecord,
};
use verprax_installation::{HarnessTarget, install_harness, uninstall_harness};
use verprax_intelligence::{
    assess_change_impact, build_behaviour_graph, compare_behaviour, compute_change_risk,
    correlate_failure_evidence, discover_workflows, generate_deterministic_scenarios,
    parse_and_validate_contract, prepare_scenario_for_harness, query_project_intelligence,
    rank_root_cause_hypotheses,
};
use verprax_security::{RedactionPolicy, redact_attributes, validate_replay_target_url};
use verprax_telemetry::{OtlpReceiverState, ensure_loopback_bind, otlp_receiver_router};
use verprax_workspace::{
    WorkspaceProfile, find_relevant_workspace_files, find_reverse_importers, git_diff_stat,
    hash_workspace_artifact, infer_targeted_test_commands, profile_workspace,
    read_safe_workspace_file, resolve_workspace_root, search_workspace_symbols_and_content,
};

const SERVER_INSTRUCTIONS: &str =
    include_str!("../../../agent-integration/shared/server-instructions.md");

const AUTHORITATIVE_TOOL_COUNT: usize = 31;
const SERVER_NAME: &str = "verprax-mcp-server";
const REPOSITORY_URL: &str = "https://github.com/kunalmalvi/Verprax";

#[derive(Parser)]
#[command(
    name = "verprax",
    version,
    about = "Verprax — Autonomous Runtime Intelligence MCP Server for AI Coding Agents"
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
        /// Loopback HTTP bind address when --transport=http
        #[arg(long, default_value = "127.0.0.1:8090")]
        bind: String,
        /// Explicit workspace root override
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Optional loopback-only OTLP/HTTP JSON receiver bind address (e.g., 127.0.0.1:4318)
        #[arg(long)]
        otlp_bind: Option<String>,
        /// Allow binding HTTP/OTLP to non-loopback interfaces (disabled by default for safety)
        #[arg(long, default_value_t = false)]
        allow_non_loopback: bool,
    },
    /// Safely install Verprax MCP configuration and agent instructions into a supported AI harness
    Install {
        /// Target harness: claude-code, codex, cursor, windsurf, gemini-cli, vscode, generic
        #[arg(long, default_value = "claude-code")]
        harness: String,
        /// Target repository workspace path (defaults to current workspace)
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Preview exact file actions without modifying disk
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    /// Safely remove Verprax-owned configuration entries and marked instructions while preserving user content
    Uninstall {
        /// Target harness: claude-code, codex, cursor, windsurf, gemini-cli, vscode, generic
        #[arg(long, default_value = "claude-code")]
        harness: String,
        /// Target repository workspace path (defaults to current workspace)
        #[arg(long)]
        workspace: Option<PathBuf>,
        /// Preview removal without modifying disk
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    /// Run operational diagnostics on local SQLite storage, migrations, workspace discovery, and MCP readiness
    Doctor {
        /// Optional workspace path to check
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    /// Create a consistent WAL-safe SQLite backup snapshot via VACUUM INTO
    Backup {
        /// Destination file path (refuses to overwrite existing files)
        #[arg(long)]
        output: PathBuf,
    },
    /// Prune expired raw telemetry events while preserving contracts and derived behaviour memory
    Prune {
        /// Retention window in days
        #[arg(long, default_value_t = 30)]
        retention_days: i64,
        /// Optional workspace path override
        #[arg(long)]
        workspace: Option<PathBuf>,
    },
    /// Print Verprax binary version and MCP capability summary
    Version,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct QueryArgs {
    #[schemars(description = "Optional natural-language query, file, symbol, or workflow focus")]
    pub query: Option<String>,
    #[schemars(description = "Bounded result limit (1..=50)")]
    pub limit: Option<u8>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct RelevantContextArgs {
    #[schemars(description = "Optional feature, symbol, or task query")]
    pub query: Option<String>,
    #[schemars(description = "Optional workspace-relative non-secret file path to inspect")]
    pub file_path: Option<String>,
    #[schemars(description = "Bounded result limit (1..=50)")]
    pub limit: Option<u8>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct WorkflowLookupArgs {
    #[schemars(description = "Workflow name, service, or ID substring")]
    pub workflow: Option<String>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ServiceFilterArgs {
    #[schemars(description = "Optional service name filter")]
    pub service: Option<String>,
    #[schemars(description = "Bounded edge limit (1..=50)")]
    pub limit: Option<u8>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct EvidenceSearchArgs {
    #[schemars(description = "Optional search term matching service, operation, or summary")]
    pub query: Option<String>,
    #[schemars(description = "Optional status filter: success, error, passed, failed")]
    pub status: Option<String>,
    #[schemars(description = "Bounded result limit (1..=50)")]
    pub limit: Option<u8>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct TraceDetailsArgs {
    #[schemars(description = "Observed OpenTelemetry trace ID")]
    pub trace_id: String,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct AnalyzeChangeArgs {
    #[schemars(
        description = "Optional branch, commit, or PR reference (defaults to active git branch)"
    )]
    pub change_ref: Option<String>,
    #[schemars(
        description = "Optional modified files (auto-detected via git status when omitted)"
    )]
    pub changed_files: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ContractLookupArgs {
    #[schemars(description = "Contract key, name, or filename")]
    pub contract: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ValidateContractArgs {
    #[schemars(description = "Raw verprax.reality.yaml document to validate")]
    pub raw_yaml: String,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct ScenarioLookupArgs {
    #[schemars(description = "Optional scenario ID")]
    pub scenario_id: Option<String>,
    #[schemars(description = "Bounded result limit (1..=50)")]
    pub limit: Option<u8>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct ValidateScenarioArgs {
    #[schemars(description = "Target HTTP URL to validate against SSRF and allowlist rules")]
    pub target_url: String,
    #[schemars(description = "Target environment name (production is blocked by default)")]
    pub environment: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct PrepareScenarioArgs {
    #[schemars(description = "Scenario ID or title to prepare for native harness execution")]
    pub scenario_id: String,
    #[schemars(description = "Target environment name (production is unconditionally blocked)")]
    pub environment: Option<String>,
}

#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
pub struct FailureReproductionArgs {
    #[schemars(description = "Optional failing trace ID")]
    pub trace_id: Option<String>,
    #[schemars(description = "Optional symptom or error message")]
    pub query: Option<String>,
}

#[derive(Debug, Deserialize, schemars::JsonSchema)]
pub struct RecordVerificationArgs {
    #[schemars(description = "Exact command or scenario executed by the AI coding harness")]
    pub command_or_scenario: String,
    #[schemars(description = "Real outcome: passed, failed, blocked, or inconclusive")]
    pub status: String,
    #[schemars(description = "Process exit code")]
    pub exit_code: Option<i32>,
    #[schemars(description = "Execution duration in milliseconds")]
    pub duration_ms: Option<i64>,
    #[schemars(description = "Test framework used (e.g., cargo-test, pytest, vitest, node:test)")]
    pub test_framework: Option<String>,
    #[schemars(description = "Concise factual summary of what passed or failed")]
    pub summary: String,
    #[schemars(description = "Optional output excerpt (automatically redacted before storage)")]
    pub output_excerpt: Option<String>,
    #[schemars(description = "Optional list of workspace files verified by this run")]
    pub affected_files: Option<Vec<String>>,
    #[schemars(description = "Optional captured test artifact paths (e.g., JUnit XML)")]
    pub artifact_refs: Option<Vec<String>>,
    #[schemars(
        description = "Optional SHA-256 digest of captured test artifact for artifact_correlated provenance"
    )]
    pub artifact_sha256: Option<String>,
}

#[derive(Clone)]
pub struct VerpraxMcpServer {
    tool_router: ToolRouter<Self>,
    db: Arc<LocalDatabase>,
    workspace_hint: Option<PathBuf>,
}

fn json_ok(value: serde_json::Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into());
    CallToolResult::success(vec![ContentBlock::text(text)])
}

fn json_err(value: serde_json::Value) -> CallToolResult {
    let text = serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".into());
    CallToolResult::error(vec![ContentBlock::text(text)])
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

    async fn resolve_active_profile(&self) -> Result<(String, WorkspaceProfile), String> {
        let (root, source) = resolve_workspace_root(self.workspace_hint.as_deref(), None, &[])
            .map_err(|e| e.to_string())?;
        let profile = profile_workspace(&root, &source).map_err(|e| e.to_string())?;
        let ws_id = self
            .db
            .upsert_workspace(
                &profile.workspace_id,
                &profile.workspace_slug,
                &profile.name,
                &profile.root_path,
                profile.git_root.as_deref(),
                profile.git_branch.as_deref(),
                &profile.languages,
                &profile.frameworks,
                &profile.monorepo_packages,
                &profile.test_commands,
            )
            .await
            .map_err(|e| e.to_string())?;

        // Auto-index discovered local Reality Contracts as Declared (never runtime_verified)
        for rel in &profile.contract_files {
            if let Ok(raw_yaml) = read_safe_workspace_file(&root, Path::new(rel)) {
                let report = parse_and_validate_contract(&raw_yaml);
                let (key, name, version, services) = match &report.parsed {
                    Some(doc) => (
                        doc.contract.id.clone(),
                        doc.contract.name.clone(),
                        doc.contract.version as i64,
                        doc.scope.services.clone(),
                    ),
                    None => (rel.clone(), rel.clone(), 1, vec![]),
                };
                let cid = format!(
                    "ctr-{}",
                    &hex::encode(Sha256::digest(
                        format!("{ws_id}:{key}:{version}").as_bytes()
                    ))[..12]
                );
                let _ = self
                    .db
                    .upsert_contract(&StoredContract {
                        id: cid,
                        workspace_id: ws_id.clone(),
                        contract_key: key,
                        name,
                        version,
                        source_path: Some(rel.clone()),
                        raw_yaml,
                        schema_valid: report.schema_valid,
                        runtime_verified: false,
                        errors: report.errors,
                        warnings: report.warnings,
                        mapped_services: services,
                        updated_at: Utc::now().to_rfc3339(),
                    })
                    .await;
            }
        }

        Ok((ws_id, profile))
    }

    // ─── A. PROJECT CONTEXT (3 tools) ───────────────────────────────────────

    #[tool(
        description = "Automatically discover the active workspace and return canonical root, git status, languages, frameworks, monorepo packages, test commands, and Reality Contracts."
    )]
    async fn verprax_get_workspace_context(&self) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let events = self.db.count_workspace_events(&ws_id).await.unwrap_or(0);
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 5)
                    .await
                    .unwrap_or_default();
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": {
                        "identified": true,
                        "id": ws_id,
                        "slug": profile.workspace_slug,
                        "root_path": profile.root_path,
                        "git_root": profile.git_root,
                        "discovery_source": profile.discovery_source,
                        "git_branch": profile.git_branch,
                        "git_commit": profile.git_commit,
                        "languages": profile.languages,
                        "frameworks": profile.frameworks,
                        "monorepo_packages": profile.monorepo_packages,
                        "test_commands": profile.test_commands,
                        "contract_files": profile.contract_files,
                        "changed_files": profile.changed_files,
                        "otel_detected": profile.otel_detected
                    },
                    "evidence_counts": {
                        "runtime_observed_spans": events,
                        "contracts_indexed": contracts.len(),
                        "verification_records": verifications.len()
                    },
                    "limitations": if events == 0 {
                        vec!["No live runtime OTLP traces recorded yet; context reflects repository manifests, git state, contracts, and recorded verifications."]
                    } else { vec![] },
                    "next_recommended_action": if profile.changed_files.is_empty() {
                        "verprax_get_project_intelligence"
                    } else {
                        "verprax_analyze_change"
                    }
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Search and rank real project intelligence across workflows, persistent behaviour memory, Reality Contracts, verifications, and non-secret workspace files using query and bounded limit."
    )]
    async fn verprax_get_project_intelligence(
        &self,
        Parameters(args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(20).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let events = self.db.list_events(&ws_id, 300).await.unwrap_or_default();
                let workflows =
                    discover_workflows(ProjectId(Uuid::nil()), EnvironmentId(Uuid::nil()), &events);
                let memory = self
                    .db
                    .search_behaviour_memory(&ws_id, args.query.as_deref(), limit as i64)
                    .await
                    .unwrap_or_default();
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, limit as i64)
                    .await
                    .unwrap_or_default();
                let matching_files = find_relevant_workspace_files(
                    Path::new(&profile.root_path),
                    args.query.as_deref().unwrap_or(""),
                    limit,
                );
                let contract_tuples: Vec<(String, String, bool, bool)> = contracts
                    .iter()
                    .map(|c| {
                        (
                            c.contract_key.clone(),
                            c.name.clone(),
                            c.schema_valid,
                            c.runtime_verified,
                        )
                    })
                    .collect();

                let ranked = query_project_intelligence(
                    args.query.as_deref(),
                    limit,
                    &workflows,
                    &memory,
                    &contract_tuples,
                    &verifications,
                    &matching_files,
                );

                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": { "identified": true, "id": ws_id, "slug": profile.workspace_slug },
                    "query": args.query,
                    "limit_applied": limit,
                    "result_count": ranked.len(),
                    "results": UntrustedEvidenceEnvelope::wrap(
                        if events.is_empty() { EvidenceClass::Inferred } else { EvidenceClass::RuntimeObserved },
                        ranked
                    ),
                    "limitations": if events.is_empty() {
                        vec!["Runtime telemetry is unobserved; results draw from manifests, contracts, memory, and verification records."]
                    } else { vec![] },
                    "next_recommended_action": "verprax_get_verification_plan"
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Retrieve non-secret files, workflows, contracts, and failures relevant to a query or workspace-relative file path. Blocks path traversal and secret files."
    )]
    async fn verprax_get_relevant_context(
        &self,
        Parameters(args): Parameters<RelevantContextArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(15).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let root = Path::new(&profile.root_path);
                let inspected_file = if let Some(ref fp) = args.file_path {
                    match read_safe_workspace_file(root, Path::new(fp)) {
                        Ok(content) => Some(serde_json::json!({
                            "path": fp,
                            "bytes": content.len(),
                            "line_count": content.lines().count(),
                            "evidence_class": EvidenceClass::Inferred.as_str()
                        })),
                        Err(e) => {
                            return json_err(serde_json::json!({
                                "status": "blocked",
                                "error": e.to_string()
                            }));
                        }
                    }
                } else {
                    None
                };

                let q = args
                    .query
                    .as_deref()
                    .or(args.file_path.as_deref())
                    .unwrap_or("");
                let files = find_relevant_workspace_files(root, q, limit);
                let code_hits = search_workspace_symbols_and_content(root, q, limit.min(12));
                let memory = self
                    .db
                    .search_behaviour_memory(&ws_id, Some(q), limit as i64)
                    .await
                    .unwrap_or_default();
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();

                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": { "identified": true, "id": ws_id, "slug": profile.workspace_slug },
                    "inspected_file": inspected_file,
                    "matching_files": UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, files),
                    "code_hits": UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, code_hits),
                    "behaviour_memory": UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, memory),
                    "contracts": contracts.iter().map(|c| serde_json::json!({
                        "key": c.contract_key, "name": c.name, "schema_valid": c.schema_valid, "runtime_verified": c.runtime_verified
                    })).collect::<Vec<_>>()
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    // ─── B. BEHAVIOUR INTELLIGENCE (4 tools) ────────────────────────────────

    #[tool(
        description = "Discover observed execution workflows and build a typed behaviour graph with explicit provenance from persisted traces."
    )]
    async fn verprax_discover_behaviour(
        &self,
        Parameters(args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(20).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let events = self.db.list_events(&ws_id, 500).await.unwrap_or_default();
                let workflows =
                    discover_workflows(ProjectId(Uuid::nil()), EnvironmentId(Uuid::nil()), &events);
                let graph = build_behaviour_graph(ProjectId(Uuid::nil()), &events);
                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": { "identified": true, "id": ws_id, "slug": profile.workspace_slug },
                    "evidence_class": if events.is_empty() { EvidenceClass::Unknown.as_str() } else { EvidenceClass::RuntimeObserved.as_str() },
                    "workflows": workflows.into_iter().take(limit).collect::<Vec<_>>(),
                    "graph_summary": { "nodes": graph.nodes.len(), "edges": graph.edges.len() }
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Return detailed steps, services, latency, error rate, and trace references for a specific observed workflow."
    )]
    async fn verprax_get_workflow(
        &self,
        Parameters(args): Parameters<WorkflowLookupArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let events = self.db.list_events(&ws_id, 500).await.unwrap_or_default();
                let workflows =
                    discover_workflows(ProjectId(Uuid::nil()), EnvironmentId(Uuid::nil()), &events);
                let needle = args.workflow.unwrap_or_default().to_ascii_lowercase();
                let found = workflows
                    .into_iter()
                    .find(|w| needle.is_empty() || w.name.to_ascii_lowercase().contains(&needle));
                match found {
                    Some(wf) => json_ok(serde_json::json!({ "status": "success", "workflow": wf })),
                    None => json_ok(serde_json::json!({
                        "status": "not_found",
                        "evidence_class": EvidenceClass::Unknown.as_str(),
                        "message": "No observed runtime workflows match the requested filter."
                    })),
                }
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Identify observed service and operation dependency edges (CALLS, PART_OF) and inferred workspace frameworks."
    )]
    async fn verprax_get_system_dependencies(
        &self,
        Parameters(args): Parameters<ServiceFilterArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(25).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let events = self.db.list_events(&ws_id, 500).await.unwrap_or_default();
                let graph = build_behaviour_graph(ProjectId(Uuid::nil()), &events);
                let svc = args.service.unwrap_or_default().to_ascii_lowercase();
                let edges: Vec<_> = graph
                    .edges
                    .into_iter()
                    .filter(|e| {
                        svc.is_empty()
                            || e.source.to_ascii_lowercase().contains(&svc)
                            || e.target.to_ascii_lowercase().contains(&svc)
                    })
                    .take(limit)
                    .collect();
                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": { "identified": true, "id": ws_id },
                    "observed_edges": edges,
                    "inferred_frameworks": profile.frameworks,
                    "monorepo_packages": profile.monorepo_packages
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Search persistent local behavioural memory (past failures, regressions, workflows, edge cases) scoped to the active workspace."
    )]
    async fn verprax_search_behaviour_memory(
        &self,
        Parameters(args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(20).clamp(1, 50) as i64;
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let entries = self
                    .db
                    .search_behaviour_memory(&ws_id, args.query.as_deref(), limit)
                    .await
                    .unwrap_or_default();
                json_ok(serde_json::json!({
                    "status": "success",
                    "count": entries.len(),
                    "memory": UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, entries)
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    // ─── C. RUNTIME EVIDENCE (4 tools) ──────────────────────────────────────

    #[tool(
        description = "Search redacted runtime spans and recorded verification runs for the active workspace."
    )]
    async fn verprax_search_runtime_evidence(
        &self,
        Parameters(args): Parameters<EvidenceSearchArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(20).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let events = self.db.list_events(&ws_id, 300).await.unwrap_or_default();
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 50)
                    .await
                    .unwrap_or_default();
                let q = args.query.unwrap_or_default().to_ascii_lowercase();
                let st = args.status.unwrap_or_default().to_ascii_lowercase();

                let matched_spans: Vec<_> = events
                    .into_iter()
                    .filter(|e| st.is_empty() || e.status.as_str() == st)
                    .filter(|e| {
                        q.is_empty()
                            || e.service_name.to_ascii_lowercase().contains(&q)
                            || e.operation_name.to_ascii_lowercase().contains(&q)
                            || e.trace_id.to_ascii_lowercase().contains(&q)
                    })
                    .take(limit)
                    .collect();

                let matched_ver: Vec<_> = verifications
                    .into_iter()
                    .filter(|v| st.is_empty() || v.status.eq_ignore_ascii_case(&st))
                    .filter(|v| {
                        q.is_empty()
                            || v.command_or_scenario.to_ascii_lowercase().contains(&q)
                            || v.summary.to_ascii_lowercase().contains(&q)
                    })
                    .take(limit)
                    .collect();

                json_ok(serde_json::json!({
                    "status": "success",
                    "runtime_spans": UntrustedEvidenceEnvelope::wrap(EvidenceClass::RuntimeObserved, matched_spans),
                    "verification_runs": UntrustedEvidenceEnvelope::wrap(EvidenceClass::HarnessReported, matched_ver)
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(description = "Retrieve full redacted span timeline for a specific observed trace ID.")]
    async fn verprax_get_trace_details(
        &self,
        Parameters(args): Parameters<TraceDetailsArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let spans = self
                    .db
                    .get_trace_events(&ws_id, &args.trace_id)
                    .await
                    .unwrap_or_default();
                json_ok(serde_json::json!({
                    "status": if spans.is_empty() { "not_found" } else { "success" },
                    "trace_id": args.trace_id,
                    "span_count": spans.len(),
                    "spans": UntrustedEvidenceEnvelope::wrap(EvidenceClass::RuntimeObserved, spans)
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Find historical runtime error spans and failed verification runs matching a query, service, or symptom."
    )]
    async fn verprax_find_related_failures(
        &self,
        Parameters(args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(15).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let events = self.db.list_events(&ws_id, 300).await.unwrap_or_default();
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 50)
                    .await
                    .unwrap_or_default();
                let (err_events, failed_ver) = correlate_failure_evidence(
                    args.query.as_deref().unwrap_or(""),
                    &events,
                    &verifications,
                );
                json_ok(serde_json::json!({
                    "status": "success",
                    "runtime_errors": UntrustedEvidenceEnvelope::wrap(
                        EvidenceClass::RuntimeObserved,
                        err_events.into_iter().take(limit).cloned().collect::<Vec<_>>()
                    ),
                    "failed_verifications": UntrustedEvidenceEnvelope::wrap(
                        EvidenceClass::HarnessReported,
                        failed_ver.into_iter().take(limit).cloned().collect::<Vec<_>>()
                    )
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Check whether OpenTelemetry instrumentation, runtime traces, contracts, and test evidence exist for the active workspace."
    )]
    async fn verprax_get_instrumentation_status(&self) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let event_count = self.db.count_workspace_events(&ws_id).await.unwrap_or(0);
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 20)
                    .await
                    .unwrap_or_default();
                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace_id": ws_id,
                    "otel_sdk_detected_in_manifests": profile.otel_detected,
                    "runtime_observed_spans": event_count,
                    "contracts_indexed": contracts.len(),
                    "verification_records": verifications.len(),
                    "otlp_ingestion_hint": "Launch with `verprax serve --otlp-bind 127.0.0.1:4318` and point OTEL_EXPORTER_OTLP_TRACES_ENDPOINT=http://127.0.0.1:4318/v1/traces."
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    // ─── D. CODE MODIFICATIONS (4 tools) ────────────────────────────────────

    #[tool(
        description = "Analyze active git modifications (or supplied changed files) against persisted workflows, Reality Contracts, and historical failures."
    )]
    async fn verprax_analyze_change(
        &self,
        Parameters(args): Parameters<AnalyzeChangeArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let change_ref = args
                    .change_ref
                    .or(profile.git_branch.clone())
                    .unwrap_or_else(|| "HEAD".into());
                let changed = args
                    .changed_files
                    .unwrap_or_else(|| profile.changed_files.clone());
                let events = self.db.list_events(&ws_id, 500).await.unwrap_or_default();
                let workflows =
                    discover_workflows(ProjectId(Uuid::nil()), EnvironmentId(Uuid::nil()), &events);
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                let contract_pairs: Vec<(String, Vec<String>)> = contracts
                    .iter()
                    .map(|c| (c.contract_key.clone(), c.mapped_services.clone()))
                    .collect();
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 30)
                    .await
                    .unwrap_or_default();
                let root = Path::new(&profile.root_path);
                let diff_stat = git_diff_stat(root);
                let blast_radius_files = find_reverse_importers(root, &changed, 20);
                let targeted_test_commands =
                    infer_targeted_test_commands(root, &changed, &profile.test_commands);

                let assessment = assess_change_impact(
                    &change_ref,
                    &changed,
                    &workflows,
                    &contract_pairs,
                    &verifications,
                );
                let unverified_contracts_count =
                    contracts.iter().filter(|c| !c.runtime_verified).count();
                let risk_assessment = compute_change_risk(
                    &changed,
                    &blast_radius_files,
                    assessment.affected_workflows.len(),
                    assessment.historical_failures.len(),
                    unverified_contracts_count,
                );
                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": { "identified": true, "id": ws_id, "slug": profile.workspace_slug },
                    "git_diff_stat": diff_stat,
                    "blast_radius_files": blast_radius_files,
                    "risk_assessment": risk_assessment,
                    "targeted_test_commands": targeted_test_commands,
                    "assessment": assessment,
                    "next_recommended_action": "verprax_get_verification_plan"
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Identify workflows, Reality Contracts, and services potentially affected by active or supplied modifications."
    )]
    async fn verprax_get_affected_behaviours(
        &self,
        args: Parameters<AnalyzeChangeArgs>,
    ) -> CallToolResult {
        self.verprax_analyze_change(args).await
    }

    #[tool(
        description = "Generate a targeted verification plan with native harness test commands, prior failures to retest, and unverified Reality Contracts."
    )]
    async fn verprax_get_verification_plan(
        &self,
        Parameters(_args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 20)
                    .await
                    .unwrap_or_default();
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                let failed: Vec<_> = verifications
                    .iter()
                    .filter(|v| v.status == "failed")
                    .take(5)
                    .collect();
                let unverified_contracts: Vec<_> = contracts
                    .iter()
                    .filter(|c| !c.runtime_verified)
                    .map(|c| serde_json::json!({ "key": c.contract_key, "name": c.name }))
                    .collect();
                let targeted_commands = infer_targeted_test_commands(
                    Path::new(&profile.root_path),
                    &profile.changed_files,
                    &profile.test_commands,
                );
                let recommended_commands = if targeted_commands.is_empty() {
                    vec![
                        "Run relevant unit/integration tests via your native harness shell tool"
                            .to_string(),
                    ]
                } else {
                    targeted_commands
                };
                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": { "identified": true, "id": ws_id, "changed_files": profile.changed_files },
                    "preferred_execution_mode": "native_harness_tools",
                    "targeted_for_changed_files": !profile.changed_files.is_empty(),
                    "recommended_commands": recommended_commands,
                    "historical_failures_to_retest": failed,
                    "unverified_contracts": unverified_contracts,
                    "post_execution_instruction": "After running tests via your harness tools, submit actual exit code, output summary, and any workspace artifact paths (or SHA-256) to verprax_record_verification_result."
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(description = "Retrieve stored regression scenarios relevant to the active workspace.")]
    async fn verprax_find_regression_scenarios(
        &self,
        Parameters(args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(20).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let q = args.query.unwrap_or_default().to_ascii_lowercase();
                let scenarios: Vec<_> = self
                    .db
                    .list_scenarios(&ws_id)
                    .await
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|s| {
                        q.is_empty()
                            || s.title.to_ascii_lowercase().contains(&q)
                            || s.source_workflow.to_ascii_lowercase().contains(&q)
                            || s.category.to_ascii_lowercase().contains(&q)
                    })
                    .take(limit)
                    .collect();
                json_ok(serde_json::json!({ "status": "success", "scenarios": scenarios }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    // ─── E. BEHAVIOUR CONTRACTS (4 tools) ───────────────────────────────────

    #[tool(
        description = "List Reality Contracts (verprax.reality.yaml) indexed for the active workspace with schema vs runtime verification status."
    )]
    async fn verprax_list_behaviour_contracts(&self) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                json_ok(serde_json::json!({
                    "status": "success",
                    "count": contracts.len(),
                    "contracts": contracts.into_iter().map(|c| serde_json::json!({
                        "id": c.id,
                        "key": c.contract_key,
                        "name": c.name,
                        "version": c.version,
                        "source_path": c.source_path,
                        "schema_valid": c.schema_valid,
                        "runtime_verified": c.runtime_verified,
                        "errors": c.errors,
                        "warnings": c.warnings
                    })).collect::<Vec<_>>()
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(description = "Read a specific Reality Contract YAML document and validation metadata.")]
    async fn verprax_get_behaviour_contract(
        &self,
        Parameters(args): Parameters<ContractLookupArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                let q = args.contract.unwrap_or_default().to_ascii_lowercase();
                let found = contracts.into_iter().find(|c| {
                    q.is_empty()
                        || c.contract_key.to_ascii_lowercase().contains(&q)
                        || c.name.to_ascii_lowercase().contains(&q)
                        || c.source_path
                            .as_deref()
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .contains(&q)
                });
                match found {
                    Some(c) => json_ok(serde_json::json!({
                        "status": "success",
                        "contract": UntrustedEvidenceEnvelope::wrap(EvidenceClass::Declared, c)
                    })),
                    None => json_ok(
                        serde_json::json!({ "status": "not_found", "message": "No matching Reality Contract found." }),
                    ),
                }
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Validate a Reality Contract YAML document (schema + semantics). Never marks unexecuted contracts as runtime_verified."
    )]
    async fn verprax_validate_behaviour_contract(
        &self,
        Parameters(args): Parameters<ValidateContractArgs>,
    ) -> CallToolResult {
        let report = parse_and_validate_contract(&args.raw_yaml);
        json_ok(serde_json::to_value(&report).unwrap_or_default())
    }

    #[tool(
        description = "Draft a candidate Reality Contract YAML template from active workspace context (marked as declared draft; requires human review)."
    )]
    async fn verprax_propose_behaviour_contract(
        &self,
        Parameters(args): Parameters<WorkflowLookupArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((_ws_id, profile)) => {
                let wf = args
                    .workflow
                    .unwrap_or_else(|| format!("{}-core-flow", profile.workspace_slug));
                let yaml = format!(
                    "schema_version: \"1.0\"\ncontract:\n  id: \"{wf}\"\n  name: \"Candidate contract for {wf}\"\n  version: 1\nscope:\n  services: [\"{}\"]\n  environments: [\"local\", \"testing\"]\nrequirements:\n  - id: \"req-1\"\n    actions:\n      - operation: \"primary_operation\"\n    expected:\n      - \"Completes without unhandled errors or duplicate side effects\"\n    prohibited:\n      - \"No unredacted secrets emitted\"\n    severity: \"high\"\nverification:\n  methods: [\"api\", \"state_assertion\"]\n",
                    profile.workspace_slug
                );
                json_ok(serde_json::json!({
                    "status": "draft_candidate",
                    "evidence_class": EvidenceClass::Declared.as_str(),
                    "runtime_verified": false,
                    "candidate_yaml": yaml
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    // ─── F. SCENARIO INTELLIGENCE (5 tools) ─────────────────────────────────

    #[tool(
        description = "Propose deterministic normal, duplicate-idempotency, and timeout/recovery verification scenarios from observed workflows."
    )]
    async fn verprax_propose_scenarios(
        &self,
        Parameters(_args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let events = self.db.list_events(&ws_id, 500).await.unwrap_or_default();
                let workflows =
                    discover_workflows(ProjectId(Uuid::nil()), EnvironmentId(Uuid::nil()), &events);
                let mut proposals = Vec::new();
                for wf in workflows.iter().take(5) {
                    for scn in generate_deterministic_scenarios(wf) {
                        let stored = StoredScenario {
                            id: format!("scn-{}", &scn.id.to_string()[..8]),
                            workspace_id: ws_id.clone(),
                            title: scn.title.clone(),
                            category: format!("{:?}", scn.category),
                            source_workflow: scn.source_workflow.clone(),
                            target_environment: "local".into(),
                            risk_level: scn.risk_level.clone(),
                            evidence_class: EvidenceClass::Declared,
                            steps: scn.steps.clone(),
                            assertions: scn.assertions.clone(),
                            prohibited: scn.prohibited_side_effects.clone(),
                            http_method: None,
                            target_url: None,
                            expected_status: None,
                            max_latency_ms: None,
                            last_run_status: None,
                            created_at: Utc::now().to_rfc3339(),
                        };
                        let _ = self.db.upsert_scenario(&stored).await;
                        proposals.push(stored);
                    }
                }
                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": profile.workspace_slug,
                    "proposed_count": proposals.len(),
                    "scenarios": proposals,
                    "note": if proposals.is_empty() {
                        "No observed workflows yet; ingest traces or use verprax_get_verification_plan for native test commands."
                    } else {
                        "Use verprax_prepare_scenario_execution to obtain harness execution instructions."
                    }
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Return steps, assertions, prohibited side effects, and risk classification for a stored scenario."
    )]
    async fn verprax_get_scenario_details(
        &self,
        Parameters(args): Parameters<ScenarioLookupArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let scenarios = self.db.list_scenarios(&ws_id).await.unwrap_or_default();
                let found = match args.scenario_id {
                    Some(ref id) => scenarios.into_iter().find(|s| s.id == *id),
                    None => scenarios.into_iter().next(),
                };
                match found {
                    Some(scn) => {
                        json_ok(serde_json::json!({ "status": "success", "scenario": scn }))
                    }
                    None => json_ok(
                        serde_json::json!({ "status": "not_found", "message": "Scenario not found." }),
                    ),
                }
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Validate a candidate HTTP scenario target URL against production read-only locks and SSRF host allowlists."
    )]
    async fn verprax_validate_scenario(
        &self,
        Parameters(args): Parameters<ValidateScenarioArgs>,
    ) -> CallToolResult {
        let env = args.environment.unwrap_or_else(|| "local".into());
        if env.eq_ignore_ascii_case("production") || env.eq_ignore_ascii_case("prod") {
            return json_err(serde_json::json!({
                "status": "blocked",
                "allowed": false,
                "reason": "Production environments are read-only by default."
            }));
        }
        let allowlist = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        match validate_replay_target_url(&args.target_url, &allowlist) {
            Ok(parsed) => json_ok(serde_json::json!({
                "status": "valid",
                "allowed": true,
                "environment": env,
                "normalized_url": parsed.as_str()
            })),
            Err(e) => json_err(serde_json::json!({
                "status": "blocked",
                "allowed": false,
                "reason": e.to_string()
            })),
        }
    }

    #[tool(
        description = "Prepare structured execution instructions, preconditions, safety classification, and assertions for a non-production scenario to be run by the AI harness. Never executes directly and never trusts AI-supplied approval flags."
    )]
    async fn verprax_prepare_scenario_execution(
        &self,
        Parameters(args): Parameters<PrepareScenarioArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let env = args.environment.unwrap_or_else(|| "local".into());
                let scenarios = self.db.list_scenarios(&ws_id).await.unwrap_or_default();
                let found = scenarios.iter().find(|s| {
                    s.id == args.scenario_id || s.title.eq_ignore_ascii_case(&args.scenario_id)
                });
                let prep = match found {
                    Some(s) => prepare_scenario_for_harness(
                        &s.id,
                        &s.title,
                        &env,
                        &s.risk_level,
                        &s.steps,
                        &s.assertions,
                        &s.prohibited,
                        &profile.test_commands,
                    ),
                    None => prepare_scenario_for_harness(
                        &args.scenario_id,
                        &format!("Custom scenario: {}", args.scenario_id),
                        &env,
                        "medium",
                        &["Reproduce target workflow in isolated local/test sandbox".into()],
                        &["Verify expected status and zero unintended side effects".into()],
                        &["No production mutations or unredacted secrets".into()],
                        &profile.test_commands,
                    ),
                };
                if prep.status == "blocked_production_readonly" {
                    json_err(serde_json::to_value(&prep).unwrap_or_default())
                } else {
                    json_ok(serde_json::to_value(&prep).unwrap_or_default())
                }
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Retrieve recorded verification outcomes associated with scenarios and tests in the active workspace."
    )]
    async fn verprax_get_scenario_result(
        &self,
        Parameters(args): Parameters<ScenarioLookupArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(15).clamp(1, 50) as i64;
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let mut results = self
                    .db
                    .list_verification_results(&ws_id, limit)
                    .await
                    .unwrap_or_default();
                if let Some(ref sid) = args.scenario_id {
                    results.retain(|r| r.command_or_scenario.contains(sid) || r.id == *sid);
                }
                json_ok(serde_json::json!({ "status": "success", "results": results }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    // ─── G. FAILURE & REGRESSION INVESTIGATION (4 tools) ────────────────────

    #[tool(
        description = "Correlate a bug description, error message, or symptom with historical runtime errors, failed verifications, contracts, and matching files."
    )]
    async fn verprax_investigate_failure(
        &self,
        Parameters(args): Parameters<QueryArgs>,
    ) -> CallToolResult {
        let limit = args.limit.unwrap_or(15).clamp(1, 50) as usize;
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let q = args.query.unwrap_or_default();
                let root = Path::new(&profile.root_path);
                let events = self.db.list_events(&ws_id, 500).await.unwrap_or_default();
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 30)
                    .await
                    .unwrap_or_default();
                let (err_events, failed_ver) =
                    correlate_failure_evidence(&q, &events, &verifications);
                let matching_files = find_relevant_workspace_files(root, &q, limit);
                let code_hits = search_workspace_symbols_and_content(root, &q, limit.min(12));
                let hit_tuples: Vec<(String, usize, usize)> = code_hits
                    .iter()
                    .map(|h| (h.path.clone(), h.line, h.score))
                    .collect();
                let root_cause_hypotheses =
                    rank_root_cause_hypotheses(&hit_tuples, &failed_ver, &profile.changed_files);
                let memory = self
                    .db
                    .search_behaviour_memory(&ws_id, Some(&q), 10)
                    .await
                    .unwrap_or_default();

                json_ok(serde_json::json!({
                    "status": "success",
                    "query": q,
                    "root_cause_hypotheses": UntrustedEvidenceEnvelope::wrap(
                        EvidenceClass::Inferred,
                        root_cause_hypotheses
                    ),
                    "code_hits": UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, code_hits),
                    "runtime_error_spans": UntrustedEvidenceEnvelope::wrap(
                        EvidenceClass::RuntimeObserved,
                        err_events.into_iter().take(limit).cloned().collect::<Vec<_>>()
                    ),
                    "failed_verifications": UntrustedEvidenceEnvelope::wrap(
                        EvidenceClass::HarnessReported,
                        failed_ver.into_iter().take(limit).cloned().collect::<Vec<_>>()
                    ),
                    "related_memory": UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, memory),
                    "candidate_files": matching_files,
                    "next_recommended_action": "verprax_prepare_failure_reproduction"
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Generate structured, harness-executable reproduction steps for an observed trace failure or reported bug symptom."
    )]
    async fn verprax_prepare_failure_reproduction(
        &self,
        Parameters(args): Parameters<FailureReproductionArgs>,
    ) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let trace_spans = if let Some(ref tid) = args.trace_id {
                    self.db
                        .get_trace_events(&ws_id, tid)
                        .await
                        .unwrap_or_default()
                } else {
                    vec![]
                };
                let steps: Vec<String> = if !trace_spans.is_empty() {
                    trace_spans
                        .iter()
                        .map(|s| {
                            format!(
                                "Trigger {}:{} ({}ms, status={})",
                                s.service_name,
                                s.operation_name,
                                s.duration_ms,
                                s.status.as_str()
                            )
                        })
                        .collect()
                } else {
                    vec![
                        format!("Isolate symptom '{}' in a local or test sandbox", args.query.as_deref().unwrap_or("reported failure")),
                        "Write a minimal failing unit/integration test reproducing the condition".into(),
                        "Run via native harness tools and submit failing baseline to verprax_record_verification_result".into(),
                    ]
                };
                json_ok(serde_json::json!({
                    "status": "prepared",
                    "safety": "non_production_only",
                    "reproduction_steps": steps,
                    "recommended_test_commands": profile.test_commands
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Compare older vs newer workflow observations and verification runs to surface regressions or behaviour drift."
    )]
    async fn verprax_compare_execution_results(&self) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, _)) => {
                let events = self.db.list_events(&ws_id, 500).await.unwrap_or_default();
                let mid = events.len() / 2;
                let findings = if mid > 0 {
                    let cand = discover_workflows(
                        ProjectId(Uuid::nil()),
                        EnvironmentId(Uuid::nil()),
                        &events[..mid],
                    );
                    let base = discover_workflows(
                        ProjectId(Uuid::nil()),
                        EnvironmentId(Uuid::nil()),
                        &events[mid..],
                    );
                    compare_behaviour(&base, &cand)
                } else {
                    vec![]
                };
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 20)
                    .await
                    .unwrap_or_default();
                let passed = verifications
                    .iter()
                    .filter(|v| v.status == "passed")
                    .count();
                let failed = verifications
                    .iter()
                    .filter(|v| v.status == "failed")
                    .count();

                json_ok(serde_json::json!({
                    "status": "success",
                    "workflow_drift_findings": findings,
                    "verification_comparison": {
                        "total_recorded": verifications.len(),
                        "passed": passed,
                        "failed": failed
                    }
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Return evidence-backed regression findings across observed workflows and verification runs."
    )]
    async fn verprax_get_regression_evidence(&self) -> CallToolResult {
        self.verprax_compare_execution_results().await
    }

    // ─── H. EVIDENCE & WORKFLOW (3 tools) ───────────────────────────────────

    #[tool(
        description = "Record test/command verification outcomes run by the AI harness. Automatically redacts secrets, verifies on-disk workspace artifact SHA-256 digests, resolves prior failure memory when commands pass, and records truthful provenance."
    )]
    async fn verprax_record_verification_result(
        &self,
        Parameters(args): Parameters<RecordVerificationArgs>,
    ) -> CallToolResult {
        let normalized_status = args.status.trim().to_ascii_lowercase();
        if !matches!(
            normalized_status.as_str(),
            "passed" | "failed" | "blocked" | "inconclusive"
        ) {
            return json_err(serde_json::json!({
                "status": "invalid_arguments",
                "error": format!(
                    "Invalid status '{}'; must be one of: passed, failed, blocked, inconclusive.",
                    args.status
                )
            }));
        }

        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let mut raw_map = BTreeMap::new();
                raw_map.insert(
                    "summary".into(),
                    serde_json::Value::String(args.summary.clone()),
                );
                if let Some(ref excerpt) = args.output_excerpt {
                    raw_map.insert("output".into(), serde_json::Value::String(excerpt.clone()));
                }
                let (redacted_map, redacted_fields) =
                    redact_attributes(&raw_map, &RedactionPolicy::default());
                let clean_summary = redacted_map
                    .get("summary")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let clean_output: String = redacted_map
                    .get("output")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .chars()
                    .take(4000)
                    .collect();

                let artifacts = args.artifact_refs.unwrap_or_default();
                let claimed_sha = args
                    .artifact_sha256
                    .as_deref()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty());

                let root = Path::new(&profile.root_path);
                let mut disk_hashes: Vec<(String, String)> = Vec::new();
                let mut artifact_warnings: Vec<String> = Vec::new();
                let mut security_rejected = false;

                for art in &artifacts {
                    match hash_workspace_artifact(root, Path::new(art)) {
                        Ok(digest) => disk_hashes.push((art.clone(), digest)),
                        Err(verprax_domain::DomainError::Unauthorized(msg)) => {
                            security_rejected = true;
                            artifact_warnings.push(format!("Rejected artifact '{art}': {msg}"));
                        }
                        Err(_) => {}
                    }
                }

                let (evidence_class, verified_sha256, artifact_verification_status) = if artifacts
                    .is_empty()
                {
                    (EvidenceClass::HarnessReported, None, "none")
                } else if !disk_hashes.is_empty() {
                    if let Some(ref claim) = claimed_sha {
                        if disk_hashes.iter().any(|(_, d)| d == claim) {
                            (
                                EvidenceClass::ArtifactCorrelated,
                                Some(claim.clone()),
                                "verified_on_disk",
                            )
                        } else {
                            artifact_warnings.push(
                                "Claimed artifact_sha256 did not match on-disk workspace artifact digest; downgraded to harness_reported.".into(),
                            );
                            (EvidenceClass::HarnessReported, None, "sha256_mismatch")
                        }
                    } else {
                        (
                            EvidenceClass::ArtifactCorrelated,
                            Some(disk_hashes[0].1.clone()),
                            "verified_on_disk",
                        )
                    }
                } else if security_rejected {
                    (
                        EvidenceClass::HarnessReported,
                        None,
                        "rejected_secret_or_outside_workspace",
                    )
                } else if let Some(ref claim) = claimed_sha {
                    if claim.len() == 64 && claim.chars().all(|c| c.is_ascii_hexdigit()) {
                        artifact_warnings.push(
                            "Artifact file not found on workspace disk; recorded caller-supplied 64-hex SHA-256 as unverified_external_ref.".into(),
                        );
                        (
                            EvidenceClass::ArtifactCorrelated,
                            Some(claim.clone()),
                            "unverified_external_ref",
                        )
                    } else {
                        artifact_warnings.push(
                            "Artifact not found on disk and artifact_sha256 is not a valid 64-hex SHA-256; recorded as harness_reported.".into(),
                        );
                        (
                            EvidenceClass::HarnessReported,
                            None,
                            "unverified_external_ref",
                        )
                    }
                } else {
                    artifact_warnings.push(
                        "Artifact path not found on local disk and no SHA-256 provided; recorded as harness_reported.".into(),
                    );
                    (
                        EvidenceClass::HarnessReported,
                        None,
                        "unverified_external_ref",
                    )
                };

                let record = VerificationRecord {
                    id: format!("ver-{}", &Uuid::new_v4().simple().to_string()[..10]),
                    workspace_id: ws_id.clone(),
                    source: if evidence_class == EvidenceClass::ArtifactCorrelated {
                        "artifact_corroborated".into()
                    } else {
                        "harness_test".into()
                    },
                    command_or_scenario: args.command_or_scenario.clone(),
                    working_directory: Some(profile.root_path.clone()),
                    test_framework: args.test_framework,
                    status: normalized_status.clone(),
                    exit_code: args.exit_code,
                    duration_ms: args.duration_ms.unwrap_or(0).max(0),
                    git_branch: profile.git_branch.clone(),
                    git_commit: profile.git_commit.clone(),
                    summary: clean_summary.clone(),
                    redacted_output: clean_output,
                    affected_files: args
                        .affected_files
                        .unwrap_or_else(|| profile.changed_files.clone()),
                    artifact_refs: artifacts,
                    artifact_sha256: verified_sha256.clone(),
                    evidence_class,
                    recorded_at: Utc::now(),
                };

                match self.db.record_verification_result(&record).await {
                    Ok(record_id) => {
                        let cmd_hash = hex::encode(Sha256::digest(
                            format!("{ws_id}:{}", args.command_or_scenario).as_bytes(),
                        ));
                        let fail_mem_id = format!("mem-fail-{}", &cmd_hash[..10]);
                        let fix_mem_id = format!("mem-fix-{}", &cmd_hash[..10]);

                        if normalized_status == "failed" {
                            let _ = self
                                .db
                                .upsert_behaviour_memory(&BehaviourMemoryEntry {
                                    id: fail_mem_id,
                                    workspace_id: ws_id.clone(),
                                    kind: "failure_pattern".into(),
                                    title: format!(
                                        "Verification failed: {}",
                                        args.command_or_scenario
                                    ),
                                    summary: clean_summary,
                                    evidence_class,
                                    evidence_refs: vec![record_id.clone()],
                                    confidence: "high".into(),
                                    stale: false,
                                    updated_at: Utc::now(),
                                })
                                .await;
                        } else if normalized_status == "passed" {
                            let _ = self
                                .db
                                .upsert_behaviour_memory(&BehaviourMemoryEntry {
                                    id: fail_mem_id,
                                    workspace_id: ws_id.clone(),
                                    kind: "resolved_failure".into(),
                                    title: format!(
                                        "Resolved failure: {}",
                                        args.command_or_scenario
                                    ),
                                    summary: format!(
                                        "Later verified passing in {record_id}: {clean_summary}"
                                    ),
                                    evidence_class,
                                    evidence_refs: vec![record_id.clone()],
                                    confidence: "medium".into(),
                                    stale: true,
                                    updated_at: Utc::now(),
                                })
                                .await;
                            let _ = self
                                .db
                                .upsert_behaviour_memory(&BehaviourMemoryEntry {
                                    id: fix_mem_id,
                                    workspace_id: ws_id.clone(),
                                    kind: "verified_fix".into(),
                                    title: format!(
                                        "Verified passing: {}",
                                        args.command_or_scenario
                                    ),
                                    summary: clean_summary,
                                    evidence_class,
                                    evidence_refs: vec![record_id.clone()],
                                    confidence: if evidence_class.is_independently_verified() {
                                        "high".into()
                                    } else {
                                        "medium".into()
                                    },
                                    stale: false,
                                    updated_at: Utc::now(),
                                })
                                .await;
                        }

                        let _ = self
                            .db
                            .record_audit(
                                Some(&ws_id),
                                "mcp-harness",
                                "verification:record",
                                &record_id,
                                &normalized_status,
                                &serde_json::json!({
                                    "evidence_class": evidence_class.as_str(),
                                    "artifact_verification_status": artifact_verification_status,
                                    "redacted_fields_count": redacted_fields.len()
                                }),
                            )
                            .await;

                        json_ok(serde_json::json!({
                            "status": "recorded",
                            "verification_id": record_id,
                            "evidence_class": evidence_class.as_str(),
                            "independently_verified": evidence_class.is_independently_verified(),
                            "artifact_verification_status": artifact_verification_status,
                            "verified_artifact_sha256": verified_sha256,
                            "artifact_warnings": artifact_warnings,
                            "redacted_fields": redacted_fields,
                            "next_recommended_action": if normalized_status == "failed" {
                                "verprax_investigate_failure"
                            } else {
                                "verprax_get_completion_evidence"
                            }
                        }))
                    }
                    Err(e) => {
                        json_err(serde_json::json!({ "status": "error", "message": e.to_string() }))
                    }
                }
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Summarize completion evidence before finishing a task, separating independently corroborated evidence (runtime_observed/artifact_correlated) from harness_reported runs, stale commits, and uncovered changed files."
    )]
    async fn verprax_get_completion_evidence(&self) -> CallToolResult {
        match self.resolve_active_profile().await {
            Ok((ws_id, profile)) => {
                let verifications = self
                    .db
                    .list_verification_results(&ws_id, 25)
                    .await
                    .unwrap_or_default();
                let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
                let events = self.db.count_workspace_events(&ws_id).await.unwrap_or(0);

                let mut current_commit_passed: Vec<&VerificationRecord> = Vec::new();
                let mut stale_commit_verifications: Vec<&VerificationRecord> = Vec::new();
                for v in verifications.iter().filter(|v| v.status == "passed") {
                    match (&profile.git_commit, &v.git_commit) {
                        (Some(cur), Some(rec)) if cur != rec => stale_commit_verifications.push(v),
                        _ => current_commit_passed.push(v),
                    }
                }

                let covered_files: HashSet<String> = current_commit_passed
                    .iter()
                    .flat_map(|v| v.affected_files.iter().map(|f| f.replace('\\', "/")))
                    .collect();
                let uncovered_changed_files: Vec<String> = profile
                    .changed_files
                    .iter()
                    .filter(|f| !covered_files.contains(&f.replace('\\', "/")))
                    .cloned()
                    .collect();

                let corroborated_passed: Vec<_> = current_commit_passed
                    .iter()
                    .copied()
                    .filter(|v| v.evidence_class.is_independently_verified())
                    .collect();
                let harness_reported_passed: Vec<_> = current_commit_passed
                    .iter()
                    .copied()
                    .filter(|v| v.evidence_class == EvidenceClass::HarnessReported)
                    .collect();
                let failed: Vec<_> = verifications
                    .iter()
                    .filter(|v| v.status == "failed")
                    .collect();
                let unverified_contracts: Vec<_> = contracts
                    .iter()
                    .filter(|c| !c.runtime_verified)
                    .map(|c| c.contract_key.clone())
                    .collect();

                let coverage_complete = failed.is_empty()
                    && !current_commit_passed.is_empty()
                    && uncovered_changed_files.is_empty();
                let next_action = if !failed.is_empty() {
                    "verprax_investigate_failure"
                } else if !coverage_complete {
                    "verprax_get_verification_plan"
                } else {
                    "ready_to_report_evidence"
                };

                let mut limitations: Vec<String> = Vec::new();
                if corroborated_passed.is_empty() && events == 0 {
                    limitations.push("Passing checks are currently harness_reported only; attach workspace artifact files or runtime OTLP traces for independent corroboration.".into());
                }
                if !stale_commit_verifications.is_empty() {
                    limitations.push(format!(
                        "{} passing verification(s) belong to older git commits and should be re-run on current HEAD.",
                        stale_commit_verifications.len()
                    ));
                }
                if !uncovered_changed_files.is_empty() {
                    limitations.push(format!(
                        "{} active changed file(s) are not covered by any passing verification on the current commit.",
                        uncovered_changed_files.len()
                    ));
                }

                json_ok(serde_json::json!({
                    "status": "success",
                    "workspace": {
                        "identified": true,
                        "id": ws_id,
                        "slug": profile.workspace_slug,
                        "git_branch": profile.git_branch,
                        "git_commit": profile.git_commit,
                        "changed_files": profile.changed_files
                    },
                    "provenance": {
                        "runtime_observed_spans": events,
                        "artifact_correlated_passed": corroborated_passed,
                        "harness_reported_passed": harness_reported_passed,
                        "stale_commit_verifications": stale_commit_verifications,
                        "failing_verifications": failed,
                        "unverified_declared_contracts": unverified_contracts
                    },
                    "uncovered_changed_files": uncovered_changed_files,
                    "coverage_complete": coverage_complete,
                    "has_passing_verification": !current_commit_passed.is_empty() && failed.is_empty(),
                    "independently_corroborated": (!corroborated_passed.is_empty() || events > 0) && failed.is_empty(),
                    "limitations": limitations,
                    "next_recommended_action": next_action
                }))
            }
            Err(err) => json_err(serde_json::json!({ "status": "error", "message": err })),
        }
    }

    #[tool(
        description = "Return headless Rust MCP server diagnostics, local SQLite integrity status, active workspace identity, and authoritative tool count."
    )]
    async fn verprax_get_server_status(&self) -> CallToolResult {
        let diag = self.db.diagnostics().await.ok();
        let ws = self.resolve_active_profile().await.ok();
        json_ok(serde_json::json!({
            "status": "ready",
            "server": SERVER_NAME,
            "version": env!("CARGO_PKG_VERSION"),
            "repository": REPOSITORY_URL,
            "runtime": "rust_native",
            "tools_registered": AUTHORITATIVE_TOOL_COUNT,
            "database": diag,
            "active_workspace": ws.map(|(id, p)| serde_json::json!({
                "id": id,
                "slug": p.workspace_slug,
                "root_path": p.root_path,
                "discovery_source": p.discovery_source
            }))
        }))
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for VerpraxMcpServer {
    fn get_info(&self) -> ServerConfig {
        let mut impl_info = Implementation::from_build_env();
        impl_info.name = SERVER_NAME.to_string();
        impl_info.version = env!("CARGO_PKG_VERSION").to_string();
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .enable_prompts()
                .build(),
        )
        .with_server_info(impl_info)
        .with_instructions(SERVER_INSTRUCTIONS.to_string())
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        let entries = [
            (
                "verprax://workspace/overview",
                "Workspace Overview",
                "Active workspace profile, stack, git state, and evidence counts",
            ),
            (
                "verprax://workspace/behaviour",
                "Workspace Behaviour",
                "Observed runtime workflows and persistent behaviour memory",
            ),
            (
                "verprax://workspace/dependencies",
                "System Dependencies",
                "Typed behaviour graph edges and detected frameworks",
            ),
            (
                "verprax://workspace/failures",
                "Workspace Failures",
                "Historical runtime error spans and failed verification runs",
            ),
            (
                "verprax://workspace/contracts",
                "Reality Contracts",
                "Indexed Reality Contracts with schema vs runtime status",
            ),
            (
                "verprax://workspace/regressions",
                "Regression Evidence",
                "Behavioural drift comparison across observed executions",
            ),
            (
                "verprax://workspace/verification",
                "Verification Evidence",
                "Recorded verification runs with provenance classification",
            ),
        ];
        let resources = entries
            .into_iter()
            .map(|(uri, name, desc)| {
                Resource::new(uri, name)
                    .with_description(desc)
                    .with_mime_type("application/json")
            })
            .collect();
        Ok(ListResourcesResult {
            resources,
            ..Default::default()
        })
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let (ws_id, profile) = self
            .resolve_active_profile()
            .await
            .map_err(|e| McpError::internal_error(e, None))?;
        let uri = request.uri.as_str();
        let events = self.db.list_events(&ws_id, 300).await.unwrap_or_default();
        let workflows =
            discover_workflows(ProjectId(Uuid::nil()), EnvironmentId(Uuid::nil()), &events);
        let contracts = self.db.list_contracts(&ws_id).await.unwrap_or_default();
        let verifications = self
            .db
            .list_verification_results(&ws_id, 25)
            .await
            .unwrap_or_default();
        let memory = self
            .db
            .search_behaviour_memory(&ws_id, None, 25)
            .await
            .unwrap_or_default();

        let body = match uri {
            "verprax://workspace/overview" => serde_json::json!({
                "workspace": profile,
                "runtime_observed_spans": events.len(),
                "contracts": contracts.len(),
                "verifications": verifications.len()
            }),
            "verprax://workspace/behaviour" => serde_json::json!({
                "workspace_id": ws_id,
                "workflows": workflows,
                "memory": memory
            }),
            "verprax://workspace/dependencies" => {
                serde_json::to_value(build_behaviour_graph(ProjectId(Uuid::nil()), &events))
                    .unwrap_or_default()
            }
            "verprax://workspace/failures" => serde_json::json!({
                "runtime_errors": events.iter().filter(|e| e.status != EventStatus::Success).take(20).collect::<Vec<_>>(),
                "failed_verifications": verifications.iter().filter(|v| v.status == "failed").collect::<Vec<_>>()
            }),
            "verprax://workspace/contracts" => serde_json::json!({ "contracts": contracts }),
            "verprax://workspace/regressions" => {
                let mid = events.len() / 2;
                let findings = if mid > 0 {
                    compare_behaviour(
                        &discover_workflows(
                            ProjectId(Uuid::nil()),
                            EnvironmentId(Uuid::nil()),
                            &events[mid..],
                        ),
                        &discover_workflows(
                            ProjectId(Uuid::nil()),
                            EnvironmentId(Uuid::nil()),
                            &events[..mid],
                        ),
                    )
                } else {
                    vec![]
                };
                serde_json::json!({ "findings": findings })
            }
            "verprax://workspace/verification" => {
                serde_json::json!({ "verifications": verifications })
            }
            _ => {
                return Err(McpError::resource_not_found(
                    format!("Unknown Verprax resource URI: {uri}"),
                    None,
                ));
            }
        };

        Ok(ReadResourceResult::new(vec![
            ResourceContents::text(
                serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into()),
                request.uri,
            )
            .with_mime_type("application/json"),
        ])
        .into())
    }

    async fn list_prompts(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, McpError> {
        let prompts = vec![
            Prompt::new(
                "understand_project",
                Some("Discover workspace structure, contracts, memory, and test commands"),
                Some(vec![]),
            ),
            Prompt::new(
                "investigate_bug",
                Some(
                    "Correlate a reported bug with historical failures, runtime errors, and workspace context",
                ),
                Some(vec![
                    PromptArgument::new("symptom")
                        .with_description("Error message, failing test, or bug symptom")
                        .with_required(true),
                ]),
            ),
            Prompt::new(
                "review_code_change",
                Some(
                    "Analyze active git changes against workflows, contracts, and regression risks",
                ),
                Some(vec![]),
            ),
            Prompt::new(
                "identify_regressions",
                Some("Compare execution results and workflows against previous baselines"),
                Some(vec![]),
            ),
            Prompt::new(
                "verify_feature",
                Some("Generate a verification plan, run native tests, and record evidence"),
                Some(vec![]),
            ),
            Prompt::new(
                "reproduce_failure",
                Some("Prepare safe non-production reproduction steps for an observed failure"),
                Some(vec![]),
            ),
            Prompt::new(
                "explain_workflow",
                Some("Inspect an observed workflow and its dependencies with provenance"),
                Some(vec![]),
            ),
        ];
        Ok(ListPromptsResult {
            prompts,
            ..Default::default()
        })
    }

    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, McpError> {
        let symptom = request
            .arguments
            .as_ref()
            .and_then(|m| m.get("symptom"))
            .and_then(|v| v.as_str())
            .unwrap_or("reported issue");

        let instruction = match request.name.as_str() {
            "understand_project" => "Call verprax_get_workspace_context and verprax_get_project_intelligence to summarize architecture, contracts, known failures, and test commands without asking for project IDs.".to_string(),
            "investigate_bug" => format!("Investigate '{symptom}' by calling verprax_investigate_failure first, inspecting any matching traces with verprax_get_trace_details, and preparing reproduction steps via verprax_prepare_failure_reproduction."),
            "review_code_change" => "Call verprax_analyze_change and verprax_get_verification_plan to evaluate modified files against workflows, Reality Contracts, and verification gaps.".to_string(),
            "identify_regressions" => "Call verprax_compare_execution_results and verprax_get_regression_evidence to identify confirmed or potential regressions.".to_string(),
            "verify_feature" => "Call verprax_get_verification_plan, execute the recommended tests using your native harness tools, submit actual results to verprax_record_verification_result, and verify completion via verprax_get_completion_evidence.".to_string(),
            "reproduce_failure" => "Call verprax_find_related_failures and verprax_prepare_failure_reproduction to obtain safe non-production reproduction steps.".to_string(),
            "explain_workflow" => "Call verprax_discover_behaviour, verprax_get_workflow, and verprax_get_system_dependencies to explain the workflow with explicit evidence provenance.".to_string(),
            other => {
                return Err(McpError::invalid_params(
                    format!("Unknown prompt '{other}'"),
                    None,
                ));
            }
        };

        Ok(
            GetPromptResult::new(vec![PromptMessage::new_text(Role::User, instruction)])
                .with_description(format!("Verprax autonomous workflow: {}", request.name))
                .into(),
        )
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();

    match cli.command.unwrap_or(Commands::Serve {
        transport: "stdio".into(),
        bind: "127.0.0.1:8090".into(),
        workspace: None,
        otlp_bind: None,
        allow_non_loopback: false,
    }) {
        Commands::Serve {
            transport,
            bind,
            workspace,
            otlp_bind,
            allow_non_loopback,
        } => {
            // Strictly log diagnostics to stderr so STDIO JSON-RPC stdout remains 100% clean
            tracing_subscriber::fmt()
                .with_writer(std::io::stderr)
                .with_env_filter(
                    tracing_subscriber::EnvFilter::try_from_default_env()
                        .unwrap_or_else(|_| "verprax=info".into()),
                )
                .init();

            let db = Arc::new(LocalDatabase::open_local(None).await?);

            // Optional loopback-only OTLP/HTTP JSON receiver
            if let Some(otlp_addr_raw) = otlp_bind {
                let otlp_addr: SocketAddr = otlp_addr_raw.parse()?;
                ensure_loopback_bind(&otlp_addr, allow_non_loopback)
                    .map_err(|e| anyhow::anyhow!(e))?;
                let (root, src) = resolve_workspace_root(workspace.as_deref(), None, &[])
                    .map_err(|e| anyhow::anyhow!(e))?;
                let profile = profile_workspace(&root, &src).map_err(|e| anyhow::anyhow!(e))?;
                let ws_id = db
                    .upsert_workspace(
                        &profile.workspace_id,
                        &profile.workspace_slug,
                        &profile.name,
                        &profile.root_path,
                        profile.git_root.as_deref(),
                        profile.git_branch.as_deref(),
                        &profile.languages,
                        &profile.frameworks,
                        &profile.monorepo_packages,
                        &profile.test_commands,
                    )
                    .await?;
                let otlp_router = otlp_receiver_router(OtlpReceiverState {
                    db: db.clone(),
                    default_workspace_id: ws_id,
                    policy: RedactionPolicy::default(),
                    seen_hashes: Arc::new(Mutex::new(HashSet::new())),
                });
                let listener = tokio::net::TcpListener::bind(otlp_addr).await?;
                tracing::info!(
                    "OTLP/HTTP trace receiver listening on http://{otlp_addr}/v1/traces"
                );
                tokio::spawn(async move {
                    if let Err(err) = axum::serve(listener, otlp_router).await {
                        tracing::error!(error = %err, "OTLP receiver stopped");
                    }
                });
            }

            if transport.eq_ignore_ascii_case("stdio") {
                tracing::info!(
                    server = SERVER_NAME,
                    version = env!("CARGO_PKG_VERSION"),
                    tools = AUTHORITATIVE_TOOL_COUNT,
                    "Starting headless MCP server (STDIO)"
                );
                let service = VerpraxMcpServer::new(db, workspace);
                let running =
                    rmcp::serve_server(service, (tokio::io::stdin(), tokio::io::stdout())).await?;
                running.waiting().await?;
            } else {
                let http_addr: SocketAddr = bind.parse()?;
                ensure_loopback_bind(&http_addr, allow_non_loopback)
                    .map_err(|e| anyhow::anyhow!(e))?;

                let db_clone = db.clone();
                let ws_clone = workspace.clone();
                let http_config = StreamableHttpServerConfig::default();
                let http_service = StreamableHttpService::new(
                    move || Ok(VerpraxMcpServer::new(db_clone.clone(), ws_clone.clone())),
                    Arc::new(LocalSessionManager::default()),
                    http_config,
                );
                let app = axum::Router::new()
                    .nest_service("/mcp", http_service)
                    .layer(DefaultBodyLimit::max(4 * 1024 * 1024));
                let listener = tokio::net::TcpListener::bind(http_addr).await?;
                tracing::info!(
                    server = SERVER_NAME,
                    "Headless stateless MCP Streamable HTTP server listening on http://{http_addr}/mcp"
                );
                axum::serve(listener, app).await?;
            }
        }
        Commands::Install {
            harness,
            workspace,
            dry_run,
        } => {
            let target = HarnessTarget::parse(&harness)?;
            let (root, _) = resolve_workspace_root(workspace.as_deref(), None, &[])
                .map_err(|e| anyhow::anyhow!(e))?;
            let report = install_harness(&root, target, None, dry_run)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::Uninstall {
            harness,
            workspace,
            dry_run,
        } => {
            let target = HarnessTarget::parse(&harness)?;
            let (root, _) = resolve_workspace_root(workspace.as_deref(), None, &[])
                .map_err(|e| anyhow::anyhow!(e))?;
            let report = uninstall_harness(&root, target, dry_run)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::Doctor { workspace } => {
            let db = LocalDatabase::open_local(None).await?;
            let diag = db.diagnostics().await?;
            let ws_check = resolve_workspace_root(workspace.as_deref(), None, &[]).ok();
            let report = serde_json::json!({
                "server": SERVER_NAME,
                "version": env!("CARGO_PKG_VERSION"),
                "repository": REPOSITORY_URL,
                "runtime": "rust_native",
                "mode": "headless_local_mcp",
                "primary_transport": "stdio",
                "secondary_transport": "streamable_http_stateless",
                "tools_registered": AUTHORITATIVE_TOOL_COUNT,
                "instructions_chars": SERVER_INSTRUCTIONS.len(),
                "database": diag,
                "workspace_detected": ws_check.as_ref().map(|(p, src)| serde_json::json!({
                    "root": p,
                    "source": src
                })),
                "external_services_required": false
            });
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        Commands::Backup { output } => {
            let db = LocalDatabase::open_local(None).await?;
            db.backup_to_path(&output).await?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "status": "backed_up",
                    "source": db.path(),
                    "destination": output
                }))?
            );
        }
        Commands::Prune {
            retention_days,
            workspace,
        } => {
            let db = LocalDatabase::open_local(None).await?;
            let (root, src) = resolve_workspace_root(workspace.as_deref(), None, &[])
                .map_err(|e| anyhow::anyhow!(e))?;
            let profile = profile_workspace(&root, &src).map_err(|e| anyhow::anyhow!(e))?;
            let deleted = db
                .prune_expired_telemetry(&profile.workspace_id, retention_days)
                .await?;
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "status": "pruned",
                    "workspace_id": profile.workspace_id,
                    "retention_days": retention_days,
                    "deleted_events": deleted
                }))?
            );
        }
        Commands::Version => {
            println!(
                "verprax {} (Rust headless MCP, {} tools, {})",
                env!("CARGO_PKG_VERSION"),
                AUTHORITATIVE_TOOL_COUNT,
                REPOSITORY_URL
            );
        }
    }

    Ok(())
}
