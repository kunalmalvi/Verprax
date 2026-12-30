use crate::tools::{
    AUTHORITATIVE_TOOL_COUNT, AppContext, SERVER_NAME, SERVER_VERSION, authoritative_tools,
};
use std::io::{self, BufRead, Write};
use std::net::SocketAddr;
use verprax_core::crypto::constant_time_eq;
use verprax_core::http::{HttpRequest, HttpResponse, ServerHandle, spawn_http_server};
use verprax_core::json::Value;
use verprax_core::log;
use verprax_core::vjson;
use verprax_domain::EventStatus;
use verprax_intelligence::{
    build_behaviour_graph, compare_chronological_events, discover_workflows,
};
use verprax_telemetry::ensure_loopback_bind;

const SERVER_INSTRUCTIONS: &str =
    include_str!("../../../agent-integration/shared/server-instructions.md");

const SUPPORTED_VERSIONS: &[&str] = &["2026-07-28", "2025-06-18", "2025-03-26", "2024-11-05"];
const DEFAULT_VERSION: &str = "2025-06-18";
const MAX_HTTP_BODY: usize = 4 * 1024 * 1024;

/// Runs the pure-Rust host-managed STDIO JSON-RPC 2.0 MCP server.
/// Keeps stdout strictly clean JSON-RPC; all diagnostics go to stderr.
pub fn run_stdio_server(ctx: &AppContext) -> io::Result<()> {
    log::info(&format!(
        "Starting {SERVER_NAME} v{SERVER_VERSION} (STDIO, pure Rust std, 0 deps, {AUTHORITATIVE_TOOL_COUNT} tools)"
    ));
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut line = String::new();

    loop {
        line.clear();
        let n = reader.read_line(&mut line)?;
        if n == 0 {
            break; // EOF
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.len() > MAX_HTTP_BODY {
            let err = rpc_error(Value::Null, -32600, "JSON-RPC frame exceeds 4 MiB limit");
            writeln!(writer, "{}", err.to_json_string())?;
            writer.flush()?;
            continue;
        }

        if let Some(resp) = handle_raw_json_rpc(ctx, trimmed) {
            writeln!(writer, "{}", resp.to_json_string())?;
            writer.flush()?;
        }
    }
    Ok(())
}

/// Starts the stateless loopback Streamable HTTP MCP server (`/mcp`, `/healthz`, `/.well-known/mcp.json`).
/// Rejects cross-origin DNS-rebinding `Origin` headers; requires Bearer token if bound non-loopback.
pub fn start_http_mcp_server(
    addr: SocketAddr,
    ctx: AppContext,
    allow_non_loopback: bool,
    auth_token: Option<String>,
) -> io::Result<ServerHandle> {
    ensure_loopback_bind(&addr, allow_non_loopback)
        .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;

    if !addr.ip().is_loopback() && auth_token.as_deref().unwrap_or("").trim().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "refusing non-loopback HTTP MCP bind without --auth-token or VERPRAX_AUTH_TOKEN",
        ));
    }

    spawn_http_server(addr, MAX_HTTP_BODY, 8, move |req: HttpRequest| {
        if let Some(origin) = req.header("origin")
            && !is_loopback_origin(origin)
            && !allow_non_loopback
        {
            return HttpResponse::json(
                403,
                &vjson!({ "error": "cross-origin browser request denied (loopback only)" })
                    .to_json_string(),
            );
        }

        if req.method == "GET" && req.path == "/healthz" {
            return HttpResponse::json(
                200,
                &vjson!({
                    "status": "ok",
                    "server": SERVER_NAME,
                    "version": SERVER_VERSION,
                    "runtime": "pure_rust_std_zero_deps",
                    "tools": AUTHORITATIVE_TOOL_COUNT
                })
                .to_json_string(),
            );
        }

        if req.method == "GET" && req.path == "/.well-known/mcp.json" {
            return HttpResponse::json(
                200,
                &vjson!({
                    "name": SERVER_NAME,
                    "version": SERVER_VERSION,
                    "mode": "headless_local_first",
                    "runtime": "pure_rust_std_zero_deps",
                    "primaryTransport": "stdio",
                    "statelessHttp": true,
                    "serverInstructionsSupported": true,
                    "protocolVersions": (SUPPORTED_VERSIONS.iter().map(|s| s.to_string()).collect::<Vec<_>>()),
                    "endpoint": "/mcp"
                })
                .to_json_string(),
            );
        }

        if req.path != "/mcp" {
            return HttpResponse::json(404, &vjson!({ "error": "not found" }).to_json_string());
        }

        if let Some(ref expected) = auth_token
            && !expected.trim().is_empty()
        {
            let ok = req
                .header("authorization")
                .and_then(|h| h.strip_prefix("Bearer "))
                .is_some_and(|tok| {
                    constant_time_eq(tok.trim().as_bytes(), expected.trim().as_bytes())
                });
            if !ok {
                return HttpResponse::json(
                    401,
                    &vjson!({ "error": "unauthorized: valid Bearer token required" })
                        .to_json_string(),
                )
                .with_header("www-authenticate", "Bearer realm=\"Verprax MCP\"");
            }
        }

        if req.method != "POST" {
            return HttpResponse::json(
                405,
                &vjson!({ "error": "stateless MCP HTTP expects POST /mcp" }).to_json_string(),
            );
        }

        let body_str = match std::str::from_utf8(&req.body) {
            Ok(s) => s,
            Err(_) => {
                return HttpResponse::json(
                    400,
                    &rpc_error(Value::Null, -32700, "invalid UTF-8 JSON").to_json_string(),
                );
            }
        };

        match handle_raw_json_rpc(&ctx, body_str) {
            Some(resp) => HttpResponse::json(200, &resp.to_json_string()),
            None => HttpResponse::empty(202),
        }
    })
}

