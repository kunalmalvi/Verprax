mod mcp;
mod tools;

use mcp::{run_stdio_server, start_http_mcp_server};
use std::collections::HashSet;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;
use tools::{AUTHORITATIVE_TOOL_COUNT, AppContext, REPOSITORY_URL, SERVER_NAME, SERVER_VERSION};
use verprax_core::json::Value;
use verprax_core::log;
use verprax_core::vjson;
use verprax_installation::{HarnessTarget, install_harness, uninstall_harness};
use verprax_security::RedactionPolicy;
use verprax_store::LocalStore;
use verprax_telemetry::{
    ingest_otlp_batch, parse_otlp_json_payload, parse_otlp_logs_payload, start_otlp_receiver,
};
use verprax_workspace::{profile_workspace, resolve_workspace_root};

fn print_help() {
    println!(
        "verprax {SERVER_VERSION} — Zero-Dependency Pure-Rust Autonomous Runtime Intelligence MCP Server

USAGE:
    verprax [COMMAND] [OPTIONS]

COMMANDS:
    serve       Start headless MCP server (default: STDIO transport)
                  --transport <stdio|http>
                  --bind <ADDR>              (default: 127.0.0.1:8090)
                  --workspace <PATH>
                  --otlp-bind <ADDR>         (e.g., 127.0.0.1:4318)
                  --auth-token <TOKEN>       (or VERPRAX_AUTH_TOKEN env)
                  --data-dir <PATH>          (or VERPRAX_DATA_DIR env)
                  --allow-non-loopback
    install     Safely install MCP config + marked guidance into an AI harness
                  --harness <claude-code|codex|cursor|windsurf|gemini-cli|vscode|generic>
                  --workspace <PATH>
                  --binary <PATH>
                  --dry-run
    uninstall   Remove only Verprax-owned config entries and marked sections
                  --harness <NAME>
                  --workspace <PATH>
                  --dry-run
    doctor      Run deep integrity, workspace, and readiness diagnostics
                  --workspace <PATH>
                  --data-dir <PATH>
    ingest      Ingest an OTLP/HTTP JSON trace or log file directly into local store
                  --file <PATH>
                  --workspace <PATH>
                  --env <NAME>               (default: local)
                  --data-dir <PATH>
    analyze     Run full change-impact, symbol, blast-radius, and risk analysis from CLI
                  --workspace <PATH>
                  --query <TEXT>
                  --data-dir <PATH>
    backup      Create a CRC32-checksummed snapshot backup (refuses overwrite)
                  --output <PATH>
                  --data-dir <PATH>
    restore     Verify CRC32 + invariants and atomically restore a snapshot backup
                  --input <PATH>
                  --data-dir <PATH>
    prune       Prune expired raw telemetry while preserving contracts and memory
                  --retention-days <N>       (default: 30)
                  --workspace <PATH>
                  --data-dir <PATH>
    version     Print version and zero-dependency summary
    help        Print this help message"
    );
}

fn take_opt_value(args: &[String], i: &mut usize, flag: &str) -> Result<String, String> {
    if *i + 1 >= args.len() {
        return Err(format!("flag '{flag}' requires a value"));
    }
    *i += 1;
    Ok(args[*i].clone())
}

fn main() -> ExitCode {
    log::init_from_env();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return run(vec!["serve".into()]);
    }
    match args[0].as_str() {
        "--help" | "-h" | "help" => {
            print_help();
            ExitCode::SUCCESS
        }
        "--version" | "-V" | "version" => {
            println!(
                "verprax {SERVER_VERSION} (pure Rust std, 0 external deps, 0 unsafe, {AUTHORITATIVE_TOOL_COUNT} MCP tools, {REPOSITORY_URL})"
            );
            ExitCode::SUCCESS
        }
        _ => run(args),
    }
}

fn run(args: Vec<String>) -> ExitCode {
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: &[String]) -> Result<(), String> {
    let cmd = args[0].as_str();
    let rest = &args[1..];

    match cmd {
        "serve" => cmd_serve(rest),
        "install" => cmd_install(rest),
        "uninstall" => cmd_uninstall(rest),
        "doctor" => cmd_doctor(rest),
        "ingest" => cmd_ingest(rest),
        "analyze" => cmd_analyze(rest),
        "backup" => cmd_backup(rest),
        "restore" => cmd_restore(rest),
        "prune" => cmd_prune(rest),
        other => Err(format!(
            "unknown subcommand '{other}' (run `verprax --help`)"
        )),
    }
}

