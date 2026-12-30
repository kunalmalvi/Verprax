mod mcp;
mod tools;

use mcp::{run_stdio_server, start_http_mcp_server};
use std::collections::HashSet;
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use tools::{AUTHORITATIVE_TOOL_COUNT, AppContext, REPOSITORY_URL, SERVER_NAME, SERVER_VERSION};
use verprax_core::crypto::{sha256_hex, short_id};
use verprax_core::json::Value;
use verprax_core::log;
use verprax_core::time::now_rfc3339;
use verprax_core::vjson;
use verprax_domain::{EvidenceClass, VerificationRecord};
use verprax_installation::{HarnessTarget, install_harness, uninstall_harness};
use verprax_security::{RedactionPolicy, redact_text};
use verprax_store::LocalStore;
use verprax_telemetry::{
    RecorderConfig, ingest_otlp_batch, parse_otlp_json_payload, parse_otlp_logs_payload,
    start_flight_recorder, start_otlp_receiver,
};
use verprax_workspace::artifacts::{
    parse_cargo_text_output, parse_json_test_report, parse_junit_xml, parse_tap,
};
use verprax_workspace::{profile_workspace, resolve_workspace_root};

fn print_help() {
    println!(
        "verprax {SERVER_VERSION} — Zero-Dependency Pure-Rust Live Runtime Flight Recorder & Proof Engine

USAGE:
    verprax [COMMAND] [OPTIONS]

COMMANDS:
    check       Plain-English safety & readiness report (safe to ship or not?)
                  --workspace <PATH>
                  --data-dir <PATH>
                  --json                     (optional raw JSON output for scripts/CI)
    serve       Start headless MCP server (default: STDIO transport)
                  --transport <stdio|http>
                  --bind <ADDR>              (default: 127.0.0.1:8090)
                  --workspace <PATH>
                  --otlp-bind <ADDR>         (e.g., 127.0.0.1:4318)
                  --auth-token <TOKEN>       (or VERPRAX_AUTH_TOKEN env)
                  --data-dir <PATH>          (or VERPRAX_DATA_DIR env)
                  --allow-non-loopback
    record      Start a zero-SDK loopback HTTP/1.1 flight recorder reverse proxy
                  --listen <ADDR>            (default: 127.0.0.1:9000)
                  --upstream <ADDR>          (required, e.g., 127.0.0.1:3000)
                  --service <NAME>           (default: app)
                  --env <NAME>               (default: local; production blocked)
                  --workspace <PATH>
                  --data-dir <PATH>
                  --max-requests <N>         (optional; stops cleanly after N requests)
                  --allow-non-loopback
    receipt     Verify tamper-evident SHA-256 hash-chained execution receipts
                  verify [--data-dir <PATH>]
    install     Safely install MCP config + marked guidance into an AI harness
                  --harness <claude-code|codex|cursor|windsurf|gemini-cli|vscode|generic>
                  --workspace <PATH>
                  --binary <PATH>
                  --dry-run
    uninstall   Remove only Verprax-owned config entries and marked sections
                  --harness <NAME>
                  --workspace <PATH>
                  --dry-run
    doctor      Run deep integrity, receipt-chain, workspace, and readiness diagnostics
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
    verify      Execute a test command directly (no shell), hash stdout/stderr, redact, parse results, and seal receipt
                  --workspace <PATH>
                  --data-dir <PATH>
                  --affected-file <PATH>     (repeatable; defaults to git changed files)
                  -- <PROGRAM> [ARGS...]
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
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: &[String]) -> Result<ExitCode, String> {
    let cmd = args[0].as_str();
    let rest = &args[1..];

    match cmd {
        "check" => cmd_check(rest),
        "serve" => cmd_serve(rest).map(|()| ExitCode::SUCCESS),
        "record" => cmd_record(rest).map(|()| ExitCode::SUCCESS),
        "receipt" => cmd_receipt(rest),
        "install" => cmd_install(rest).map(|()| ExitCode::SUCCESS),
        "uninstall" => cmd_uninstall(rest).map(|()| ExitCode::SUCCESS),
        "doctor" => cmd_doctor(rest).map(|()| ExitCode::SUCCESS),
        "ingest" => cmd_ingest(rest).map(|()| ExitCode::SUCCESS),
        "analyze" => cmd_analyze(rest).map(|()| ExitCode::SUCCESS),
        "verify" => cmd_verify(rest),
        "backup" => cmd_backup(rest).map(|()| ExitCode::SUCCESS),
        "restore" => cmd_restore(rest).map(|()| ExitCode::SUCCESS),
        "prune" => cmd_prune(rest).map(|()| ExitCode::SUCCESS),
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
    let receipt_chain = store.verify_receipt_chain();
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
        "receipt_chain": (receipt_chain.to_json()),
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

fn cmd_verify(args: &[String]) -> Result<ExitCode, String> {
    let mut workspace: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut affected_files: Vec<String> = Vec::new();
    let mut cmd_args: Option<&[String]> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--" => {
                cmd_args = Some(&args[i + 1..]);
                break;
            }
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            "--affected-file" => affected_files
                .push(take_opt_value(args, &mut i, "--affected-file")?.replace('\\', "/")),
            other => {
                return Err(format!(
                    "unknown flag for verify: '{other}' (use `-- <PROGRAM> [ARGS...]`)"
                ));
            }
        }
        i += 1;
    }

    let exec_slice = cmd_args
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "verify requires `-- <PROGRAM> [ARGS...]`".to_string())?;
    let program = &exec_slice[0];
    let prog_args = &exec_slice[1..];
    let cmd_display = exec_slice.join(" ");

    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let ctx = AppContext {
        store,
        workspace_hint: workspace,
    };
    let (ws_id, profile) = ctx.resolve_active_profile()?;
    if affected_files.is_empty() {
        affected_files = profile.changed_files.clone();
    }

    let started = Instant::now();
    // Execute directly without invoking a shell interpreter
    let output = Command::new(program)
        .args(prog_args)
        .current_dir(&profile.root_path)
        .output()
        .map_err(|e| format!("failed executing '{program}': {e}"))?;
    let elapsed_ms = started.elapsed().as_millis() as i64;
    let exit_code = output.status.code().unwrap_or(-1);

    let mut combined_bytes = Vec::with_capacity(output.stdout.len() + output.stderr.len() + 1);
    combined_bytes.extend_from_slice(&output.stdout);
    if !output.stdout.is_empty() && !output.stderr.is_empty() {
        combined_bytes.push(b'\n');
    }
    combined_bytes.extend_from_slice(&output.stderr);

    let digest = sha256_hex(&combined_bytes);
    let raw_text = String::from_utf8_lossy(&combined_bytes);
    let (format, tests_total, tests_failed, failing_names) =
        if raw_text.contains("<testsuite") || raw_text.contains("<testsuites") {
            let (t, f, n) = parse_junit_xml(&raw_text);
            ("junit_xml", Some(t), Some(f), n)
        } else if raw_text.lines().any(|l| l.starts_with("TAP version")) {
            let (t, f, n) = parse_tap(&raw_text);
            ("tap", Some(t), Some(f), n)
        } else if raw_text.contains("test result:")
            && (raw_text.contains("passed;") || raw_text.contains("failed;"))
        {
            let (t, f, n) = parse_cargo_text_output(&raw_text);
            ("cargo_test_output", Some(t), Some(f), n)
        } else if let Some((t, f, n)) = parse_json_test_report(&raw_text) {
            ("json_report", Some(t), Some(f), n)
        } else {
            ("raw_output", None, None, vec![])
        };

    let (clean_cmd, _) = redact_text(&cmd_display);
    let (redacted_text, redacted_kinds) = redact_text(&raw_text);
    let was_redacted = !redacted_kinds.is_empty();
    let redacted_output: String = redacted_text.chars().take(4000).collect();

    let passed = exit_code == 0 && tests_failed.unwrap_or(0) == 0;
    let status = if passed { "passed" } else { "failed" };
    let summary = match (tests_total, tests_failed) {
        (Some(t), Some(f)) => format!(
            "CLI verify {status} (exit_code={exit_code}, {elapsed_ms}ms, {format}: {t} total, {f} failed)"
        ),
        _ => format!("CLI verify {status} (exit_code={exit_code}, {elapsed_ms}ms)"),
    };

    let record = VerificationRecord {
        id: short_id("ver"),
        workspace_id: ws_id.clone(),
        source: "cli_verify".into(),
        command_or_scenario: clean_cmd.clone(),
        working_directory: Some(profile.root_path.clone()),
        test_framework: Some(format.into()),
        status: status.into(),
        exit_code: Some(exit_code),
        duration_ms: elapsed_ms,
        git_branch: profile.git_branch.clone(),
        git_commit: profile.git_commit.clone(),
        summary: summary.clone(),
        redacted_output,
        affected_files: affected_files.clone(),
        artifact_refs: vec!["stdout+stderr:verprax-verify".into()],
        artifact_sha256: Some(digest.clone()),
        artifact_tests_total: tests_total,
        artifact_tests_failed: tests_failed,
        failing_test_names: failing_names.clone(),
        evidence_class: EvidenceClass::ArtifactCorrelated,
        recorded_at: now_rfc3339(),
    };

    let record_id = ctx.record_verification_and_learn(
        &ws_id,
        &profile,
        &record,
        "cli-verify",
        vjson!({
            "evidence_class": (EvidenceClass::ArtifactCorrelated.as_str()),
            "exit_code": exit_code,
            "output_format": format,
            "output_redacted": was_redacted,
            "artifact_sha256": (&digest)
        }),
    )?;

    println!(
        "{}",
        vjson!({
            "status": status,
            "verification_id": record_id,
            "workspace_id": ws_id,
            "command": clean_cmd,
            "exit_code": exit_code,
            "duration_ms": elapsed_ms,
            "evidence_class": (EvidenceClass::ArtifactCorrelated.as_str()),
            "independently_verified": true,
            "output_format": format,
            "output_sha256": digest,
            "output_redacted": was_redacted,
            "tests_total": (tests_total.map(|x| x as i64)),
            "tests_failed": (tests_failed.map(|x| x as i64)),
            "failing_test_names": failing_names,
            "affected_files": affected_files,
            "summary": summary
        })
        .to_json_pretty()
    );

    if passed {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::FAILURE)
    }
}