fn is_loopback_origin(origin: &str) -> bool {
    let lower = origin.trim().to_ascii_lowercase();
    let Some((scheme, rest)) = lower.split_once("://") else {
        return false;
    };
    if scheme != "http" && scheme != "https" {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if let Some(after_bracket) = authority.strip_prefix('[') {
        let Some((host, tail)) = after_bracket.split_once(']') else {
            return false;
        };
        return host == "::1" && (tail.is_empty() || is_valid_port_suffix(tail));
    }
    let (host, port_tail) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if !matches!(host, "localhost" | "127.0.0.1") {
        return false;
    }
    port_tail.is_none_or(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

fn is_valid_port_suffix(tail: &str) -> bool {
    tail.strip_prefix(':')
        .is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

pub fn handle_raw_json_rpc(ctx: &AppContext, raw: &str) -> Option<Value> {
    let parsed = match Value::parse(raw) {
        Ok(v) => v,
        Err(e) => return Some(rpc_error(Value::Null, -32700, &format!("Parse error: {e}"))),
    };

    if let Some(batch) = parsed.as_array() {
        let mut responses = Vec::new();
        for item in batch {
            if let Some(resp) = handle_single_message(ctx, item) {
                responses.push(resp);
            }
        }
        if responses.is_empty() {
            None
        } else {
            Some(Value::Array(responses))
        }
    } else {
        handle_single_message(ctx, &parsed)
    }
}

fn handle_single_message(ctx: &AppContext, msg: &Value) -> Option<Value> {
    let id = msg.get("id").cloned();
    let Some(method) = msg.get_str("method") else {
        // Ignore stray responses or invalid notifications without id
        return id.map(|req_id| rpc_error(req_id, -32600, "missing JSON-RPC 'method'"));
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);

    // Notifications carry no `id` and expect no reply
    let req_id = id?;

    let result = match method {
        "initialize" => {
            let requested = params.get_str("protocolVersion").unwrap_or(DEFAULT_VERSION);
            let negotiated = if SUPPORTED_VERSIONS.contains(&requested) {
                requested
            } else {
                DEFAULT_VERSION
            };
            Ok(vjson!({
                "protocolVersion": negotiated,
                "capabilities": {
                    "tools": { "listChanged": false },
                    "resources": { "subscribe": false, "listChanged": false },
                    "prompts": { "listChanged": false }
                },
                "serverInfo": {
                    "name": SERVER_NAME,
                    "version": SERVER_VERSION
                },
                "instructions": SERVER_INSTRUCTIONS
            }))
        }
        "ping" => Ok(Value::object()),
        "tools/list" => {
            let tools: Vec<Value> = authoritative_tools()
                .iter()
                .map(|t| t.to_mcp_json())
                .collect();
            Ok(vjson!({ "tools": tools }))
        }
        "tools/call" => {
            let Some(name) = params.get_str("name") else {
                return Some(rpc_error(req_id, -32602, "missing 'name' in tools/call"));
            };
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            let (is_error, payload) = ctx.dispatch_tool(name, &args);
            Ok(vjson!({
                "content": [{ "type": "text", "text": (payload.to_json_pretty()) }],
                "structuredContent": payload,
                "isError": is_error
            }))
        }
        "resources/list" => Ok(vjson!({ "resources": (resource_catalog()) })),
        "resources/read" => {
            let Some(uri) = params.get_str("uri") else {
                return Some(rpc_error(req_id, -32602, "missing 'uri' in resources/read"));
            };
            read_workspace_resource(ctx, uri)
        }
        "prompts/list" => Ok(vjson!({ "prompts": (prompt_catalog()) })),
        "prompts/get" => {
            let Some(name) = params.get_str("name") else {
                return Some(rpc_error(req_id, -32602, "missing 'name' in prompts/get"));
            };
            let prompt_args = params.get("arguments").cloned().unwrap_or(Value::Null);
            get_workflow_prompt(name, &prompt_args)
        }
        other => Err((-32601, format!("Method not found: {other}"))),
    };

    Some(match result {
        Ok(val) => vjson!({
            "jsonrpc": "2.0",
            "id": req_id,
            "result": val
        }),
        Err((code, msg)) => rpc_error(req_id, code, &msg),
    })
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    vjson!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn resource_catalog() -> Vec<Value> {
    [
        (
            "verprax://workspace/overview",
            "Workspace Overview",
            "Active workspace profile, stack, git state, and evidence counts",
        ),
        (
            "verprax://workspace/behaviour",
            "Workspace Behaviour",
            "Observed normalized workflows and persistent behaviour memory",
        ),
        (
            "verprax://workspace/dependencies",
            "System Dependencies",
            "Typed behaviour graph nodes/edges with error counts and latency",
        ),
        (
            "verprax://workspace/failures",
            "Workspace Failures",
            "Historical runtime error spans and failed verification runs",
        ),
        (
            "verprax://workspace/contracts",
            "Reality Contracts",
            "Indexed Reality Contracts with live requirement verification status",
        ),
        (
            "verprax://workspace/regressions",
            "Regression Evidence",
            "Chronological whole-trace behavioural drift comparison",
        ),
        (
            "verprax://workspace/verification",
            "Verification Evidence",
            "Recorded verification runs with provenance classification",
        ),
    ]
    .into_iter()
    .map(|(uri, name, desc)| {
        vjson!({
            "uri": uri,
            "name": name,
            "description": desc,
            "mimeType": "application/json"
        })
    })
    .collect()
}

fn read_workspace_resource(ctx: &AppContext, uri: &str) -> Result<Value, (i64, String)> {
    let (ws_id, profile) = ctx.resolve_active_profile().map_err(|e| (-32603, e))?;
    let events = ctx.store.list_events(&ws_id, 500);
    let contracts = ctx.store.list_contracts(&ws_id);
    let vers = ctx.store.list_verification_results(&ws_id, 50);
    let memory = ctx.store.search_behaviour_memory(&ws_id, None, 30);

    let body = match uri {
        "verprax://workspace/overview" => vjson!({
            "workspace": (profile.to_json()),
            "runtime_observed_events": (events.len()),
            "contracts": (contracts.len()),
            "verifications": (vers.len())
        }),
        "verprax://workspace/behaviour" => vjson!({
            "workspace_id": (&ws_id),
            "workflows": (discover_workflows(&ws_id, &events).iter().map(|w| w.to_json()).collect::<Vec<_>>()),
            "service_health": (verprax_intelligence::compute_service_health(&ws_id, &events).iter().map(|h| h.to_json()).collect::<Vec<_>>()),
            "anomalies": (verprax_intelligence::detect_runtime_anomalies(&ws_id, &events).iter().map(|a| a.to_json()).collect::<Vec<_>>()),
            "memory": (memory.iter().map(|m| m.to_json()).collect::<Vec<_>>())
        }),
        "verprax://workspace/dependencies" => {
            let graph = build_behaviour_graph(&ws_id, &events);
            let cycles = verprax_intelligence::detect_dependency_cycles(&graph);
            vjson!({
                "graph": (graph.to_json()),
                "dependency_cycles": cycles
            })
        }
        "verprax://workspace/failures" => vjson!({
            "error_clusters": (verprax_intelligence::cluster_error_signatures(&events, &vers).iter().map(|c| c.to_json()).collect::<Vec<_>>()),
            "runtime_errors": (events.iter().filter(|e| e.status != EventStatus::Success).take(25).map(|e| e.to_json()).collect::<Vec<_>>()),
            "failed_verifications": (vers.iter().filter(|v| v.status == "failed").map(|v| v.to_json()).collect::<Vec<_>>())
        }),
        "verprax://workspace/contracts" => vjson!({
            "contracts": (contracts.iter().map(|c| c.to_json()).collect::<Vec<_>>())
        }),
        "verprax://workspace/regressions" => vjson!({
            "findings": (compare_chronological_events(&ws_id, &events).iter().map(|f| f.to_json()).collect::<Vec<_>>()),
            "error_clusters": (verprax_intelligence::cluster_error_signatures(&events, &vers).iter().filter(|c| c.classification == "new_regression").map(|c| c.to_json()).collect::<Vec<_>>()),
            "verification_stability": (verprax_intelligence::analyze_verification_stability(&vers).iter().map(|s| s.to_json()).collect::<Vec<_>>())
        }),
        "verprax://workspace/verification" => vjson!({
            "verification_stability": (verprax_intelligence::analyze_verification_stability(&vers).iter().map(|s| s.to_json()).collect::<Vec<_>>()),
            "verifications": (vers.iter().map(|v| v.to_json()).collect::<Vec<_>>())
        }),
        _ => return Err((-32002, format!("Unknown Verprax resource URI: {uri}"))),
    };

    Ok(vjson!({
        "contents": [{
            "uri": uri,
            "mimeType": "application/json",
            "text": (body.to_json_pretty())
        }]
    }))
}

fn prompt_catalog() -> Vec<Value> {
    vec![
        vjson!({ "name": "understand_project", "description": "Discover workspace structure, contracts, memory, and test commands", "arguments": [] }),
        vjson!({
            "name": "investigate_bug",
            "description": "Correlate a reported bug with runtime errors, failed verifications, and ranked root-cause hypotheses",
            "arguments": [{ "name": "symptom", "description": "Error message, failing test, or bug symptom", "required": true }]
        }),
        vjson!({ "name": "review_code_change", "description": "Analyze active git changes against symbols, blast radius, co-changes, workflows, and contracts", "arguments": [] }),
        vjson!({ "name": "identify_regressions", "description": "Compare chronological execution windows to surface regressions", "arguments": [] }),
        vjson!({ "name": "verify_feature", "description": "Generate a verification plan, run native tests, record evidence with artifact corroboration", "arguments": [] }),
        vjson!({ "name": "reproduce_failure", "description": "Prepare safe non-production reproduction steps for an observed failure", "arguments": [] }),
        vjson!({ "name": "explain_workflow", "description": "Inspect an observed workflow, critical path, and service dependencies with provenance", "arguments": [] }),
    ]
}

fn get_workflow_prompt(name: &str, args: &Value) -> Result<Value, (i64, String)> {
    let symptom = args.get_str("symptom").unwrap_or("reported issue");
    let instruction = match name {
        "understand_project" => "Call verprax_get_workspace_context and verprax_get_project_intelligence to summarize architecture, contracts, known failures, and test commands without asking for project IDs.".to_string(),
        "investigate_bug" => format!("Investigate '{symptom}' by calling verprax_investigate_failure first, inspecting matching traces with verprax_get_trace_details, and preparing reproduction steps via verprax_prepare_failure_reproduction."),
        "review_code_change" => "Call verprax_analyze_change and verprax_get_verification_plan to evaluate modified symbols, blast radius, git co-changes, workflows, Reality Contracts, and verification gaps.".to_string(),
        "identify_regressions" => "Call verprax_compare_execution_results and verprax_get_regression_evidence to identify confirmed or potential regressions.".to_string(),
        "verify_feature" => "Call verprax_get_verification_plan, execute the recommended tests using your native harness tools, submit actual results and artifacts to verprax_record_verification_result, and verify completion via verprax_get_completion_evidence.".to_string(),
        "reproduce_failure" => "Call verprax_find_related_failures and verprax_prepare_failure_reproduction to obtain safe non-production reproduction steps.".to_string(),
        "explain_workflow" => "Call verprax_discover_behaviour, verprax_get_workflow, and verprax_get_system_dependencies to explain the workflow, critical path, and dependencies with explicit provenance.".to_string(),
        other => return Err((-32602, format!("Unknown prompt '{other}'"))),
    };

    Ok(vjson!({
        "description": (format!("Verprax autonomous workflow: {name}")),
        "messages": [{
            "role": "user",
            "content": { "type": "text", "text": instruction }
        }]
    }))
}
