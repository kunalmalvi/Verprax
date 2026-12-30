use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use verprax_core::crypto::{is_valid_sha256_hex, sha256_hex, short_id};
use verprax_core::json::Value;
use verprax_core::schema::{PropSpec, build_tool_schema, validate_args};
use verprax_core::time::now_rfc3339;
use verprax_core::vjson;
use verprax_domain::{
    BehaviourMemoryEntry, EvidenceClass, StoredContract, StoredScenario, UntrustedEvidenceEnvelope,
    VerificationRecord, WorkspaceRecord,
};
use verprax_intelligence::{
    analyze_verification_stability, assess_change_impact, build_behaviour_graph,
    build_trace_timeline, cluster_error_signatures, compare_chronological_events,
    compute_change_risk, compute_service_health, correlate_failure_evidence,
    detect_dependency_cycles, detect_runtime_anomalies, discover_workflows,
    evaluate_contract_against_runtime, evaluate_ship_readiness, generate_contract_scenarios,
    generate_deterministic_scenarios, generate_failure_reproduction_scenarios,
    parse_and_validate_contract, prepare_scenario_for_harness, query_project_intelligence,
    rank_root_cause_hypotheses, synthesize_contract_yaml,
};
use verprax_security::{
    RedactionPolicy, audit_prompt_injection_signals, redact_attributes, redact_text,
    validate_replay_target_url,
};
use verprax_store::LocalStore;
use verprax_workspace::{
    WorkspaceProfile, compute_blast_radius, discover_related_tests, extract_file_symbols,
    find_relevant_workspace_files, find_symbol_references, git_diff_stat,
    infer_targeted_test_commands, mine_git_co_changes, mine_git_hotspots,
    modified_symbols_from_diff, profile_workspace, read_safe_workspace_file,
    recent_commits_for_files, resolve_workspace_root, search_workspace_symbols_and_content,
    verify_and_parse_artifact,
};

pub const SERVER_NAME: &str = "verprax-mcp-server";
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPOSITORY_URL: &str = "https://github.com/kunalmalvi/Verprax";
pub const AUTHORITATIVE_TOOL_COUNT: usize = 31;

#[derive(Debug, Clone)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub read_only: bool,
    pub idempotent: bool,
    pub props: Vec<(&'static str, PropSpec)>,
}

impl ToolSpec {
    pub fn to_mcp_json(&self) -> Value {
        vjson!({
            "name": (self.name),
            "description": (self.description),
            "inputSchema": (build_tool_schema(&self.props)),
            "annotations": {
                "readOnlyHint": (self.read_only),
                "idempotentHint": (self.idempotent),
                "destructiveHint": false,
                "openWorldHint": false
            }
        })
    }
}

pub fn authoritative_tools() -> Vec<ToolSpec> {
    let q = || {
        (
            "query",
            PropSpec::opt_str("Optional natural-language query, file, symbol, or workflow focus"),
        )
    };
    let lim = || {
        (
            "limit",
            PropSpec::opt_int("Bounded result limit (1..=50)", 1, 50),
        )
    };

    vec![
        // A. Project Context (3)
        ToolSpec {
            name: "verprax_get_workspace_context",
            description: "Automatically discover the active workspace and return canonical root, git status, languages, frameworks, monorepo packages, test commands, and Reality Contracts.",
            read_only: true,
            idempotent: true,
            props: vec![],
        },
        ToolSpec {
            name: "verprax_get_project_intelligence",
            description: "BM25-ranked retrieval across observed workflows, behaviour memory, Reality Contracts, verifications, and non-secret workspace files.",
            read_only: true,
            idempotent: true,
            props: vec![q(), lim()],
        },
        ToolSpec {
            name: "verprax_get_relevant_context",
            description: "Retrieve non-secret files, BM25 code/symbol hits, behaviour memory, and contracts relevant to a query or workspace-relative file path.",
            read_only: true,
            idempotent: true,
            props: vec![
                q(),
                (
                    "file_path",
                    PropSpec::opt_str("Optional workspace-relative non-secret file path"),
                ),
                lim(),
            ],
        },
        // B. Behaviour Intelligence (4)
        ToolSpec {
            name: "verprax_discover_behaviour",
            description: "Discover normalized execution workflows (p50/p95/p99, critical paths) and build a typed behaviour graph from persisted traces.",
            read_only: true,
            idempotent: true,
            props: vec![q(), lim()],
        },
        ToolSpec {
            name: "verprax_get_workflow",
            description: "Return detailed steps, critical path, services, error rate, and p50/p95/p99 latencies for a matching observed workflow.",
            read_only: true,
            idempotent: true,
            props: vec![(
                "workflow",
                PropSpec::opt_str("Workflow name, service, or ID substring"),
            )],
        },
        ToolSpec {
            name: "verprax_get_system_dependencies",
            description: "Identify observed service/operation dependency edges (CALLS, PART_OF) with error counts and max latency plus inferred frameworks.",
            read_only: true,
            idempotent: true,
            props: vec![
                ("service", PropSpec::opt_str("Optional service name filter")),
                lim(),
            ],
        },
        ToolSpec {
            name: "verprax_search_behaviour_memory",
            description: "Search persistent local behavioural memory (past failures, verified fixes, regressions, edge cases) scoped to the active workspace.",
            read_only: true,
            idempotent: true,
            props: vec![q(), lim()],
        },
        // C. Runtime Evidence (4)
        ToolSpec {
            name: "verprax_search_runtime_evidence",
            description: "Search redacted runtime spans/logs and recorded verification runs for the active workspace.",
            read_only: true,
            idempotent: true,
            props: vec![
                q(),
                (
                    "status",
                    PropSpec::opt_str("Optional status filter: success, error, passed, failed"),
                ),
                lim(),
            ],
        },
        ToolSpec {
            name: "verprax_get_trace_details",
            description: "Reconstruct hierarchical parent-child span timeline, self-time breakdown, critical path, and root-cause leaf error span for a trace ID.",
            read_only: true,
            idempotent: true,
            props: vec![(
                "trace_id",
                PropSpec::req_str("Observed OpenTelemetry trace ID"),
            )],
        },
        ToolSpec {
            name: "verprax_find_related_failures",
            description: "Find historical runtime error spans and failed verification runs correlated with a query, service, or symptom.",
            read_only: true,
            idempotent: true,
            props: vec![q(), lim()],
        },
        ToolSpec {
            name: "verprax_get_instrumentation_status",
            description: "Report OpenTelemetry SDK detection, persisted span/log count, contract evaluation status, and OTLP receiver configuration hint.",
            read_only: true,
            idempotent: true,
            props: vec![],
        },
        // D. Code Modifications (4)
        ToolSpec {
            name: "verprax_analyze_change",
            description: "Analyze active git modifications (or supplied files) with diff-mapped symbols, transitive BFS blast radius, git co-change hotspots, risk score, workflows, contracts, and targeted test commands.",
            read_only: true,
            idempotent: true,
            props: vec![
                (
                    "change_ref",
                    PropSpec::opt_str("Optional branch, commit, or PR reference"),
                ),
                (
                    "changed_files",
                    PropSpec::opt_str_array(
                        "Optional modified file paths (auto-detected via git when omitted)",
                    ),
                ),
            ],
        },
        ToolSpec {
            name: "verprax_get_affected_behaviours",
            description: "Return focused summary of affected services, workflows, modified symbols, and Reality Contracts for active or supplied changes.",
            read_only: true,
            idempotent: true,
            props: vec![(
                "changed_files",
                PropSpec::opt_str_array("Optional modified file paths"),
            )],
        },
        ToolSpec {
            name: "verprax_get_verification_plan",
            description: "Generate a targeted verification plan using active changes and optional query focus, including prior failures to retest and unverified contracts.",
            read_only: true,
            idempotent: true,
            props: vec![q()],
        },
        ToolSpec {
            name: "verprax_find_regression_scenarios",
            description: "Retrieve stored regression, contract-invariant, and incident-reproduction scenarios matching an optional query.",
            read_only: true,
            idempotent: true,
            props: vec![q(), lim()],
        },
        // E. Behaviour Contracts (4)
        ToolSpec {
            name: "verprax_list_behaviour_contracts",
            description: "List indexed Reality Contracts (verprax.reality.yaml) with live per-requirement runtime verification status.",
            read_only: true,
            idempotent: true,
            props: vec![],
        },
        ToolSpec {
            name: "verprax_get_behaviour_contract",
            description: "Read a Reality Contract YAML document with schema validation and live runtime evaluation status.",
            read_only: true,
            idempotent: true,
            props: vec![(
                "contract",
                PropSpec::opt_str("Contract key, name, or filename"),
            )],
        },
        ToolSpec {
            name: "verprax_validate_behaviour_contract",
            description: "Validate a Reality Contract YAML document (zero-dep safe YAML parser). Never marks unexecuted contracts runtime_verified.",
            read_only: true,
            idempotent: true,
            props: vec![(
                "raw_yaml",
                PropSpec::req_str("Raw verprax.reality.yaml document to validate"),
            )],
        },
        ToolSpec {
            name: "verprax_propose_behaviour_contract",
            description: "Synthesize a draft Reality Contract YAML from real observed workflows, services, and p95 latency budgets (requires human review).",
            read_only: true,
            idempotent: true,
            props: vec![(
                "workflow",
                PropSpec::opt_str("Optional workflow name/service focus"),
            )],
        },
        // F. Scenario Intelligence (5)
        ToolSpec {
            name: "verprax_propose_scenarios",
            description: "Propose deterministic scenarios from observed workflows, Reality Contract invariants, and historical failed verifications.",
            read_only: false,
            idempotent: false,
            props: vec![q()],
        },
        ToolSpec {
            name: "verprax_get_scenario_details",
            description: "Return steps, assertions, prohibited side effects, and risk classification for a stored scenario.",
            read_only: true,
            idempotent: true,
            props: vec![("scenario_id", PropSpec::opt_str("Optional scenario ID"))],
        },
        ToolSpec {
            name: "verprax_validate_scenario",
            description: "Validate a candidate HTTP scenario target URL against production read-only locks and hardened SSRF rules.",
            read_only: true,
            idempotent: true,
            props: vec![
                (
                    "target_url",
                    PropSpec::req_str("Target HTTP/HTTPS URL to validate"),
                ),
                (
                    "environment",
                    PropSpec::opt_str("Target environment name (production is blocked)"),
                ),
            ],
        },
        ToolSpec {
            name: "verprax_prepare_scenario_execution",
            description: "Prepare structured execution instructions, preconditions, safety checks, and assertions for native harness execution. Never executes shell commands and unconditionally blocks production.",
            read_only: true,
            idempotent: true,
            props: vec![
                ("scenario_id", PropSpec::req_str("Scenario ID or title")),
                (
                    "environment",
                    PropSpec::opt_str("Target environment name (production is blocked)"),
                ),
            ],
        },
        ToolSpec {
            name: "verprax_get_scenario_result",
            description: "Retrieve recorded verification outcomes associated with scenarios and tests in the active workspace.",
            read_only: true,
            idempotent: true,
            props: vec![
                (
                    "scenario_id",
                    PropSpec::opt_str("Optional scenario ID filter"),
                ),
                lim(),
            ],
        },
        // G. Failure & Regression (4)
        ToolSpec {
            name: "verprax_investigate_failure",
            description: "Correlate a bug symptom with runtime error spans, failed verifications, BM25 code hits, behaviour memory, and multi-signal root-cause hypotheses.",
            read_only: true,
            idempotent: true,
            props: vec![q(), lim()],
        },
        ToolSpec {
            name: "verprax_prepare_failure_reproduction",
            description: "Generate safe non-production reproduction steps from a failing trace timeline or reported symptom.",
            read_only: true,
            idempotent: true,
            props: vec![
                ("trace_id", PropSpec::opt_str("Optional failing trace ID")),
                (
                    "query",
                    PropSpec::opt_str("Optional symptom or error message"),
                ),
            ],
        },
        ToolSpec {
            name: "verprax_compare_execution_results",
            description: "Compare older vs newer chronological whole-trace windows using statistical two-proportion checks plus verification pass/fail trends.",
            read_only: true,
            idempotent: true,
            props: vec![],
        },
        ToolSpec {
            name: "verprax_get_regression_evidence",
            description: "Return focused confirmed/potential regression findings and failing tests with exact trace references.",
            read_only: true,
            idempotent: true,
            props: vec![],
        },
        // H. Evidence & Workflow (3)
        ToolSpec {
            name: "verprax_record_verification_result",
            description: "Record harness test/command outcomes. Redacts secrets, hashes & parses JUnit XML/TAP/JSON/Cargo artifacts on disk, catches forged pass claims when artifacts fail, updates memory, and re-evaluates Reality Contracts.",
            read_only: false,
            idempotent: false,
            props: vec![
                (
                    "command_or_scenario",
                    PropSpec::req_str("Exact command or scenario executed"),
                ),
                (
                    "status",
                    PropSpec::req_enum(
                        "Real outcome",
                        &["passed", "failed", "blocked", "inconclusive"],
                    ),
                ),
                (
                    "exit_code",
                    PropSpec::opt_int("Process exit code", -32768, 32768),
                ),
                (
                    "duration_ms",
                    PropSpec::opt_int("Duration in milliseconds", 0, 86_400_000),
                ),
                (
                    "test_framework",
                    PropSpec::opt_str("Test framework (e.g., cargo-test, pytest, vitest)"),
                ),
                (
                    "summary",
                    PropSpec::req_str("Concise factual summary of result"),
                ),
                (
                    "output_excerpt",
                    PropSpec::opt_str("Optional output excerpt (automatically redacted)"),
                ),
                (
                    "affected_files",
                    PropSpec::opt_str_array("Optional workspace files verified"),
                ),
                (
                    "artifact_refs",
                    PropSpec::opt_str_array(
                        "Optional workspace-relative test artifact paths (JUnit XML/TAP/JSON)",
                    ),
                ),
                (
                    "artifact_sha256",
                    PropSpec::opt_str("Optional 64-hex SHA-256 digest of captured artifact"),
                ),
            ],
        },
        ToolSpec {
            name: "verprax_get_completion_evidence",
            description: "Audit completion evidence separating independently corroborated (runtime_observed/artifact_correlated) runs from harness_reported runs, stale commits, uncovered changed files, and unverified contracts.",
            read_only: true,
            idempotent: true,
            props: vec![],
        },
        ToolSpec {
            name: "verprax_get_server_status",
            description: "Return pure-Rust zero-dependency MCP server diagnostics, WAL/snapshot store integrity, active workspace identity, and tool count.",
            read_only: true,
            idempotent: true,
            props: vec![],
        },
    ]
}