fn cmd_serve(args: &[String]) -> Result<(), String> {
    let mut transport = "stdio".to_string();
    let mut bind = "127.0.0.1:8090".to_string();
    let mut workspace: Option<PathBuf> = None;
    let mut otlp_bind: Option<String> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut auth_token: Option<String> = std::env::var("VERPRAX_AUTH_TOKEN").ok();
    let mut allow_non_loopback = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--transport" => transport = take_opt_value(args, &mut i, "--transport")?,
            "--bind" => bind = take_opt_value(args, &mut i, "--bind")?,
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--otlp-bind" => otlp_bind = Some(take_opt_value(args, &mut i, "--otlp-bind")?),
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            "--auth-token" => auth_token = Some(take_opt_value(args, &mut i, "--auth-token")?),
            "--allow-non-loopback" => allow_non_loopback = true,
            other => return Err(format!("unknown flag for serve: '{other}'")),
        }
        i += 1;
    }

    let store =
        LocalStore::open_local(data_dir).map_err(|e| format!("failed opening store: {e}"))?;
    let ctx = AppContext {
        store: store.clone(),
        workspace_hint: workspace.clone(),
    };

    let _otlp_handle = if let Some(addr_raw) = otlp_bind {
        let otlp_addr: SocketAddr = addr_raw
            .parse()
            .map_err(|e| format!("invalid --otlp-bind address '{addr_raw}': {e}"))?;
        let (ws_id, _) = ctx.resolve_active_profile()?;
        let handle = start_otlp_receiver(otlp_addr, store, ws_id, allow_non_loopback)
            .map_err(|e| format!("failed starting OTLP receiver: {e}"))?;
        log::info(&format!(
            "OTLP/HTTP receiver listening on http://{}/v1/traces and /v1/logs",
            handle.local_addr()
        ));
        Some(handle)
    } else {
        None
    };

    if transport.eq_ignore_ascii_case("stdio") {
        run_stdio_server(&ctx).map_err(|e| format!("STDIO server error: {e}"))
    } else if transport.eq_ignore_ascii_case("http") {
        let http_addr: SocketAddr = bind
            .parse()
            .map_err(|e| format!("invalid --bind address '{bind}': {e}"))?;
        let mut handle = start_http_mcp_server(http_addr, ctx, allow_non_loopback, auth_token)
            .map_err(|e| format!("failed starting HTTP MCP server: {e}"))?;
        log::info(&format!(
            "Stateless MCP Streamable HTTP listening on http://{}/mcp",
            handle.local_addr()
        ));
        let alive = Arc::new(AtomicBool::new(true));
        while alive.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(250));
        }
        handle.stop();
        Ok(())
    } else {
        Err(format!(
            "unsupported --transport '{transport}' (expected stdio or http)"
        ))
    }
}

fn cmd_install(args: &[String]) -> Result<(), String> {
    let mut harness = "claude-code".to_string();
    let mut workspace: Option<PathBuf> = None;
    let mut binary: Option<String> = None;
    let mut dry_run = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--harness" => harness = take_opt_value(args, &mut i, "--harness")?,
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--binary" => binary = Some(take_opt_value(args, &mut i, "--binary")?),
            "--dry-run" => dry_run = true,
            other => return Err(format!("unknown flag for install: '{other}'")),
        }
        i += 1;
    }

    let target = HarnessTarget::parse(&harness)?;
    let (root, _) =
        resolve_workspace_root(workspace.as_deref(), None, &[]).map_err(|e| e.to_string())?;
    let report = install_harness(&root, target, binary.as_deref(), dry_run)?;
    println!("{}", report.to_json().to_json_pretty());
    Ok(())
}

fn cmd_uninstall(args: &[String]) -> Result<(), String> {
    let mut harness = "claude-code".to_string();
    let mut workspace: Option<PathBuf> = None;
    let mut dry_run = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--harness" => harness = take_opt_value(args, &mut i, "--harness")?,
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--dry-run" => dry_run = true,
            other => return Err(format!("unknown flag for uninstall: '{other}'")),
        }
        i += 1;
    }

    let target = HarnessTarget::parse(&harness)?;
    let (root, _) =
        resolve_workspace_root(workspace.as_deref(), None, &[]).map_err(|e| e.to_string())?;
    let report = uninstall_harness(&root, target, dry_run)?;
    println!("{}", report.to_json().to_json_pretty());
    Ok(())
}

fn cmd_doctor(args: &[String]) -> Result<(), String> {
    let mut workspace: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            other => return Err(format!("unknown flag for doctor: '{other}'")),
        }
        i += 1;
    }

    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let diag = store.diagnostics();
    let ws = resolve_workspace_root(workspace.as_deref(), None, &[])
        .ok()
        .and_then(|(p, src)| profile_workspace(&p, &src).ok());

    let report = vjson!({
        "server": SERVER_NAME,
        "version": SERVER_VERSION,
        "repository": REPOSITORY_URL,
        "runtime": "pure_rust_std_zero_deps",
        "external_dependencies": 0,
        "unsafe_code": "forbidden",
        "mode": "headless_local_mcp",
        "primary_transport": "stdio",
        "secondary_transport": "streamable_http_stateless",
        "tools_registered": AUTHORITATIVE_TOOL_COUNT,
        "store": (diag.to_json()),
        "workspace_detected": (ws.map(|p| p.to_json())),
        "external_services_required": false
    });
    println!("{}", report.to_json_pretty());
    Ok(())
}