fn cmd_record(args: &[String]) -> Result<(), String> {
    let mut listen = "127.0.0.1:9000".to_string();
    let mut upstream: Option<String> = None;
    let mut service = "app".to_string();
    let mut env_name = "local".to_string();
    let mut workspace: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut max_requests: Option<usize> = None;
    let mut allow_non_loopback = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--listen" => listen = take_opt_value(args, &mut i, "--listen")?,
            "--upstream" => upstream = Some(take_opt_value(args, &mut i, "--upstream")?),
            "--service" => service = take_opt_value(args, &mut i, "--service")?,
            "--env" => env_name = take_opt_value(args, &mut i, "--env")?,
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            "--max-requests" => {
                max_requests = Some(
                    take_opt_value(args, &mut i, "--max-requests")?
                        .parse::<usize>()
                        .map_err(|_| "--max-requests must be a positive integer".to_string())?,
                );
            }
            "--allow-non-loopback" => allow_non_loopback = true,
            other => return Err(format!("unknown flag for record: '{other}'")),
        }
        i += 1;
    }

    let listen_addr: SocketAddr = listen
        .parse()
        .map_err(|e| format!("invalid --listen address '{listen}': {e}"))?;
    let upstream_raw =
        upstream.ok_or_else(|| "record requires --upstream <HOST:PORT>".to_string())?;
    let upstream_addr: SocketAddr = upstream_raw
        .parse()
        .map_err(|e| format!("invalid --upstream address '{upstream_raw}': {e}"))?;

    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let ctx = AppContext {
        store: store.clone(),
        workspace_hint: workspace,
    };
    let (ws_id, _) = ctx.resolve_active_profile()?;

    let mut handle = start_flight_recorder(
        RecorderConfig {
            listen_addr,
            upstream_addr,
            workspace_id: ws_id.clone(),
            environment_name: env_name.clone(),
            service_name: service.clone(),
            allow_non_loopback,
            max_requests,
        },
        store,
    )
    .map_err(|e| format!("failed starting flight recorder: {e}"))?;

    log::info(&format!(
        "Flight recorder listening on http://{} -> forwarding to http://{} (service={service}, env={env_name}, zero-PII JSON DNA active)",
        handle.local_addr(),
        upstream_addr
    ));

    loop {
        if let Some(limit) = max_requests
            && handle.captured_count.load(Ordering::Relaxed) >= limit
        {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    let listen_actual = handle.local_addr().to_string();
    let stats = handle.stats();
    handle.stop();
    let _ = ctx.resolve_active_profile();

    println!(
        "{}",
        vjson!({
            "status": "stopped",
            "workspace_id": ws_id,
            "service": service,
            "environment": env_name,
            "listen": listen_actual,
            "upstream": (upstream_addr.to_string()),
            "captured": (stats.captured as i64),
            "errors": (stats.errors as i64),
            "shape_drifts": (stats.shape_drifts as i64),
            "duplicate_mutations": (stats.duplicate_mutations as i64)
        })
        .to_json_pretty()
    );
    Ok(())
}

fn cmd_receipt(args: &[String]) -> Result<ExitCode, String> {
    let sub = args.first().map(String::as_str).unwrap_or("verify");
    if sub != "verify" {
        return Err(format!(
            "unknown receipt subcommand '{sub}' (expected 'verify')"
        ));
    }
    let mut data_dir: Option<PathBuf> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            other => return Err(format!("unknown flag for receipt verify: '{other}'")),
        }
        i += 1;
    }

    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let report = store.verify_receipt_chain();
    println!("{}", report.to_json().to_json_pretty());
    if report.ok {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::FAILURE)
    }
}

