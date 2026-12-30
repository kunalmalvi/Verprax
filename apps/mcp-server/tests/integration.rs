use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use verprax_core::json::Value;
use verprax_core::vjson;

fn temp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("verprax-e2e-{tag}-{}-{nanos}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn verprax_bin() -> &'static str {
    env!("CARGO_BIN_EXE_verprax")
}

fn send_stdio(
    child_in: &mut impl Write,
    child_out: &mut BufReader<impl Read>,
    msg: &Value,
) -> Value {
    writeln!(child_in, "{}", msg.to_json_string()).unwrap();
    child_in.flush().unwrap();
    let mut line = String::new();
    let n = child_out.read_line(&mut line).unwrap();
    assert!(n > 0, "EOF from verprax STDIO server");
    Value::parse(line.trim()).unwrap()
}

fn call_tool(
    child_in: &mut impl Write,
    child_out: &mut BufReader<impl Read>,
    id: i64,
    name: &str,
    args: Value,
) -> (bool, Value) {
    let resp = send_stdio(
        child_in,
        child_out,
        &vjson!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": name, "arguments": args }
        }),
    );
    let result = resp.get("result").expect("missing tools/call result");
    let is_error = result.get_bool("isError").unwrap_or(false);
    let structured = result
        .get("structuredContent")
        .cloned()
        .unwrap_or(Value::Null);
    (is_error, structured)
}

fn http_post(port: u16, path: &str, body: &str, extra_headers: &[(&str, &str)]) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream.write_all(req.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let status: u16 = raw
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(1)
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    let body_out = raw
        .split_once("\r\n\r\n")
        .map(|(_, b)| b)
        .unwrap_or("")
        .to_string();
    (status, body_out)
}

fn pick_free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn wait_for_port(port: u16) {
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("server did not open port {port}");
}