#[derive(Clone, Debug)]
pub struct AppContext {
    pub store: LocalStore,
    pub workspace_hint: Option<PathBuf>,
}

impl AppContext {
    pub fn resolve_active_profile(&self) -> Result<(String, WorkspaceProfile), String> {
        let (root, source) = resolve_workspace_root(self.workspace_hint.as_deref(), None, &[])
            .map_err(|e| e.to_string())?;
        let profile = profile_workspace(&root, &source).map_err(|e| e.to_string())?;
        let now = now_rfc3339();
        let ws_id = self
            .store
            .upsert_workspace(WorkspaceRecord {
                id: profile.workspace_id.clone(),
                slug: profile.workspace_slug.clone(),
                name: profile.name.clone(),
                root_path: profile.root_path.clone(),
                git_root: profile.git_root.clone(),
                git_branch: profile.git_branch.clone(),
                git_commit: profile.git_commit.clone(),
                languages: profile.languages.clone(),
                frameworks: profile.frameworks.clone(),
                monorepo_packages: profile.monorepo_packages.clone(),
                test_commands: profile.test_commands.clone(),
                allowed_replay_hosts: vec!["localhost".into(), "127.0.0.1".into()],
                retention_days: 30,
                last_indexed_at: now.clone(),
                created_at: now,
            })
            .map_err(|e| e.to_string())?;

        self.sync_and_evaluate_contracts(&ws_id, &root, &profile.contract_files);
        Ok((ws_id, profile))
    }

    pub fn sync_and_evaluate_contracts(&self, ws_id: &str, root: &Path, contract_files: &[String]) {
        let events = self.store.list_events(ws_id, 500);
        let verifications = self.store.list_verification_results(ws_id, 50);

        for rel in contract_files {
            if let Ok(raw_yaml) = read_safe_workspace_file(root, Path::new(rel)) {
                let report = parse_and_validate_contract(&raw_yaml);
                let (key, name, version, services, runtime_verified, req_statuses) =
                    match &report.parsed {
                        Some(doc) => {
                            let (rv, statuses) = if report.schema_valid {
                                evaluate_contract_against_runtime(doc, &events, &verifications)
                            } else {
                                (false, vec![])
                            };
                            (
                                doc.contract.id.clone(),
                                doc.contract.name.clone(),
                                doc.contract.version as i64,
                                doc.scope.services.clone(),
                                rv,
                                statuses,
                            )
                        }
                        None => (rel.clone(), rel.clone(), 1, vec![], false, vec![]),
                    };
                let cid = format!(
                    "ctr-{}",
                    &sha256_hex(format!("{ws_id}:{key}:{version}").as_bytes())[..12]
                );
                let _ = self.store.upsert_contract(&StoredContract {
                    id: cid,
                    workspace_id: ws_id.to_string(),
                    contract_key: key,
                    name,
                    version,
                    source_path: Some(rel.clone()),
                    raw_yaml,
                    schema_valid: report.schema_valid,
                    runtime_verified,
                    errors: report.errors,
                    warnings: report.warnings,
                    mapped_services: services,
                    requirement_statuses: req_statuses,
                    updated_at: now_rfc3339(),
                });
            }
        }
    }