fn cmd_check(args: &[String]) -> Result<ExitCode, String> {
    let mut workspace: Option<PathBuf> = None;
    let mut data_dir: Option<PathBuf> = None;
    let mut as_json = false;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--workspace" => {
                workspace = Some(PathBuf::from(take_opt_value(args, &mut i, "--workspace")?))
            }
            "--data-dir" => {
                data_dir = Some(PathBuf::from(take_opt_value(args, &mut i, "--data-dir")?))
            }
            "--json" => as_json = true,
            other => return Err(format!("unknown flag for check: '{other}'")),
        }
        i += 1;
    }

    let store = LocalStore::open_local(data_dir).map_err(|e| e.to_string())?;
    let ctx = AppContext {
        store,
        workspace_hint: workspace,
    };
    let (_, evidence) = ctx.dispatch_tool("verprax_get_completion_evidence", &Value::object());
    let sr = evidence.get("ship_readiness");
    let verdict = sr.and_then(|s| s.get_str("verdict")).unwrap_or("blocked");
    let score = sr.and_then(|s| s.get_u64("readiness_score")).unwrap_or(0);
    let rc_ok = evidence
        .get("receipt_chain")
        .and_then(|r| r.get_bool("ok"))
        .unwrap_or(false);
    let rc_count = evidence
        .get("receipt_chain")
        .and_then(|r| r.get_u64("receipt_count"))
        .unwrap_or(0);
    let live_events = evidence
        .get("provenance")
        .and_then(|p| p.get_u64("runtime_observed_events"))
        .unwrap_or(0);
    let ws_slug = evidence
        .get("workspace")
        .and_then(|w| w.get_str("slug"))
        .unwrap_or("workspace");

    if as_json {
        println!("{}", evidence.to_json_pretty());
    } else {
        let headline = match verdict {
            "ready" => "SAFE TO SHIP",
            "ready_with_warnings" => "MOSTLY READY (CHECK WARNINGS)",
            _ => "WAIT — NOT SAFE TO SHIP",
        };
        println!("Verprax Check — {ws_slug}");
        println!("Verdict:  {headline}  ({score}/100)");
        println!(
            "Proof:    {rc_count} tamper-checked test receipt(s) ({}), {live_events} live app event(s)",
            if rc_ok { "intact" } else { "TAMPERED" }
        );

        if let Some(blockers) = sr.and_then(|s| s.get_array("blockers"))
            && !blockers.is_empty()
        {
            println!("\nMust fix first:");
            for b in blockers {
                if let Some(msg) = b.as_str() {
                    println!("  [X] {msg}");
                }
            }
        }
        if let Some(warnings) = sr.and_then(|s| s.get_array("warnings"))
            && !warnings.is_empty()
        {
            println!("\nHeads up:");
            for w in warnings {
                if let Some(msg) = w.as_str() {
                    println!("  [!] {msg}");
                }
            }
        }
        if verdict == "blocked" {
            println!("\nTry next:");
            println!("  verprax verify -- <your test command>   # run tests & save real proof");
            println!("  verprax record --upstream 127.0.0.1:3000 # watch your live app");
        } else if live_events == 0 {
            println!("\nTip:");
            println!(
                "  verprax record --upstream 127.0.0.1:3000 # watch live clicks & API changes"
            );
        }
    }

    if verdict == "blocked" {
        Ok(ExitCode::FAILURE)
    } else {
        Ok(ExitCode::SUCCESS)
    }
}