#[test]
fn real_stdio_mcp_exercises_31_tools_resources_prompts_otlp_and_artifact_contradiction() {
    let ws = temp_dir("ws");
    let data = temp_dir("data");

    // Seed a realistic mini Rust workspace with a Reality Contract, secret file, and JUnit XML showing 1 failure
    fs::create_dir_all(ws.join("src")).unwrap();
    fs::write(
        ws.join("Cargo.toml"),
        "[package]\nname = \"demo-orders\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    fs::write(
        ws.join("src/order_service.rs"),
        "pub fn createOrderIdempotent(key: &str) -> bool { !key.is_empty() }\n",
    )
    .unwrap();
    fs::write(
        ws.join("src/api.rs"),
        "use crate::order_service::createOrderIdempotent;\npub fn route() {}\n",
    )
    .unwrap();
    fs::write(ws.join(".env"), "SECRET_KEY=never_leak_this").unwrap();
    fs::write(
        ws.join("verprax.reality.yaml"),
        r#"schema_version: "1.0"
contract:
  id: "order-idempotency"
  name: "Order Creation Idempotency"
  version: 1
scope:
  services: ["order-service"]
  environments: ["local", "testing"]
requirements:
  - id: "req-create"
    actions:
      - operation: "POST /orders"
    expected:
      - "Only one order created"
    prohibited:
      - "Unredacted secrets in telemetry"
    severity: "critical"
verification:
  methods: ["api"]
"#,
    )
    .unwrap();
    fs::write(
        ws.join("junit-fail.xml"),
        "<testsuite tests=\"2\" failures=\"1\"><testcase classname=\"orders\" name=\"rejects_dup\"><failure/></testcase></testsuite>",
    )
    .unwrap();
    fs::write(
        ws.join("junit-pass.xml"),
        "<testsuite tests=\"2\" failures=\"0\"><testcase classname=\"orders\" name=\"rejects_dup\"/></testsuite>",
    )
    .unwrap();

    // Start real `verprax serve --transport stdio --otlp-bind ...` subprocess
    let otlp_port = pick_free_port();
    let mut child: Child = Command::new(verprax_bin())
        .args([
            "serve",
            "--transport",
            "stdio",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
            "--otlp-bind",
            &format!("127.0.0.1:{otlp_port}"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    wait_for_port(otlp_port);

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    // 1. Initialize negotiates protocol + delivers server instructions
    let init = send_stdio(
        &mut stdin,
        &mut stdout,
        &vjson!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1.0" } }
        }),
    );
    assert_eq!(
        init.get("result").unwrap().get_str("protocolVersion"),
        Some("2025-06-18")
    );
    let instructions = init.get("result").unwrap().get_str("instructions").unwrap();
    assert!(instructions.contains("verprax_get_workspace_context"));

    // 2. Verify all 31 tools registered with strict additionalProperties: false
    let tools_resp = send_stdio(
        &mut stdin,
        &mut stdout,
        &vjson!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
    );
    let tools = tools_resp
        .get("result")
        .unwrap()
        .get_array("tools")
        .unwrap();
    assert_eq!(tools.len(), 31);
    for t in tools {
        assert_eq!(
            t.get("inputSchema")
                .unwrap()
                .get_bool("additionalProperties"),
            Some(false)
        );
    }

    // 3. Resources (7) and prompts (7)
    let res_resp = send_stdio(
        &mut stdin,
        &mut stdout,
        &vjson!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }),
    );
    assert_eq!(
        res_resp
            .get("result")
            .unwrap()
            .get_array("resources")
            .unwrap()
            .len(),
        7
    );
    let prm_resp = send_stdio(
        &mut stdin,
        &mut stdout,
        &vjson!({ "jsonrpc": "2.0", "id": 4, "method": "prompts/list" }),
    );
    assert_eq!(
        prm_resp
            .get("result")
            .unwrap()
            .get_array("prompts")
            .unwrap()
            .len(),
        7
    );

    // 4. Reject unknown arguments strictly
    let (bad_err, bad_payload) = call_tool(
        &mut stdin,
        &mut stdout,
        5,
        "verprax_get_project_intelligence",
        vjson!({ "bogus": 1 }),
    );
    assert!(bad_err);
    assert_eq!(bad_payload.get_str("status"), Some("invalid_arguments"));

    // 5. Block reading .env and path traversal
    let (env_err, _) = call_tool(
        &mut stdin,
        &mut stdout,
        6,
        "verprax_get_relevant_context",
        vjson!({ "file_path": ".env" }),
    );
    assert!(env_err);
    let (trav_err, _) = call_tool(
        &mut stdin,
        &mut stdout,
        7,
        "verprax_get_relevant_context",
        vjson!({ "file_path": "../../etc/passwd" }),
    );
    assert!(trav_err);

    // 6. Contract starts schema_valid=true, runtime_verified=false before traces
    let (_, c0) = call_tool(
        &mut stdin,
        &mut stdout,
        8,
        "verprax_list_behaviour_contracts",
        vjson!({}),
    );
    let first_c = &c0.get_array("contracts").unwrap()[0];
    assert_eq!(first_c.get_bool("schema_valid"), Some(true));
    assert_eq!(first_c.get_bool("runtime_verified"), Some(false));

    // 7. Ingest REAL OTLP/HTTP JSON traces over loopback with secret header -> redacted & promotes contract!
    let otlp_body = vjson!({
        "resourceSpans": [{
            "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "order-service" } }] },
            "scopeSpans": [{
                "spans": [{
                    "traceId": "tr-live-1",
                    "spanId": "sp-root-1",
                    "name": "POST /orders/42",
                    "startTimeUnixNano": "1765353600000000000",
                    "endTimeUnixNano": "1765353600050000000",
                    "status": { "code": 1 },
                    "attributes": [{ "key": "http.header.authorization", "value": { "stringValue": "Bearer super_secret_xyz" } }]
                }]
            }]
        }]
    })
    .to_json_string();
    let (otlp_status, otlp_resp_str) = http_post(otlp_port, "/v1/traces", &otlp_body, &[]);
    assert_eq!(otlp_status, 200);
    let otlp_resp = Value::parse(&otlp_resp_str).unwrap();
    assert_eq!(otlp_resp.get_u64("persisted"), Some(1));
    assert_eq!(otlp_resp.get_u64("redacted_fields"), Some(1));

    // 8. Contract is NOW promoted to runtime_verified=true based on real passing trace!
    let (_, c1) = call_tool(
        &mut stdin,
        &mut stdout,
        9,
        "verprax_list_behaviour_contracts",
        vjson!({}),
    );
    assert_eq!(
        c1.get_array("contracts").unwrap()[0].get_bool("runtime_verified"),
        Some(true)
    );

    // 9. Trace details reconstructs normalized route & verifies secret was redacted
    let (_, trace_out) = call_tool(
        &mut stdin,
        &mut stdout,
        10,
        "verprax_get_trace_details",
        vjson!({ "trace_id": "tr-live-1" }),
    );
    let tl_str = trace_out.to_json_string();
    assert!(tl_str.contains("POST /orders/:id"));
    assert!(!tl_str.contains("super_secret_xyz"));

    // 10. Artifact contradiction detection: claim "passed" with failing JUnit XML -> forced to "failed"!
    let (contra_err, contra_out) = call_tool(
        &mut stdin,
        &mut stdout,
        11,
        "verprax_record_verification_result",
        vjson!({
            "command_or_scenario": "cargo test",
            "status": "passed",
            "exit_code": 0,
            "summary": "Claimed green",
            "artifact_refs": ["junit-fail.xml"],
            "affected_files": ["src/order_service.rs"]
        }),
    );
    assert!(contra_err);
    assert_eq!(contra_out.get_bool("claim_contradicted"), Some(true));
    assert_eq!(contra_out.get_str("effective_status"), Some("failed"));
    assert_eq!(
        contra_out.get_str("evidence_class"),
        Some("artifact_correlated")
    );

    // 11. Honest passing JUnit XML artifact corroborates run
    let (ok_err, ok_out) = call_tool(
        &mut stdin,
        &mut stdout,
        12,
        "verprax_record_verification_result",
        vjson!({
            "command_or_scenario": "cargo test --workspace",
            "status": "passed",
            "exit_code": 0,
            "summary": "All green",
            "artifact_refs": ["junit-pass.xml"],
            "affected_files": ["src/order_service.rs"]
        }),
    );
    assert!(!ok_err);
    assert_eq!(
        ok_out.get_str("evidence_class"),
        Some("artifact_correlated")
    );
    assert_eq!(ok_out.get_bool("independently_verified"), Some(true));

    // 12. Production scenario prep blocked unconditionally
    let (prod_err, prod_out) = call_tool(
        &mut stdin,
        &mut stdout,
        13,
        "verprax_prepare_scenario_execution",
        vjson!({ "scenario_id": "scn-1", "environment": "production" }),
    );
    assert!(prod_err);
    assert_eq!(
        prod_out.get_str("status"),
        Some("blocked_production_readonly")
    );

    // 13. Change impact computes real transitive blast radius + callers/tests
    let (_, impact) = call_tool(
        &mut stdin,
        &mut stdout,
        14,
        "verprax_analyze_change",
        vjson!({ "changed_files": ["src/order_service.rs"] }),
    );
    assert_eq!(impact.get_array("blast_radius").unwrap().len(), 1);
    assert_eq!(
        impact.get_array("blast_radius").unwrap()[0].get_str("path"),
        Some("src/api.rs")
    );
    assert!(impact.get_array("symbol_references").is_some());
    assert!(impact.get_array("untested_modified_symbols").is_some());
    assert!(impact.get_array("discovered_tests").is_some());

    // 13b. Relevant context returns bounded redacted excerpt, symbols, and callers
    let (ctx_err, ctx_out) = call_tool(
        &mut stdin,
        &mut stdout,
        15,
        "verprax_get_relevant_context",
        vjson!({ "file_path": "src/order_service.rs" }),
    );
    assert!(!ctx_err);
    let insp = ctx_out.get("inspected_file").unwrap();
    assert!(
        insp.get_str("redacted_excerpt")
            .unwrap()
            .contains("createOrderIdempotent")
    );
    assert!(!insp.get_array("symbols").unwrap().is_empty());
    assert!(!insp.get_array("callers").unwrap().is_empty());

    // 13c. Exit-code contradiction: claiming "passed" with exit_code=101 is forced to "failed"
    let (ec_err, ec_out) = call_tool(
        &mut stdin,
        &mut stdout,
        16,
        "verprax_record_verification_result",
        vjson!({
            "command_or_scenario": "cargo test --lib",
            "status": "passed",
            "exit_code": 101,
            "summary": "Claimed passed despite exit 101"
        }),
    );
    assert!(ec_err);
    assert_eq!(ec_out.get_bool("claim_contradicted"), Some(true));
    assert_eq!(ec_out.get_str("effective_status"), Some("failed"));
    assert_eq!(
        ec_out.get_str("status"),
        Some("recorded_as_failed_exit_code_mismatch")
    );

    // 13d. Completion evidence exposes ship_readiness gate, proof_checklist, and stability matrix
    let (comp_err, comp_out) = call_tool(
        &mut stdin,
        &mut stdout,
        17,
        "verprax_get_completion_evidence",
        vjson!({}),
    );
    assert!(!comp_err);
    let sr = comp_out.get("ship_readiness").unwrap();
    assert_eq!(sr.get_str("verdict"), Some("blocked"));
    assert!(!sr.get_array("proof_checklist").unwrap().is_empty());
    assert!(comp_out.get_array("verification_stability").is_some());

    // 14. Server status confirms 0 external deps & integrity_ok
    let (_, status) = call_tool(
        &mut stdin,
        &mut stdout,
        18,
        "verprax_get_server_status",
        vjson!({}),
    );
    assert_eq!(status.get_u64("external_dependencies"), Some(0));
    assert_eq!(
        status.get("store").unwrap().get_bool("integrity_ok"),
        Some(true)
    );

    drop(stdin);
    let _ = child.wait();

    // 15. Verify CLI `doctor` and `backup`
    let doc_out = Command::new(verprax_bin())
        .args([
            "doctor",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(doc_out.status.success());
    let doc_json = Value::parse(&String::from_utf8_lossy(&doc_out.stdout)).unwrap();
    assert_eq!(doc_json.get_u64("external_dependencies"), Some(0));
    assert_eq!(
        doc_json.get("store").unwrap().get_bool("integrity_ok"),
        Some(true)
    );

    let bk_path = temp_dir("bk").join("snap.json");
    let bk_out = Command::new(verprax_bin())
        .args([
            "backup",
            "--output",
            bk_path.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(bk_out.status.success());
    assert!(bk_path.exists());

    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&data);
    let _ = fs::remove_dir_all(bk_path.parent().unwrap());
}

#[test]
fn http_mcp_enforces_origin_dns_rebinding_guard_and_bearer_auth() {
    let ws = temp_dir("http-ws");
    let data = temp_dir("http-data");
    let port = pick_free_port();

    let mut child = Command::new(verprax_bin())
        .args([
            "serve",
            "--transport",
            "http",
            "--bind",
            &format!("127.0.0.1:{port}"),
            "--auth-token",
            "tok-test-secret",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    wait_for_port(port);

    let ping = vjson!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_json_string();
    for evil in [
        "https://evil.example",
        "http://localhost.evil.com",
        "http://127.0.0.1.nip.io",
        "http://[::1]evil.com",
    ] {
        let (s_origin, _) = http_post(port, "/mcp", &ping, &[("Origin", evil)]);
        assert_eq!(s_origin, 403, "expected 403 for Origin={evil}");
    }

    let (s_noauth, _) = http_post(port, "/mcp", &ping, &[]);
    assert_eq!(s_noauth, 401);

    let (s_ok, body) = http_post(
        port,
        "/mcp",
        &ping,
        &[
            ("Origin", "http://localhost:3000"),
            ("Authorization", "Bearer tok-test-secret"),
        ],
    );
    assert_eq!(s_ok, 200);
    assert!(Value::parse(&body).unwrap().get("result").is_some());

    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&data);
}

#[test]
fn cli_verify_records_corroborated_pass_fail_and_redacts_secrets() {
    let ws = temp_dir("verify-ws");
    let data = temp_dir("verify-data");
    fs::write(
        ws.join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();

    // 1. Passing command with secret in query argument -> redacted, SHA-256 hashed, exit 0
    let pass_out = Command::new(verprax_bin())
        .args([
            "verify",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
            "--",
            verprax_bin(),
            "analyze",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
            "--query",
            "password=hunter2supersecret",
        ])
        .output()
        .unwrap();
    assert!(
        pass_out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&pass_out.stderr)
    );
    let pass_str = String::from_utf8_lossy(&pass_out.stdout);
    assert!(
        !pass_str.contains("hunter2supersecret"),
        "secret leaked: {pass_str}"
    );
    let pass_json = Value::parse(&pass_str).unwrap();
    assert_eq!(pass_json.get_str("status"), Some("passed"));
    assert_eq!(
        pass_json.get_str("evidence_class"),
        Some("artifact_correlated")
    );
    assert_eq!(pass_json.get_bool("output_redacted"), Some(true));
    assert_eq!(pass_json.get_str("output_sha256").unwrap().len(), 64);

    // 2. Failing command -> exits non-zero, records failed status cleanly
    let fail_out = Command::new(verprax_bin())
        .args([
            "verify",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
            "--",
            verprax_bin(),
            "unknown-subcmd-xyz",
        ])
        .output()
        .unwrap();
    assert!(!fail_out.status.success());
    let fail_json = Value::parse(&String::from_utf8_lossy(&fail_out.stdout)).unwrap();
    assert_eq!(fail_json.get_str("status"), Some("failed"));
    assert_ne!(fail_json.get_i64("exit_code"), Some(0));
    assert_eq!(
        fail_json.get_str("evidence_class"),
        Some("artifact_correlated")
    );

    // 3. Receipt hash chain seals both runs cleanly and verifies OK
    let rc_out = Command::new(verprax_bin())
        .args(["receipt", "verify", "--data-dir", data.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(rc_out.status.success());
    let rc_json = Value::parse(&String::from_utf8_lossy(&rc_out.stdout)).unwrap();
    assert_eq!(rc_json.get_bool("ok"), Some(true));
    assert_eq!(rc_json.get_u64("receipt_count"), Some(2));

    // 4. Plain-English `verprax check` reports blocked cleanly when a test failed
    let chk_out = Command::new(verprax_bin())
        .args([
            "check",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!chk_out.status.success());
    let chk_text = String::from_utf8_lossy(&chk_out.stdout);
    assert!(chk_text.contains("WAIT — NOT SAFE TO SHIP"));
    assert!(chk_text.contains("Must fix first:"));

    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&data);
}

#[test]
fn cli_record_proxies_loopback_http_and_detects_shape_drift_without_pii() {
    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;

    let ws = temp_dir("rec-ws");
    let data = temp_dir("rec-data");
    fs::write(
        ws.join("Cargo.toml"),
        "[package]\nname = \"api\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();

    // Start a tiny 2-request upstream HTTP server returning drifted JSON shapes with fake PII
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let up_addr = listener.local_addr().unwrap();
    let up_thread = std::thread::spawn(move || {
        for idx in 0..2 {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = s.read(&mut buf);
            let body = if idx == 0 {
                r#"{"id":1,"email":"private_alice@test.local"}"#
            } else {
                r#"{"id":"1","contact_email":"private_bob@test.local"}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(resp.as_bytes()).unwrap();
        }
    });

    let rec_port = pick_free_port();
    let rec_child = Command::new(verprax_bin())
        .args([
            "record",
            "--listen",
            &format!("127.0.0.1:{rec_port}"),
            "--upstream",
            &up_addr.to_string(),
            "--service",
            "orders",
            "--env",
            "local",
            "--workspace",
            ws.to_str().unwrap(),
            "--data-dir",
            data.to_str().unwrap(),
            "--max-requests",
            "2",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    wait_for_port(rec_port);

    for _ in 0..2 {
        let mut c = TcpStream::connect(("127.0.0.1", rec_port)).unwrap();
        c.write_all(b"GET /users/42 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
            .unwrap();
        let mut out = String::new();
        c.read_to_string(&mut out).unwrap();
        assert!(out.contains("200 OK"));
    }

    let rec_out = rec_child.wait_with_output().unwrap();
    up_thread.join().unwrap();
    assert!(rec_out.status.success());
    let summary = Value::parse(&String::from_utf8_lossy(&rec_out.stdout)).unwrap();
    assert_eq!(summary.get_u64("captured"), Some(2));
    assert_eq!(summary.get_u64("shape_drifts"), Some(1));

    // Confirm zero PII leaked into stored events/snapshots
    let store_dump = fs::read_to_string(data.join("wal.log")).unwrap_or_default()
        + &fs::read_to_string(data.join("snapshot.json")).unwrap_or_default();
    assert!(!store_dump.contains("private_alice@test.local"));
    assert!(!store_dump.contains("private_bob@test.local"));
    assert!(store_dump.contains("GET /users/:id"));

    let _ = fs::remove_dir_all(&ws);
    let _ = fs::remove_dir_all(&data);
}