    pub fn dispatch_tool(&self, name: &str, args: &Value) -> (bool, Value) {
        let tools = authoritative_tools();
        let Some(spec) = tools.iter().find(|t| t.name == name) else {
            return (
                true,
                vjson!({ "status": "error", "message": (format!("unknown tool '{name}'")) }),
            );
        };
        if let Err(errors) = validate_args(args, &spec.props) {
            return (
                true,
                vjson!({
                    "status": "invalid_arguments",
                    "tool": name,
                    "errors": errors
                }),
            );
        }

        let res = match name {
            "verprax_get_workspace_context" => self.tool_workspace_context(),
            "verprax_get_project_intelligence" => self.tool_project_intelligence(args),
            "verprax_get_relevant_context" => self.tool_relevant_context(args),
            "verprax_discover_behaviour" => self.tool_discover_behaviour(args),
            "verprax_get_workflow" => self.tool_get_workflow(args),
            "verprax_get_system_dependencies" => self.tool_system_dependencies(args),
            "verprax_search_behaviour_memory" => self.tool_search_memory(args),
            "verprax_search_runtime_evidence" => self.tool_search_runtime_evidence(args),
            "verprax_get_trace_details" => self.tool_trace_details(args),
            "verprax_find_related_failures" => self.tool_find_related_failures(args),
            "verprax_get_instrumentation_status" => self.tool_instrumentation_status(),
            "verprax_analyze_change" => self.tool_analyze_change(args, false),
            "verprax_get_affected_behaviours" => self.tool_analyze_change(args, true),
            "verprax_get_verification_plan" => self.tool_verification_plan(args),
            "verprax_find_regression_scenarios" => self.tool_find_regression_scenarios(args),
            "verprax_list_behaviour_contracts" => self.tool_list_contracts(),
            "verprax_get_behaviour_contract" => self.tool_get_contract(args),
            "verprax_validate_behaviour_contract" => self.tool_validate_contract(args),
            "verprax_propose_behaviour_contract" => self.tool_propose_contract(args),
            "verprax_propose_scenarios" => self.tool_propose_scenarios(args),
            "verprax_get_scenario_details" => self.tool_get_scenario_details(args),
            "verprax_validate_scenario" => self.tool_validate_scenario(args),
            "verprax_prepare_scenario_execution" => self.tool_prepare_scenario(args),
            "verprax_get_scenario_result" => self.tool_get_scenario_result(args),
            "verprax_investigate_failure" => self.tool_investigate_failure(args),
            "verprax_prepare_failure_reproduction" => self.tool_prepare_failure_repro(args),
            "verprax_compare_execution_results" => self.tool_compare_results(false),
            "verprax_get_regression_evidence" => self.tool_compare_results(true),
            "verprax_record_verification_result" => self.tool_record_verification(args),
            "verprax_get_completion_evidence" => self.tool_completion_evidence(),
            "verprax_get_server_status" => Ok(self.tool_server_status()),
            _ => Err(format!("unhandled tool '{name}'")),
        };

        match res {
            Ok((is_err, payload)) => (is_err, payload),
            Err(msg) => (true, vjson!({ "status": "error", "message": msg })),
        }
    }