fn cmd_ingest(args: &[String]) -> Result<(), String> {
    let mut file: Option<PathBuf> = None;
    let mut workspace: Option<PathBuf> = None;
    let mut env_name = "local".to_string();
    let mut data_dir: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--file" => file = Some(PathBuf::from(take_opt_value(args, &mut i, "--file")?)),
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--env" => env_name = take_opt_value(args, &mut i, "--env")?,
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            other => return Err(format!("unknown flag for ingest: '{other}'")),
        }
        i += 1;
    }

    let path = file.ok_or_else(|| "ingest requires --file <PATH>".to_string())?;
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("failed reading '{}': {e}", path.display()))?;
    let payload = Value::parse(&raw).map_err(|e| e.to_string())?;

    let mut records = parse_otlp_json_payload(&payload)?;
    records.extend(parse_otlp_logs_payload(&payload)?);

    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let ctx = AppContext {
        store: store.clone(),
        workspace_hint: workspace,
    };
    let (ws_id, _) = ctx.resolve_active_profile()?;
    let mut seen = HashSet::new();
    let report = ingest_otlp_batch(
        &ws_id,
        &env_name,
        records,
        &mut seen,
        &RedactionPolicy::default(),
    );
    let persisted = store
        .insert_telemetry_events(&ws_id, &env_name, &report.accepted)
        .map_err(|e| e.to_string())?;
    // Re-evaluate contracts immediately against newly ingested traces
    let _ = ctx.resolve_active_profile();

    println!(
        "{}",
        vjson!({
            "status": "ingested",
            "workspace_id": ws_id,
            "environment": env_name,
            "persisted": persisted,
            "deduplicated": (report.deduplicated_count),
            "redacted_fields": (report.redacted_field_count),
            "errors": (report.errors)
        })
        .to_json_pretty()
    );
    Ok(())
}

fn cmd_analyze(args: &[String]) -> Result<(), String> {
    let mut workspace: Option<PathBuf> = None;
    let mut query: Option<String> = None;
    let mut data_dir: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--query" => query = Some(take_opt_value(args, &mut i, "--query")?),
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            other => return Err(format!("unknown flag for analyze: '{other}'")),
        }
        i += 1;
    }

    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let ctx = AppContext {
        store,
        workspace_hint: workspace,
    };
    let (_, result) = if let Some(q) = query {
        ctx.dispatch_tool("verprax_investigate_failure", &vjson!({ "query": q }))
    } else {
        ctx.dispatch_tool("verprax_analyze_change", &Value::object())
    };
    println!("{}", result.to_json_pretty());
    Ok(())
}

fn cmd_backup(args: &[String]) -> Result<(), String> {
    let mut output: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--output" => output = Some(PathBuf::from(take_opt_value(args, &mut i, "--output")?)),
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            other => return Err(format!("unknown flag for backup: '{other}'")),
        }
        i += 1;
    }
    let out = output.ok_or_else(|| "backup requires --output <PATH>".to_string())?;
    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    store.backup_to_path(&out).map_err(|e| e.to_string())?;
    println!(
        "{}",
        vjson!({
            "status": "backed_up",
            "source_dir": (store.data_dir_display()),
            "destination": (out.to_string_lossy().replace('\\', "/"))
        })
        .to_json_pretty()
    );
    Ok(())
}

fn cmd_restore(args: &[String]) -> Result<(), String> {
    let mut input: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--input" => input = Some(PathBuf::from(take_opt_value(args, &mut i, "--input")?)),
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            other => return Err(format!("unknown flag for restore: '{other}'")),
        }
        i += 1;
    }
    let inp = input.ok_or_else(|| "restore requires --input <PATH>".to_string())?;
    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let diag = store.restore_from_path(&inp).map_err(|e| e.to_string())?;
    println!(
        "{}",
        vjson!({
            "status": "restored",
            "store": (diag.to_json())
        })
        .to_json_pretty()
    );
    Ok(())
}

fn cmd_prune(args: &[String]) -> Result<(), String> {
    let mut retention_days: i64 = 30;
    let mut workspace: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--retention-days" => {
                retention_days = take_opt_value(args, &mut i, "--retention-days")?
                    .parse()
                    .map_err(|_| "--retention-days must be an integer".to_string())?;
            }
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            other => return Err(format!("unknown flag for prune: '{other}'")),
        }
        i += 1;
    }
    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let (root, src) =
        resolve_workspace_root(workspace.as_deref(), None, &[]).map_err(|e| e.to_string())?;
    let profile = profile_workspace(&root, &src).map_err(|e| e.to_string())?;
    let deleted = store
        .prune_expired_telemetry(&profile.workspace_id, retention_days)
        .map_err(|e| e.to_string())?;
    println!(
        "{}",
        vjson!({
            "status": "pruned",
            "workspace_id": (&profile.workspace_id),
            "retention_days": retention_days,
            "deleted_events": deleted
        })
        .to_json_pretty()
    );
    Ok(())
}