    fn tool_workspace_context(&self) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let events = self.store.count_workspace_events(&ws_id);
        let vers = self.store.list_verification_results(&ws_id, 20);
        let contracts = self.store.list_contracts(&ws_id);
        let next = if profile.changed_files.is_empty() {
            "verprax_get_project_intelligence"
        } else {
            "verprax_analyze_change"
        };
        let limits: Vec<String> = if events == 0 {
            vec!["No live runtime OTLP traces recorded yet; context reflects repository manifests, git history, contracts, and recorded verifications.".into()]
        } else {
            vec![]
        };
        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": (profile.to_json()),
                "evidence_counts": {
                    "runtime_observed_events": events,
                    "contracts_indexed": (contracts.len()),
                    "contracts_runtime_verified": (contracts.iter().filter(|c| c.runtime_verified).count()),
                    "verification_records": (vers.len())
                },
                "limitations": limits,
                "next_recommended_action": next
            }),
        ))
    }

    fn tool_project_intelligence(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(20).clamp(1, 50) as usize;
        let query = args.get_str("query");
        let (ws_id, profile) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 500);
        let workflows = discover_workflows(&ws_id, &events);
        let memory = self.store.search_behaviour_memory(&ws_id, query, limit);
        let contracts = self.store.list_contracts(&ws_id);
        let vers = self.store.list_verification_results(&ws_id, limit);
        let files = find_relevant_workspace_files(
            Path::new(&profile.root_path),
            query.unwrap_or(""),
            limit,
        );
        let ctr_tuples: Vec<(String, String, bool, bool)> = contracts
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
            query,
            limit,
            &workflows,
            &memory,
            &ctr_tuples,
            &vers,
            &files,
        );
        let ranked_json: Vec<Value> = ranked.iter().map(|r| r.to_json()).collect();
        let env = UntrustedEvidenceEnvelope::wrap(
            if events.is_empty() {
                EvidenceClass::Inferred
            } else {
                EvidenceClass::RuntimeObserved
            },
            Value::Array(ranked_json),
            vec![],
        );
        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": { "id": (&ws_id), "slug": (&profile.workspace_slug) },
                "query": (query.map(String::from)),
                "ranking_algorithm": "bm25_stemmed",
                "limit_applied": limit,
                "result_count": (ranked.len()),
                "results": (env.to_json()),
                "next_recommended_action": "verprax_get_verification_plan"
            }),
        ))
    }

    fn tool_relevant_context(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(15).clamp(1, 50) as usize;
        let (ws_id, profile) = self.resolve_active_profile()?;
        let root = Path::new(&profile.root_path);
        let mut signals = Vec::new();
        let inspected = if let Some(fp) = args.get_str("file_path") {
            match read_safe_workspace_file(root, Path::new(fp)) {
                Ok(content) => {
                    let norm_fp = fp.replace('\\', "/");
                    let file_signals = audit_prompt_injection_signals(&content);
                    signals.extend(file_signals.clone());
                    let total_lines = content.lines().count();
                    let raw_excerpt = content
                        .lines()
                        .take(120)
                        .enumerate()
                        .map(|(i, l)| format!("{:>4}: {}", i + 1, l))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let (redacted_excerpt, redacted_kinds) = redact_text(&raw_excerpt);
                    let was_redacted = !redacted_kinds.is_empty();
                    let syms_raw = extract_file_symbols(&norm_fp, &content);
                    let syms_json: Vec<Value> = syms_raw.iter().map(|s| s.to_json()).collect();
                    let sym_report = find_symbol_references(root, &syms_raw, 25);
                    let callers_json: Vec<Value> =
                        sym_report.references.iter().map(|r| r.to_json()).collect();
                    let related_tests_json: Vec<Value> =
                        discover_related_tests(root, std::slice::from_ref(&norm_fp), 15)
                            .iter()
                            .map(|t| t.to_json())
                            .collect();
                    Some(vjson!({
                        "path": norm_fp,
                        "bytes": (content.len()),
                        "line_count": total_lines,
                        "truncated": (total_lines > 120),
                        "secrets_redacted": was_redacted,
                        "redacted_excerpt": redacted_excerpt,
                        "symbols": syms_json,
                        "callers": callers_json,
                        "related_tests": related_tests_json,
                        "prompt_injection_signals": file_signals,
                        "evidence_class": (EvidenceClass::Inferred.as_str())
                    }))
                }
                Err(e) => {
                    return Ok((
                        true,
                        vjson!({ "status": "blocked", "error": (e.to_string()) }),
                    ));
                }
            }
        } else {
            None
        };
        let q = args
            .get_str("query")
            .or_else(|| args.get_str("file_path"))
            .unwrap_or("");
        let files = find_relevant_workspace_files(root, q, limit);
        let hits: Vec<Value> = search_workspace_symbols_and_content(root, q, limit.min(12))
            .iter()
            .map(|h| {
                for sig in audit_prompt_injection_signals(&h.snippet) {
                    if !signals.contains(&sig) {
                        signals.push(sig);
                    }
                }
                h.to_json()
            })
            .collect();
        let memory: Vec<Value> = self
            .store
            .search_behaviour_memory(&ws_id, Some(q), limit)
            .iter()
            .map(BehaviourMemoryEntry::to_json)
            .collect();
        let contracts: Vec<Value> = self
            .store
            .list_contracts(&ws_id)
            .iter()
            .map(|c| {
                vjson!({
                    "key": (&c.contract_key), "name": (&c.name),
                    "schema_valid": (c.schema_valid), "runtime_verified": (c.runtime_verified)
                })
            })
            .collect();

        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": { "id": (&ws_id), "slug": (&profile.workspace_slug) },
                "inspected_file": inspected,
                "matching_files": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, Value::from(files), vec![]).to_json()),
                "code_hits": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, Value::Array(hits), signals).to_json()),
                "behaviour_memory": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, Value::Array(memory), vec![]).to_json()),
                "contracts": contracts
            }),
        ))
    }

    fn tool_discover_behaviour(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(20).clamp(1, 50) as usize;
        let q = args.get_str("query").unwrap_or("").to_ascii_lowercase();
        let (ws_id, profile) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 1000);
        let workflows: Vec<Value> = discover_workflows(&ws_id, &events)
            .into_iter()
            .filter(|w| {
                q.is_empty()
                    || w.name.to_ascii_lowercase().contains(&q)
                    || w.services
                        .iter()
                        .any(|s| s.to_ascii_lowercase().contains(&q))
            })
            .take(limit)
            .map(|w| w.to_json())
            .collect();
        let graph = build_behaviour_graph(&ws_id, &events);
        let anomalies: Vec<Value> = detect_runtime_anomalies(&ws_id, &events)
            .iter()
            .map(|a| a.to_json())
            .collect();
        let service_health: Vec<Value> = compute_service_health(&ws_id, &events)
            .iter()
            .map(|h| h.to_json())
            .collect();
        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": { "id": (&ws_id), "slug": (&profile.workspace_slug) },
                "evidence_class": (if events.is_empty() { EvidenceClass::Unknown.as_str() } else { EvidenceClass::RuntimeObserved.as_str() }),
                "workflows": workflows,
                "anomalies": anomalies,
                "service_health": service_health,
                "graph_summary": { "nodes": (graph.nodes.len()), "edges": (graph.edges.len()) }
            }),
        ))
    }

    fn tool_get_workflow(&self, args: &Value) -> Result<(bool, Value), String> {
        let (ws_id, _) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 1000);
        let needle = args.get_str("workflow").unwrap_or("").to_ascii_lowercase();
        let found = discover_workflows(&ws_id, &events).into_iter().find(|w| {
            needle.is_empty()
                || w.id.to_ascii_lowercase().contains(&needle)
                || w.name.to_ascii_lowercase().contains(&needle)
        });
        match found {
            Some(wf) => Ok((
                false,
                vjson!({ "status": "success", "workflow": (wf.to_json()) }),
            )),
            None => Ok((
                false,
                vjson!({
                    "status": "not_found",
                    "evidence_class": (EvidenceClass::Unknown.as_str()),
                    "message": "No observed runtime workflows match the requested filter."
                }),
            )),
        }
    }

    fn tool_system_dependencies(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(25).clamp(1, 50) as usize;
        let svc = args.get_str("service").unwrap_or("").to_ascii_lowercase();
        let (ws_id, profile) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 1000);
        let graph = build_behaviour_graph(&ws_id, &events);
        let cycles = detect_dependency_cycles(&graph);
        let health: Vec<Value> = compute_service_health(&ws_id, &events)
            .iter()
            .map(|h| h.to_json())
            .collect();
        let edges: Vec<Value> = graph
            .edges
            .iter()
            .filter(|e| {
                svc.is_empty()
                    || e.source.to_ascii_lowercase().contains(&svc)
                    || e.target.to_ascii_lowercase().contains(&svc)
            })
            .take(limit)
            .map(|e| e.to_json())
            .collect();
        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": { "id": (&ws_id) },
                "observed_edges": edges,
                "dependency_cycles": cycles,
                "service_health": health,
                "inferred_frameworks": (profile.frameworks),
                "monorepo_packages": (profile.monorepo_packages)
            }),
        ))
    }

    fn tool_search_memory(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(20).clamp(1, 50) as usize;
        let (ws_id, _) = self.resolve_active_profile()?;
        let entries: Vec<Value> = self
            .store
            .search_behaviour_memory(&ws_id, args.get_str("query"), limit)
            .iter()
            .map(BehaviourMemoryEntry::to_json)
            .collect();
        Ok((
            false,
            vjson!({
                "status": "success",
                "count": (entries.len()),
                "memory": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, Value::Array(entries), vec![]).to_json())
            }),
        ))
    }

    fn tool_search_runtime_evidence(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(20).clamp(1, 50) as usize;
        let q = args.get_str("query").unwrap_or("").to_ascii_lowercase();
        let st = args.get_str("status").unwrap_or("").to_ascii_lowercase();
        let (ws_id, _) = self.resolve_active_profile()?;
        let spans: Vec<Value> = self
            .store
            .list_events(&ws_id, 500)
            .into_iter()
            .filter(|e| st.is_empty() || e.status.as_str() == st)
            .filter(|e| {
                q.is_empty()
                    || e.service_name.to_ascii_lowercase().contains(&q)
                    || e.operation_name.to_ascii_lowercase().contains(&q)
                    || e.trace_id.to_ascii_lowercase().contains(&q)
            })
            .take(limit)
            .map(|e| e.to_json())
            .collect();
        let vers: Vec<Value> = self
            .store
            .list_verification_results(&ws_id, 50)
            .into_iter()
            .filter(|v| st.is_empty() || v.status.eq_ignore_ascii_case(&st))
            .filter(|v| {
                q.is_empty()
                    || v.command_or_scenario.to_ascii_lowercase().contains(&q)
                    || v.summary.to_ascii_lowercase().contains(&q)
            })
            .take(limit)
            .map(|v| v.to_json())
            .collect();
        Ok((
            false,
            vjson!({
                "status": "success",
                "runtime_events": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::RuntimeObserved, Value::Array(spans), vec![]).to_json()),
                "verification_runs": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::HarnessReported, Value::Array(vers), vec![]).to_json())
            }),
        ))
    }

    fn tool_trace_details(&self, args: &Value) -> Result<(bool, Value), String> {
        let trace_id = args.get_str("trace_id").unwrap_or("");
        let (ws_id, _) = self.resolve_active_profile()?;
        let events = self.store.get_trace_events(&ws_id, trace_id);
        match build_trace_timeline(trace_id, &events) {
            Some(tl) => {
                let mut op_counts: BTreeMap<String, usize> = BTreeMap::new();
                for sp in &tl.spans {
                    *op_counts
                        .entry(format!("{}:{}", sp.service_name, sp.normalized_operation))
                        .or_insert(0) += 1;
                }
                let mut repeated: Vec<(String, usize)> =
                    op_counts.into_iter().filter(|(_, c)| *c >= 4).collect();
                repeated.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let repeated_json: Vec<Value> = repeated
                    .into_iter()
                    .map(|(op, count)| vjson!({ "operation": op, "count": (count as i64) }))
                    .collect();
                let slowest_self = tl
                    .spans
                    .iter()
                    .max_by_key(|s| s.self_time_ms)
                    .map(|s| s.to_json());
                Ok((
                    false,
                    vjson!({
                        "status": "success",
                        "repeated_operations": repeated_json,
                        "slowest_self_time_span": slowest_self,
                        "timeline": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::RuntimeObserved, tl.to_json(), vec![]).to_json())
                    }),
                ))
            }
            None => Ok((
                false,
                vjson!({ "status": "not_found", "trace_id": trace_id, "span_count": 0 }),
            )),
        }
    }

    fn tool_find_related_failures(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(15).clamp(1, 50) as usize;
        let q = args.get_str("query").unwrap_or("");
        let (ws_id, _) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 500);
        let vers = self.store.list_verification_results(&ws_id, 50);
        let error_clusters: Vec<Value> = cluster_error_signatures(&events, &vers)
            .iter()
            .map(|c| c.to_json())
            .collect();
        let (err_evs, failed_vers) = correlate_failure_evidence(q, &events, &vers);
        let err_json: Vec<Value> = err_evs
            .into_iter()
            .take(limit)
            .map(|e| e.to_json())
            .collect();
        let ver_json: Vec<Value> = failed_vers
            .into_iter()
            .take(limit)
            .map(|v| v.to_json())
            .collect();
        Ok((
            false,
            vjson!({
                "status": "success",
                "error_clusters": error_clusters,
                "runtime_errors": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::RuntimeObserved, Value::Array(err_json), vec![]).to_json()),
                "failed_verifications": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::HarnessReported, Value::Array(ver_json), vec![]).to_json())
            }),
        ))
    }

    fn tool_instrumentation_status(&self) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let events = self.store.count_workspace_events(&ws_id);
        let contracts = self.store.list_contracts(&ws_id);
        let vers = self.store.list_verification_results(&ws_id, 50);
        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace_id": (&ws_id),
                "otel_sdk_detected_in_manifests": (profile.otel_detected),
                "runtime_observed_events": events,
                "contracts_indexed": (contracts.len()),
                "contracts_runtime_verified": (contracts.iter().filter(|c| c.runtime_verified).count()),
                "verification_records": (vers.len()),
                "otlp_ingestion_hint": "Launch with `verprax serve --otlp-bind 127.0.0.1:4318` (supports POST /v1/traces and POST /v1/logs) or run `verprax ingest --file traces.json`."
            }),
        ))
    }

    fn tool_analyze_change(
        &self,
        args: &Value,
        compact_view: bool,
    ) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let change_ref = args
            .get_str("change_ref")
            .map(String::from)
            .or_else(|| profile.git_branch.clone())
            .unwrap_or_else(|| "HEAD".into());
        let changed: Vec<String> = args
            .get_array("changed_files")
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.replace('\\', "/"))
                    .collect()
            })
            .unwrap_or_else(|| profile.changed_files.clone());

        let events = self.store.list_events(&ws_id, 1000);
        let workflows = discover_workflows(&ws_id, &events);
        let contracts = self.store.list_contracts(&ws_id);
        let contract_pairs: Vec<(String, Vec<String>)> = contracts
            .iter()
            .map(|c| (c.contract_key.clone(), c.mapped_services.clone()))
            .collect();
        let vers = self.store.list_verification_results(&ws_id, 50);
        let root = Path::new(&profile.root_path);

        let diff_stat = git_diff_stat(root);
        let modified_symbols_raw = modified_symbols_from_diff(root, &changed);
        let modified_symbols: Vec<Value> =
            modified_symbols_raw.iter().map(|s| s.to_json()).collect();
        let symbol_report = find_symbol_references(root, &modified_symbols_raw, 40);
        let sym_refs_json: Vec<Value> = symbol_report
            .references
            .iter()
            .map(|r| r.to_json())
            .collect();
        let blast_items = compute_blast_radius(root, &changed, 25);
        let blast_paths: Vec<String> = blast_items.iter().map(|b| b.path.clone()).collect();
        let blast_json: Vec<Value> = blast_items.iter().map(|b| b.to_json()).collect();
        let co_changes = mine_git_co_changes(root, &changed, 12);
        let co_json: Vec<Value> = co_changes.iter().map(|c| c.to_json()).collect();
        let hotspots_json: Vec<Value> = mine_git_hotspots(root, &changed, 12)
            .iter()
            .map(|h| h.to_json())
            .collect();
        let recent_commits_json: Vec<Value> = recent_commits_for_files(root, &changed, 8)
            .iter()
            .map(|c| c.to_json())
            .collect();
        let discovered_tests_json: Vec<Value> = discover_related_tests(root, &changed, 20)
            .iter()
            .map(|t| t.to_json())
            .collect();
        let targeted_cmds = infer_targeted_test_commands(root, &changed, &profile.test_commands);

        let assessment =
            assess_change_impact(&change_ref, &changed, &workflows, &contract_pairs, &vers);
        let unverified = contracts.iter().filter(|c| !c.runtime_verified).count();
        let risk = compute_change_risk(
            &changed,
            &blast_paths,
            co_changes.len(),
            assessment.affected_workflows.len(),
            assessment.historical_failures.len(),
            unverified,
        );

        if compact_view {
            return Ok((
                false,
                vjson!({
                    "status": "success",
                    "workspace": { "id": (&ws_id), "slug": (&profile.workspace_slug) },
                    "modified_symbols": modified_symbols,
                    "untested_modified_symbols": (symbol_report.untested_symbols),
                    "affected_services": (&assessment.affected_services),
                    "affected_workflows": (&assessment.affected_workflows),
                    "related_contracts": (&assessment.related_contracts),
                    "blast_radius_files": blast_paths,
                    "risk_level": (&risk.risk_level),
                    "risk_score": (risk.risk_score)
                }),
            ));
        }

        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": { "id": (&ws_id), "slug": (&profile.workspace_slug) },
                "git_diff_stat": diff_stat,
                "modified_symbols": modified_symbols,
                "symbol_references": sym_refs_json,
                "untested_modified_symbols": (symbol_report.untested_symbols),
                "blast_radius": blast_json,
                "git_co_change_hotspots": co_json,
                "churn_hotspots": hotspots_json,
                "recent_commits": recent_commits_json,
                "discovered_tests": discovered_tests_json,
                "risk_assessment": (risk.to_json()),
                "targeted_test_commands": targeted_cmds,
                "assessment": (assessment.to_json()),
                "next_recommended_action": "verprax_get_verification_plan"
            }),
        ))
    }

    fn tool_verification_plan(&self, args: &Value) -> Result<(bool, Value), String> {
        let query = args.get_str("query").unwrap_or("").to_ascii_lowercase();
        let (ws_id, profile) = self.resolve_active_profile()?;
        let root = Path::new(&profile.root_path);
        let vers = self.store.list_verification_results(&ws_id, 30);
        let contracts = self.store.list_contracts(&ws_id);
        let failed: Vec<Value> = vers
            .iter()
            .filter(|v| v.status == "failed")
            .filter(|v| {
                query.is_empty()
                    || v.command_or_scenario.to_ascii_lowercase().contains(&query)
                    || v.summary.to_ascii_lowercase().contains(&query)
            })
            .take(5)
            .map(VerificationRecord::to_json)
            .collect();
        let unverified: Vec<Value> = contracts
            .iter()
            .filter(|c| !c.runtime_verified)
            .filter(|c| {
                query.is_empty()
                    || c.contract_key.to_ascii_lowercase().contains(&query)
                    || c.name.to_ascii_lowercase().contains(&query)
            })
            .map(|c| vjson!({ "key": (&c.contract_key), "name": (&c.name), "schema_valid": (c.schema_valid) }))
            .collect();
        let discovered_tests: Vec<Value> = discover_related_tests(root, &profile.changed_files, 20)
            .iter()
            .map(|t| t.to_json())
            .collect();
        let modified_symbols_raw = modified_symbols_from_diff(root, &profile.changed_files);
        let sym_report = find_symbol_references(root, &modified_symbols_raw, 25);
        let flaky_tests: Vec<Value> = analyze_verification_stability(&vers)
            .into_iter()
            .filter(|s| s.classification == "flaky")
            .map(|s| s.to_json())
            .collect();
        let mut cmds =
            infer_targeted_test_commands(root, &profile.changed_files, &profile.test_commands);
        if cmds.is_empty() {
            cmds.push(
                "Run relevant unit/integration tests via your native harness shell tool".into(),
            );
        }
        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": { "id": (&ws_id), "changed_files": (&profile.changed_files) },
                "query_focus": (if query.is_empty() { None } else { Some(query) }),
                "preferred_execution_mode": "native_harness_tools",
                "recommended_commands": cmds,
                "discovered_tests": discovered_tests,
                "untested_modified_symbols": (sym_report.untested_symbols),
                "flaky_tests_to_stabilize": flaky_tests,
                "historical_failures_to_retest": failed,
                "unverified_contracts": unverified,
                "post_execution_instruction": "Run tests via native harness tools (or `verprax verify -- <cmd>` locally), then call verprax_record_verification_result with real exit_code, summary, and any workspace JUnit XML/TAP/JSON artifact path for independent corroboration."
            }),
        ))
    }

    fn tool_find_regression_scenarios(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(20).clamp(1, 50) as usize;
        let q = args.get_str("query").unwrap_or("").to_ascii_lowercase();
        let (ws_id, _) = self.resolve_active_profile()?;
        let scenarios: Vec<Value> = self
            .store
            .list_scenarios(&ws_id)
            .into_iter()
            .filter(|s| {
                q.is_empty()
                    || s.title.to_ascii_lowercase().contains(&q)
                    || s.source_workflow.to_ascii_lowercase().contains(&q)
                    || s.category.to_ascii_lowercase().contains(&q)
            })
            .take(limit)
            .map(|s| s.to_json())
            .collect();
        Ok((
            false,
            vjson!({ "status": "success", "scenarios": scenarios }),
        ))
    }

    fn tool_list_contracts(&self) -> Result<(bool, Value), String> {
        let (ws_id, _) = self.resolve_active_profile()?;
        let contracts = self.store.list_contracts(&ws_id);
        let list: Vec<Value> = contracts
            .iter()
            .map(|c| {
                let reqs: Vec<Value> = c.requirement_statuses.iter().map(|r| r.to_json()).collect();
                vjson!({
                    "id": (&c.id), "key": (&c.contract_key), "name": (&c.name),
                    "version": (c.version), "source_path": (c.source_path.clone()),
                    "schema_valid": (c.schema_valid), "runtime_verified": (c.runtime_verified),
                    "requirement_statuses": reqs,
                    "errors": (&c.errors), "warnings": (&c.warnings)
                })
            })
            .collect();
        Ok((
            false,
            vjson!({ "status": "success", "count": (list.len()), "contracts": list }),
        ))
    }

    fn tool_get_contract(&self, args: &Value) -> Result<(bool, Value), String> {
        let q = args.get_str("contract").unwrap_or("").to_ascii_lowercase();
        let (ws_id, _) = self.resolve_active_profile()?;
        let found = self.store.list_contracts(&ws_id).into_iter().find(|c| {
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
            Some(c) => {
                let sigs = audit_prompt_injection_signals(&c.raw_yaml);
                Ok((
                    false,
                    vjson!({
                        "status": "success",
                        "contract": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Declared, c.to_json(), sigs).to_json())
                    }),
                ))
            }
            None => Ok((
                false,
                vjson!({ "status": "not_found", "message": "No matching Reality Contract found." }),
            )),
        }
    }

    fn tool_validate_contract(&self, args: &Value) -> Result<(bool, Value), String> {
        let raw = args.get_str("raw_yaml").unwrap_or("");
        let report = parse_and_validate_contract(raw);
        Ok((false, report.to_json()))
    }

    fn tool_propose_contract(&self, args: &Value) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 500);
        let workflows = discover_workflows(&ws_id, &events);
        let yaml = synthesize_contract_yaml(
            &profile.workspace_slug,
            args.get_str("workflow"),
            &workflows,
        );
        Ok((
            false,
            vjson!({
                "status": "draft_candidate",
                "evidence_class": (EvidenceClass::Declared.as_str()),
                "runtime_verified": false,
                "synthesized_from_traces": (!workflows.is_empty()),
                "candidate_yaml": yaml
            }),
        ))
    }

    fn tool_propose_scenarios(&self, args: &Value) -> Result<(bool, Value), String> {
        let q = args.get_str("query").unwrap_or("").to_ascii_lowercase();
        let (ws_id, profile) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 500);
        let workflows = discover_workflows(&ws_id, &events);
        let contracts = self.store.list_contracts(&ws_id);
        let vers = self.store.list_verification_results(&ws_id, 25);

        let mut defs = Vec::new();
        for wf in workflows.iter().take(5) {
            defs.extend(generate_deterministic_scenarios(wf));
        }
        for ctr in &contracts {
            if let Some(doc) = parse_and_validate_contract(&ctr.raw_yaml).parsed {
                defs.extend(generate_contract_scenarios(&doc));
            }
        }
        defs.extend(generate_failure_reproduction_scenarios(&vers));

        if !q.is_empty() {
            defs.retain(|d| {
                d.title.to_ascii_lowercase().contains(&q)
                    || d.source_workflow.to_ascii_lowercase().contains(&q)
            });
        }

        let mut saved = Vec::new();
        for d in defs.into_iter().take(25) {
            let stored = StoredScenario {
                id: d.id,
                workspace_id: ws_id.clone(),
                title: d.title,
                category: d.category.as_str().into(),
                source_workflow: d.source_workflow,
                target_environment: "local".into(),
                risk_level: d.risk_level,
                evidence_class: d.evidence_class,
                steps: d.steps,
                assertions: d.assertions,
                prohibited: d.prohibited_side_effects,
                last_run_status: None,
                created_at: now_rfc3339(),
            };
            let _ = self.store.upsert_scenario(&stored);
            saved.push(stored.to_json());
        }

        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": (&profile.workspace_slug),
                "proposed_count": (saved.len()),
                "scenarios": saved,
                "note": "Use verprax_prepare_scenario_execution to obtain safe non-production harness execution steps."
            }),
        ))
    }

    fn tool_get_scenario_details(&self, args: &Value) -> Result<(bool, Value), String> {
        let (ws_id, _) = self.resolve_active_profile()?;
        let scenarios = self.store.list_scenarios(&ws_id);
        let found = match args.get_str("scenario_id") {
            Some(id) => scenarios.into_iter().find(|s| s.id == id),
            None => scenarios.into_iter().next(),
        };
        match found {
            Some(sc) => Ok((
                false,
                vjson!({ "status": "success", "scenario": (sc.to_json()) }),
            )),
            None => Ok((
                false,
                vjson!({ "status": "not_found", "message": "Scenario not found." }),
            )),
        }
    }

    fn tool_validate_scenario(&self, args: &Value) -> Result<(bool, Value), String> {
        let env = args.get_str("environment").unwrap_or("local");
        if !verprax_domain::EnvironmentKind::parse(env).allows_active_execution() {
            return Ok((
                true,
                vjson!({
                    "status": "blocked",
                    "allowed": false,
                    "reason": "Production environments are read-only by default."
                }),
            ));
        }
        let allowlist = vec!["localhost".to_string(), "127.0.0.1".to_string()];
        let target = args.get_str("target_url").unwrap_or("");
        match validate_replay_target_url(target, &allowlist) {
            Ok(norm) => Ok((
                false,
                vjson!({ "status": "valid", "allowed": true, "environment": env, "normalized_url": norm }),
            )),
            Err(e) => Ok((
                true,
                vjson!({ "status": "blocked", "allowed": false, "reason": (e.to_string()) }),
            )),
        }
    }

    fn tool_prepare_scenario(&self, args: &Value) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let scenario_id = args.get_str("scenario_id").unwrap_or("");
        let env = args.get_str("environment").unwrap_or("local");
        let scenarios = self.store.list_scenarios(&ws_id);
        let found = scenarios
            .iter()
            .find(|s| s.id == scenario_id || s.title.eq_ignore_ascii_case(scenario_id));
        let prep = match found {
            Some(s) => prepare_scenario_for_harness(
                &s.id,
                &s.title,
                env,
                &s.risk_level,
                &s.steps,
                &s.assertions,
                &s.prohibited,
                &profile.test_commands,
            ),
            None => prepare_scenario_for_harness(
                scenario_id,
                &format!("Custom scenario: {scenario_id}"),
                env,
                "medium",
                &["Reproduce target workflow in isolated local/test sandbox".into()],
                &["Verify expected status and zero unintended side effects".into()],
                &["No production mutations or unredacted secrets".into()],
                &profile.test_commands,
            ),
        };
        let blocked = prep.status == "blocked_production_readonly";
        Ok((blocked, prep.to_json()))
    }

    fn tool_get_scenario_result(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(15).clamp(1, 50) as usize;
        let (ws_id, _) = self.resolve_active_profile()?;
        let mut results = self.store.list_verification_results(&ws_id, limit);
        if let Some(sid) = args.get_str("scenario_id") {
            results.retain(|r| r.command_or_scenario.contains(sid) || r.id == sid);
        }
        let json: Vec<Value> = results.iter().map(VerificationRecord::to_json).collect();
        Ok((false, vjson!({ "status": "success", "results": json })))
    }

    fn tool_investigate_failure(&self, args: &Value) -> Result<(bool, Value), String> {
        let limit = args.get_u64("limit").unwrap_or(15).clamp(1, 50) as usize;
        let q = args.get_str("query").unwrap_or("");
        let (ws_id, profile) = self.resolve_active_profile()?;
        let root = Path::new(&profile.root_path);
        let events = self.store.list_events(&ws_id, 500);
        let vers = self.store.list_verification_results(&ws_id, 40);
        let (err_evs, failed_vers) = correlate_failure_evidence(q, &events, &vers);
        let files = find_relevant_workspace_files(root, q, limit);
        let hits = search_workspace_symbols_and_content(root, q, limit.min(12));
        let hit_tuples: Vec<(String, usize, f64)> = hits
            .iter()
            .map(|h| (h.path.clone(), h.line, h.score))
            .collect();
        let hyps_raw =
            rank_root_cause_hypotheses(&hit_tuples, &failed_vers, &err_evs, &profile.changed_files);
        let top_files: Vec<String> = hyps_raw
            .iter()
            .take(5)
            .map(|h| h.candidate_file.clone())
            .collect();
        let hyps: Vec<Value> = hyps_raw.iter().map(|h| h.to_json()).collect();
        let anomalies: Vec<Value> = detect_runtime_anomalies(&ws_id, &events)
            .iter()
            .map(|a| a.to_json())
            .collect();
        let error_clusters: Vec<Value> = cluster_error_signatures(&events, &vers)
            .iter()
            .map(|c| c.to_json())
            .collect();
        let recent_commits: Vec<Value> = recent_commits_for_files(root, &top_files, 6)
            .iter()
            .map(|c| c.to_json())
            .collect();
        let memory: Vec<Value> = self
            .store
            .search_behaviour_memory(&ws_id, Some(q), 10)
            .iter()
            .map(BehaviourMemoryEntry::to_json)
            .collect();
        let err_json: Vec<Value> = err_evs
            .into_iter()
            .take(limit)
            .map(|e| e.to_json())
            .collect();
        let fver_json: Vec<Value> = failed_vers
            .into_iter()
            .take(limit)
            .map(|v| v.to_json())
            .collect();
        let hits_json: Vec<Value> = hits.iter().map(|h| h.to_json()).collect();

        Ok((
            false,
            vjson!({
                "status": "success",
                "query": q,
                "root_cause_hypotheses": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, Value::Array(hyps), vec![]).to_json()),
                "error_clusters": error_clusters,
                "runtime_anomalies": anomalies,
                "recent_commits_for_candidates": recent_commits,
                "code_hits": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, Value::Array(hits_json), vec![]).to_json()),
                "runtime_error_spans": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::RuntimeObserved, Value::Array(err_json), vec![]).to_json()),
                "failed_verifications": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::HarnessReported, Value::Array(fver_json), vec![]).to_json()),
                "related_memory": (UntrustedEvidenceEnvelope::wrap(EvidenceClass::Inferred, Value::Array(memory), vec![]).to_json()),
                "candidate_files": files,
                "next_recommended_action": "verprax_prepare_failure_reproduction"
            }),
        ))
    }

    fn tool_prepare_failure_repro(&self, args: &Value) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let steps: Vec<String> = if let Some(tid) = args.get_str("trace_id") {
            let events = self.store.get_trace_events(&ws_id, tid);
            if let Some(tl) = build_trace_timeline(tid, &events) {
                let mut s: Vec<String> = tl
                    .spans
                    .iter()
                    .map(|sp| {
                        format!(
                            "Trigger {}:{} ({}ms, status={})",
                            sp.service_name,
                            sp.operation_name,
                            sp.duration_ms,
                            sp.status.as_str()
                        )
                    })
                    .collect();
                if let Some(rc) = tl.root_cause_error_span {
                    s.push(format!(
                        "Inspect root-cause leaf error span: {}:{} ({}ms)",
                        rc.service_name, rc.operation_name, rc.duration_ms
                    ));
                }
                s
            } else {
                vec![format!(
                    "Trace '{tid}' was not found; reproduce in isolated local/test sandbox."
                )]
            }
        } else {
            vec![
                format!("Isolate symptom '{}' in local/test sandbox", args.get_str("query").unwrap_or("reported failure")),
                "Write a minimal failing unit/integration test reproducing the issue".into(),
                "Run via native harness tools and record failing baseline with verprax_record_verification_result".into(),
            ]
        };
        Ok((
            false,
            vjson!({
                "status": "prepared",
                "safety": "non_production_only",
                "reproduction_steps": steps,
                "recommended_test_commands": (profile.test_commands)
            }),
        ))
    }

    fn tool_compare_results(&self, regressions_only: bool) -> Result<(bool, Value), String> {
        let (ws_id, _) = self.resolve_active_profile()?;
        let events = self.store.list_events(&ws_id, 1000);
        let findings = compare_chronological_events(&ws_id, &events);
        let vers = self.store.list_verification_results(&ws_id, 50);
        let passed = vers.iter().filter(|v| v.status == "passed").count();
        let failed = vers.iter().filter(|v| v.status == "failed").count();
        let findings_json: Vec<Value> = findings.iter().map(|f| f.to_json()).collect();
        let new_clusters: Vec<Value> = cluster_error_signatures(&events, &vers)
            .into_iter()
            .filter(|c| c.classification == "new_regression")
            .map(|c| c.to_json())
            .collect();
        let stability: Vec<Value> = analyze_verification_stability(&vers)
            .iter()
            .map(|s| s.to_json())
            .collect();

        if regressions_only {
            let failing_vers: Vec<Value> = vers
                .iter()
                .filter(|v| v.status == "failed")
                .take(10)
                .map(VerificationRecord::to_json)
                .collect();
            return Ok((
                false,
                vjson!({
                    "status": "success",
                    "regression_count": (findings_json.len() + new_clusters.len()),
                    "findings": findings_json,
                    "new_error_clusters": new_clusters,
                    "verification_stability": stability,
                    "recent_failed_verifications": failing_vers
                }),
            ));
        }

        Ok((
            false,
            vjson!({
                "status": "success",
                "window_strategy": "chronological_whole_traces",
                "workflow_drift_findings": findings_json,
                "new_error_clusters": new_clusters,
                "verification_stability": stability,
                "verification_comparison": {
                    "total_recorded": (vers.len()),
                    "passed": passed,
                    "failed": failed
                }
            }),
        ))
    }

    fn tool_record_verification(&self, args: &Value) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let cmd = args
            .get_str("command_or_scenario")
            .unwrap_or("")
            .to_string();
        let mut status = args
            .get_str("status")
            .unwrap_or("inconclusive")
            .to_ascii_lowercase();
        let raw_summary = args.get_str("summary").unwrap_or("");
        let raw_output = args.get_str("output_excerpt").unwrap_or("");

        let mut map = BTreeMap::new();
        map.insert("summary".into(), Value::from(raw_summary));
        if !raw_output.is_empty() {
            map.insert("output".into(), Value::from(raw_output));
        }
        let (redacted_map, redacted_fields) = redact_attributes(&map, &RedactionPolicy::default());
        let (clean_summary, _) = redact_text(
            redacted_map
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or(""),
        );
        let clean_output: String = redacted_map
            .get("output")
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(4000)
            .collect();

        let artifacts: Vec<String> = args
            .get_array("artifact_refs")
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default();
        let claimed_sha = args
            .get_str("artifact_sha256")
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());

        let root = Path::new(&profile.root_path);
        let mut warnings = Vec::new();
        let mut security_rejected = false;
        let mut parsed_artifacts = Vec::new();

        for art in &artifacts {
            match verify_and_parse_artifact(root, Path::new(art)) {
                Ok(parsed) => parsed_artifacts.push(parsed),
                Err(verprax_domain::DomainError::Unauthorized(m)) => {
                    security_rejected = true;
                    warnings.push(format!("Rejected artifact '{art}': {m}"));
                }
                Err(_) => {}
            }
        }

        let mut total_tests: Option<usize> = None;
        let mut failed_tests: Option<usize> = None;
        let mut failing_names: Vec<String> = Vec::new();
        for p in &parsed_artifacts {
            if let Some(t) = p.tests_total {
                *total_tests.get_or_insert(0) += t;
            }
            if let Some(f) = p.tests_failed {
                *failed_tests.get_or_insert(0) += f;
            }
            for n in &p.failing_test_names {
                if !failing_names.contains(n) && failing_names.len() < 25 {
                    failing_names.push(n.clone());
                }
            }
        }

        let (mut evidence_class, verified_sha, verification_status) = if artifacts.is_empty() {
            (EvidenceClass::HarnessReported, None, "none")
        } else if !parsed_artifacts.is_empty() {
            if let Some(ref claim) = claimed_sha {
                if parsed_artifacts.iter().any(|p| &p.sha256 == claim) {
                    (
                        EvidenceClass::ArtifactCorrelated,
                        Some(claim.clone()),
                        "verified_on_disk",
                    )
                } else {
                    warnings.push("Claimed artifact_sha256 did not match on-disk digest; downgraded to harness_reported.".into());
                    (EvidenceClass::HarnessReported, None, "sha256_mismatch")
                }
            } else {
                (
                    EvidenceClass::ArtifactCorrelated,
                    Some(parsed_artifacts[0].sha256.clone()),
                    "verified_on_disk",
                )
            }
        } else if security_rejected {
            (
                EvidenceClass::HarnessReported,
                None,
                "rejected_secret_or_outside_workspace",
            )
        } else if let Some(ref claim) = claimed_sha
            && is_valid_sha256_hex(claim)
        {
            warnings.push("Artifact not found on local disk; stored caller-supplied 64-hex SHA-256 as unverified_external_ref.".into());
            (
                EvidenceClass::ArtifactCorrelated,
                Some(claim.clone()),
                "unverified_external_ref",
            )
        } else {
            warnings.push("Artifact not found on disk and no valid SHA-256 provided; stored as harness_reported.".into());
            (
                EvidenceClass::HarnessReported,
                None,
                "unverified_external_ref",
            )
        };

        // Independently catch forged "passed" claims when a verified on-disk test artifact reports failures
        // OR when the reported process exit_code is non-zero.
        let exit_code_val = args.get_i64("exit_code").map(|x| x as i32);
        let mut claim_contradicted = false;
        let mut artifact_mismatch = false;
        if status == "passed" && failed_tests.unwrap_or(0) > 0 {
            status = "failed".into();
            claim_contradicted = true;
            artifact_mismatch = true;
            evidence_class = EvidenceClass::ArtifactCorrelated;
            warnings.push(format!(
                "CONTRADICTION DETECTED: Caller claimed 'passed', but on-disk artifact reported {} failing test(s) ({}). Status forced to 'failed'.",
                failed_tests.unwrap_or(0),
                failing_names.join(", ")
            ));
        }
        if let Some(code) = exit_code_val
            && code != 0
            && args
                .get_str("status")
                .is_some_and(|s| s.eq_ignore_ascii_case("passed"))
        {
            status = "failed".into();
            claim_contradicted = true;
            warnings.push(format!(
                "CONTRADICTION DETECTED: Caller claimed 'passed', but exit_code={code} is non-zero. Status forced to 'failed'."
            ));
        }

        let affected_files: Vec<String> = args
            .get_array("affected_files")
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(|s| s.replace('\\', "/"))
                    .collect()
            })
            .unwrap_or_else(|| profile.changed_files.clone());

        let record = VerificationRecord {
            id: short_id("ver"),
            workspace_id: ws_id.clone(),
            source: if evidence_class == EvidenceClass::ArtifactCorrelated {
                "artifact_corroborated".into()
            } else {
                "harness_test".into()
            },
            command_or_scenario: cmd.clone(),
            working_directory: Some(profile.root_path.clone()),
            test_framework: args.get_str("test_framework").map(String::from),
            status: status.clone(),
            exit_code: exit_code_val,
            duration_ms: args.get_i64("duration_ms").unwrap_or(0).max(0),
            git_branch: profile.git_branch.clone(),
            git_commit: profile.git_commit.clone(),
            summary: clean_summary.clone(),
            redacted_output: clean_output,
            affected_files,
            artifact_refs: artifacts,
            artifact_sha256: verified_sha.clone(),
            artifact_tests_total: total_tests,
            artifact_tests_failed: failed_tests,
            failing_test_names: failing_names.clone(),
            evidence_class,
            recorded_at: now_rfc3339(),
        };

        let record_id = self.record_verification_and_learn(
            &ws_id,
            &profile,
            &record,
            "mcp-harness",
            vjson!({
                "evidence_class": (evidence_class.as_str()),
                "artifact_verification_status": verification_status,
                "claim_contradicted": claim_contradicted,
                "redacted_fields_count": (redacted_fields.len())
            }),
        )?;

        let result_status = if artifact_mismatch {
            "recorded_as_failed_artifact_mismatch"
        } else if claim_contradicted {
            "recorded_as_failed_exit_code_mismatch"
        } else {
            "recorded"
        };

        Ok((
            claim_contradicted,
            vjson!({
                "status": result_status,
                "effective_status": (&status),
                "claim_contradicted": claim_contradicted,
                "verification_id": record_id,
                "evidence_class": (evidence_class.as_str()),
                "independently_verified": (evidence_class.is_independently_verified()),
                "artifact_verification_status": verification_status,
                "verified_artifact_sha256": verified_sha,
                "artifact_tests_total": (total_tests.map(|x| x as i64)),
                "artifact_tests_failed": (failed_tests.map(|x| x as i64)),
                "failing_test_names": failing_names,
                "artifact_warnings": warnings,
                "redacted_fields": redacted_fields,
                "next_recommended_action": (if status == "failed" { "verprax_investigate_failure" } else { "verprax_get_completion_evidence" })
            }),
        ))
    }

    pub fn record_verification_and_learn(
        &self,
        ws_id: &str,
        profile: &WorkspaceProfile,
        record: &VerificationRecord,
        actor: &str,
        audit_meta: Value,
    ) -> Result<String, String> {
        let record_id = self
            .store
            .record_verification_result(record)
            .map_err(|e| e.to_string())?;
        let cmd_hash = sha256_hex(format!("{ws_id}:{}", record.command_or_scenario).as_bytes());
        let fail_id = format!("mem-fail-{}", &cmd_hash[..10]);
        let fix_id = format!("mem-fix-{}", &cmd_hash[..10]);
        if record.status == "failed" {
            let _ = self.store.upsert_behaviour_memory(&BehaviourMemoryEntry {
                id: fail_id,
                workspace_id: ws_id.to_string(),
                kind: "failure_pattern".into(),
                title: format!("Verification failed: {}", record.command_or_scenario),
                summary: record.summary.clone(),
                evidence_class: record.evidence_class,
                evidence_refs: vec![record_id.clone()],
                confidence: "high".into(),
                stale: false,
                updated_at: now_rfc3339(),
            });
        } else if record.status == "passed" {
            let _ = self.store.upsert_behaviour_memory(&BehaviourMemoryEntry {
                id: fail_id,
                workspace_id: ws_id.to_string(),
                kind: "resolved_failure".into(),
                title: format!("Resolved failure: {}", record.command_or_scenario),
                summary: format!("Later verified passing in {record_id}: {}", record.summary),
                evidence_class: record.evidence_class,
                evidence_refs: vec![record_id.clone()],
                confidence: "medium".into(),
                stale: true,
                updated_at: now_rfc3339(),
            });
            let _ = self.store.upsert_behaviour_memory(&BehaviourMemoryEntry {
                id: fix_id,
                workspace_id: ws_id.to_string(),
                kind: "verified_fix".into(),
                title: format!("Verified passing: {}", record.command_or_scenario),
                summary: record.summary.clone(),
                evidence_class: record.evidence_class,
                evidence_refs: vec![record_id.clone()],
                confidence: if record.evidence_class.is_independently_verified() {
                    "high".into()
                } else {
                    "medium".into()
                },
                stale: false,
                updated_at: now_rfc3339(),
            });
        }

        // Re-evaluate Reality Contracts immediately with the new evidence!
        self.sync_and_evaluate_contracts(
            ws_id,
            Path::new(&profile.root_path),
            &profile.contract_files,
        );

        let _ = self.store.record_audit(
            Some(ws_id),
            actor,
            "verification:record",
            &record_id,
            &record.status,
            audit_meta,
        );
        Ok(record_id)
    }

    fn tool_completion_evidence(&self) -> Result<(bool, Value), String> {
        let (ws_id, profile) = self.resolve_active_profile()?;
        let root = Path::new(&profile.root_path);
        let vers = self.store.list_verification_results(&ws_id, 50);
        let contracts = self.store.list_contracts(&ws_id);
        let event_list = self.store.list_events(&ws_id, 1000);
        let events = self.store.count_workspace_events(&ws_id);

        let mut cur_passed = Vec::new();
        let mut stale_passed = Vec::new();
        for v in vers.iter().filter(|v| v.status == "passed") {
            match (&profile.git_commit, &v.git_commit) {
                (Some(cur), Some(rec)) if cur != rec => stale_passed.push(v),
                _ => cur_passed.push(v),
            }
        }
        let covered: HashSet<String> = cur_passed
            .iter()
            .flat_map(|v| v.affected_files.iter().map(|f| f.replace('\\', "/")))
            .collect();
        let uncovered: Vec<String> = profile
            .changed_files
            .iter()
            .filter(|f| !covered.contains(&f.replace('\\', "/")))
            .cloned()
            .collect();

        let failed_refs: Vec<&VerificationRecord> =
            vers.iter().filter(|v| v.status == "failed").collect();
        let anomalies = detect_runtime_anomalies(&ws_id, &event_list);
        let stability = analyze_verification_stability(&vers);
        let error_clusters = cluster_error_signatures(&event_list, &vers);
        let modified_symbols_raw = modified_symbols_from_diff(root, &profile.changed_files);
        let sym_report = find_symbol_references(root, &modified_symbols_raw, 25);
        let receipt_chain = self.store.verify_receipt_chain();
        let mut ship_readiness = evaluate_ship_readiness(
            &profile.changed_files,
            &uncovered,
            &sym_report.untested_symbols,
            &cur_passed,
            stale_passed.len(),
            &failed_refs,
            &contracts,
            &anomalies,
            &stability,
            &error_clusters,
            events,
        );
        if !receipt_chain.ok {
            ship_readiness.verdict = "blocked".into();
            ship_readiness.readiness_score = 0;
            ship_readiness.blockers.insert(
                0,
                format!(
                    "TAMPER DETECTED in execution receipt hash chain (verification_id={:?}): {}",
                    receipt_chain.tampered_verification_id,
                    receipt_chain
                        .reason
                        .as_deref()
                        .unwrap_or("integrity check failed")
                ),
            );
        }
        ship_readiness.proof_checklist.push(vjson!({
            "check": "receipt_hash_chain_intact",
            "passed": (receipt_chain.ok),
            "evidence": (format!("{} sealed receipt(s)", receipt_chain.receipt_count))
        }));

        let corr: Vec<Value> = cur_passed
            .iter()
            .filter(|v| v.evidence_class.is_independently_verified())
            .map(|v| v.to_json())
            .collect();
        let self_rep: Vec<Value> = cur_passed
            .iter()
            .filter(|v| v.evidence_class == EvidenceClass::HarnessReported)
            .map(|v| v.to_json())
            .collect();
        let stale_json: Vec<Value> = stale_passed.iter().map(|v| v.to_json()).collect();
        let failed: Vec<Value> = failed_refs.iter().map(|v| v.to_json()).collect();
        let stability_json: Vec<Value> = stability.iter().map(|s| s.to_json()).collect();
        let new_clusters_json: Vec<Value> = error_clusters
            .iter()
            .filter(|c| c.classification == "new_regression")
            .map(|c| c.to_json())
            .collect();
        let unverified_contracts: Vec<String> = contracts
            .iter()
            .filter(|c| !c.runtime_verified)
            .map(|c| c.contract_key.clone())
            .collect();

        let coverage_complete = failed.is_empty() && !cur_passed.is_empty() && uncovered.is_empty();
        let mut limits = Vec::new();
        if corr.is_empty() && events == 0 {
            limits.push("Passing checks are harness_reported only; run `verprax verify -- <cmd>`, attach JUnit/TAP/JSON artifact files, or ingest OTLP traces for independent corroboration.".into());
        }
        if !stale_passed.is_empty() {
            limits.push(format!(
                "{} passing verification(s) belong to older git commits.",
                stale_passed.len()
            ));
        }
        if !uncovered.is_empty() {
            limits.push(format!(
                "{} changed file(s) are not covered by any passing verification on current HEAD.",
                uncovered.len()
            ));
        }
        let next = if !failed.is_empty() {
            "verprax_investigate_failure"
        } else if !coverage_complete {
            "verprax_get_verification_plan"
        } else {
            "ready_to_report_evidence"
        };

        let has_passing = !cur_passed.is_empty() && failed.is_empty();
        let independently_corroborated = (!corr.is_empty() || events > 0) && failed.is_empty();
        Ok((
            false,
            vjson!({
                "status": "success",
                "workspace": {
                    "id": (&ws_id), "slug": (&profile.workspace_slug),
                    "git_branch": (profile.git_branch.clone()), "git_commit": (profile.git_commit.clone()),
                    "changed_files": (&profile.changed_files)
                },
                "ship_readiness": (ship_readiness.to_json()),
                "receipt_chain": (receipt_chain.to_json()),
                "verification_stability": stability_json,
                "new_error_clusters": new_clusters_json,
                "provenance": {
                    "runtime_observed_events": events,
                    "artifact_correlated_passed": corr,
                    "harness_reported_passed": self_rep,
                    "stale_commit_verifications": stale_json,
                    "failing_verifications": failed,
                    "unverified_declared_contracts": unverified_contracts
                },
                "uncovered_changed_files": uncovered,
                "coverage_complete": coverage_complete,
                "has_passing_verification": has_passing,
                "independently_corroborated": independently_corroborated,
                "limitations": limits,
                "next_recommended_action": next
            }),
        ))
    }

    pub fn tool_server_status(&self) -> (bool, Value) {
        let diag = self.store.diagnostics();
        let ws = self.resolve_active_profile().ok().map(|(id, p)| {
            vjson!({
                "id": id,
                "slug": (&p.workspace_slug),
                "root_path": (&p.root_path),
                "discovery_source": (&p.discovery_source)
            })
        });
        (
            false,
            vjson!({
                "status": "ready",
                "server": SERVER_NAME,
                "version": SERVER_VERSION,
                "repository": REPOSITORY_URL,
                "runtime": "pure_rust_std_zero_deps",
                "external_dependencies": 0,
                "unsafe_code": "forbidden",
                "tools_registered": AUTHORITATIVE_TOOL_COUNT,
                "store": (diag.to_json()),
                "active_workspace": ws
            }),
        )
    }
}
