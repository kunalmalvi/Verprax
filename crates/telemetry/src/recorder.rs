use crate::{MAX_OTLP_BODY_BYTES, ensure_loopback_bind, normalize_operation_name};
use std::collections::{BTreeMap, HashMap};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use verprax_core::crypto::{sha256_hex, short_id};
use verprax_core::http::{HttpRequest, HttpResponse, ServerHandle, spawn_http_server};
use verprax_core::json::Value;
use verprax_core::log;
use verprax_core::time::{now_rfc3339, now_unix_ms};
use verprax_domain::{CanonicalEvent, EnvironmentKind, EventCategory, EventStatus, EvidenceClass};
use verprax_security::{RedactionPolicy, redact_attributes, redact_text};
use verprax_store::LocalStore;

const MAX_SHAPE_DEPTH: usize = 8;
const MAX_SHAPE_KEYS: usize = 48;
const DUPLICATE_BURST_WINDOW_MS: i64 = 5_000;

#[derive(Debug, Clone)]
pub struct RecorderConfig {
    pub listen_addr: SocketAddr,
    pub upstream_addr: SocketAddr,
    pub workspace_id: String,
    pub environment_name: String,
    pub service_name: String,
    pub allow_non_loopback: bool,
    pub max_requests: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct FlightRecorderStats {
    pub captured: usize,
    pub errors: usize,
    pub shape_drifts: usize,
    pub duplicate_mutations: usize,
}

#[derive(Debug)]
pub struct FlightRecorderHandle {
    pub server: ServerHandle,
    pub captured_count: Arc<AtomicUsize>,
    pub error_count: Arc<AtomicUsize>,
    pub drift_count: Arc<AtomicUsize>,
    pub dup_mutation_count: Arc<AtomicUsize>,
}

impl FlightRecorderHandle {
    pub fn local_addr(&self) -> SocketAddr {
        self.server.local_addr()
    }

    pub fn stats(&self) -> FlightRecorderStats {
        FlightRecorderStats {
            captured: self.captured_count.load(Ordering::Relaxed),
            errors: self.error_count.load(Ordering::Relaxed),
            shape_drifts: self.drift_count.load(Ordering::Relaxed),
            duplicate_mutations: self.dup_mutation_count.load(Ordering::Relaxed),
        }
    }

    pub fn stop(&mut self) {
        self.server.stop();
    }
}

/// Computes a zero-PII canonical structural DNA string and SHA-256 tag for a JSON body.
/// Keeps ONLY keys and value types (`null`, `bool`, `int`, `num`, `str`, `[...]`, `{...}`),
/// discarding every raw literal value so secrets, emails, and PII are never persisted.
pub fn extract_json_shape_dna(raw: &[u8]) -> Option<(String, String)> {
    let text = std::str::from_utf8(raw).ok()?;
    let trimmed = text.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return None;
    }
    let val = Value::parse(trimmed).ok()?;
    let dna = value_shape(&val, 0);
    let hash = format!("dna-{}", &sha256_hex(dna.as_bytes())[..12]);
    Some((dna, hash))
}

fn value_shape(v: &Value, depth: usize) -> String {
    if depth >= MAX_SHAPE_DEPTH {
        return "<depth>".into();
    }
    match v {
        Value::Null => "null".into(),
        Value::Bool(_) => "bool".into(),
        Value::Number(n) => {
            if n.fract() == 0.0 {
                "int".into()
            } else {
                "num".into()
            }
        }
        Value::String(_) => "str".into(),
        Value::Array(items) => {
            if items.is_empty() {
                "[]".into()
            } else {
                let mut shapes: Vec<String> = items
                    .iter()
                    .take(16)
                    .map(|item| value_shape(item, depth + 1))
                    .collect();
                shapes.sort();
                shapes.dedup();
                if shapes.len() == 1 {
                    format!("[{}]", shapes[0])
                } else {
                    format!("[{}]", shapes.join("|"))
                }
            }
        }
        Value::Object(map) => {
            let mut parts = Vec::new();
            for (k, val) in map.iter().take(MAX_SHAPE_KEYS) {
                parts.push(format!("{k}:{}", value_shape(val, depth + 1)));
            }
            if map.len() > MAX_SHAPE_KEYS {
                parts.push("...".into());
            }
            format!("{{{}}}", parts.join(","))
        }
    }
}

struct RecorderState {
    /// Last seen `(shape_hash, shape_dna)` for `(normalized_op, status_class)` to flag drift.
    baseline_shapes: HashMap<(String, u16), (String, String)>,
    /// Last mutating request timestamp & status by `(method, norm_op, body_sha256)`.
    recent_mutations: HashMap<String, (i64, u16)>,
}

/// Starts a zero-SDK loopback HTTP/1.1 flight recorder reverse proxy.
/// Transparently forwards traffic to `upstream_addr`, captures real wire latency, HTTP status,
/// zero-PII JSON response DNA drift, and duplicate-mutation bursts straight into `LocalStore`.
pub fn start_flight_recorder(
    cfg: RecorderConfig,
    store: LocalStore,
) -> io::Result<FlightRecorderHandle> {
    ensure_loopback_bind(&cfg.listen_addr, cfg.allow_non_loopback)
        .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;
    if !cfg.allow_non_loopback && !cfg.upstream_addr.ip().is_loopback() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "refusing non-loopback upstream '{}' without --allow-non-loopback",
                cfg.upstream_addr
            ),
        ));
    }
    if EnvironmentKind::parse(&cfg.environment_name) == EnvironmentKind::Production {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "flight recorder refuses production environments by default",
        ));
    }

    let state = Arc::new(Mutex::new(RecorderState {
        baseline_shapes: HashMap::new(),
        recent_mutations: HashMap::new(),
    }));
    let captured_count = Arc::new(AtomicUsize::new(0));
    let error_count = Arc::new(AtomicUsize::new(0));
    let drift_count = Arc::new(AtomicUsize::new(0));
    let dup_mutation_count = Arc::new(AtomicUsize::new(0));
    let policy = RedactionPolicy::default();

    let cap_clone = captured_count.clone();
    let err_clone = error_count.clone();
    let drift_clone = drift_count.clone();
    let dup_clone = dup_mutation_count.clone();
    let upstream = cfg.upstream_addr;
    let ws_id = cfg.workspace_id;
    let env_name = cfg.environment_name;
    let svc_name = cfg.service_name;

    let server = spawn_http_server(cfg.listen_addr, MAX_OTLP_BODY_BYTES, 8, move |req| {
        let start = Instant::now();
        let req_ts = now_rfc3339();
        let req_ms = now_unix_ms();
        let req_body_sha = sha256_hex(&req.body);
        let raw_op = format!("{} {}", req.method, req.path);
        let norm_op = normalize_operation_name(&raw_op);
        let (clean_query, _) = redact_text(&req.query);

        let result = forward_http_request(upstream, &req);
        let elapsed_ms = start.elapsed().as_millis() as u64;

        let (resp, upstream_err) = match result {
            Ok(r) => (r, None),
            Err(e) => {
                let msg = format!("upstream connection failed: {e}");
                let err_resp = HttpResponse::json(
                    502,
                    &format!(
                        "{{\"error\":\"{}\"}}",
                        msg.replace('\\', "\\\\").replace('"', "\\\"")
                    ),
                );
                (err_resp, Some(msg))
            }
        };

        let status_code = resp.status;
        let status_class = status_code / 100;
        let is_error = status_code >= 500 || upstream_err.is_some();
        let resp_body_sha = sha256_hex(&resp.body);
        let content_type = resp
            .headers
            .get("content-type")
            .cloned()
            .unwrap_or_default();

        let mut attrs: BTreeMap<String, Value> = BTreeMap::new();
        attrs.insert(
            "http.request.method".into(),
            Value::from(req.method.as_str()),
        );
        attrs.insert("url.path".into(), Value::from(req.path.as_str()));
        if !clean_query.is_empty() {
            attrs.insert("url.query".into(), Value::from(clean_query));
        }
        attrs.insert(
            "http.response.status_code".into(),
            Value::from(status_code as i64),
        );
        attrs.insert(
            "request.body_bytes".into(),
            Value::from(req.body.len() as i64),
        );
        attrs.insert(
            "request.body_sha256".into(),
            Value::from(req_body_sha.clone()),
        );
        attrs.insert(
            "response.body_bytes".into(),
            Value::from(resp.body.len() as i64),
        );
        attrs.insert("response.body_sha256".into(), Value::from(resp_body_sha));
        if !content_type.is_empty() {
            attrs.insert(
                "http.response.content_type".into(),
                Value::from(content_type),
            );
        }
        if let Some(ref e) = upstream_err {
            attrs.insert("otel.status_description".into(), Value::from(e.as_str()));
        }

        // Zero-PII JSON structural DNA + drift detection & duplicate-mutation detection
        let mut drifted = false;
        let mut dup_burst = false;
        {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((dna, dna_hash)) = extract_json_shape_dna(&resp.body) {
                attrs.insert("response.shape_dna".into(), Value::from(dna.as_str()));
                attrs.insert("response.shape_hash".into(), Value::from(dna_hash.as_str()));
                let key = (norm_op.clone(), status_class);
                if let Some((prev_hash, prev_dna)) = st.baseline_shapes.get(&key) {
                    if prev_hash != &dna_hash {
                        drifted = true;
                        attrs.insert("response.shape_drifted".into(), Value::Bool(true));
                        attrs.insert(
                            "response.shape_prev_hash".into(),
                            Value::from(prev_hash.as_str()),
                        );
                        attrs.insert(
                            "response.shape_prev_dna".into(),
                            Value::from(prev_dna.as_str()),
                        );
                        log::warn(&format!(
                            "SHAPE DRIFT on {norm_op} ({status_class}xx): {prev_hash} ({prev_dna}) -> {dna_hash} ({dna})"
                        ));
                    }
                } else {
                    st.baseline_shapes.insert(key, (dna_hash, dna));
                }
            }

            if matches!(req.method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE") {
                let mut_key = format!("{}:{}:{}", req.method, norm_op, req_body_sha);
                if let Some((prev_ms, prev_status)) = st.recent_mutations.get(&mut_key).copied()
                    && req_ms.saturating_sub(prev_ms) <= DUPLICATE_BURST_WINDOW_MS
                {
                    dup_burst = true;
                    attrs.insert("proxy.duplicate_mutation_burst".into(), Value::Bool(true));
                    attrs.insert(
                        "proxy.duplicate_status_pair".into(),
                        Value::from(format!("{prev_status}->{status_code}")),
                    );
                    log::warn(&format!(
                        "DUPLICATE MUTATION BURST on {norm_op} within {}ms ({prev_status}->{status_code})",
                        req_ms.saturating_sub(prev_ms)
                    ));
                }
                st.recent_mutations.insert(mut_key, (req_ms, status_code));
                if st.recent_mutations.len() > 2048 {
                    st.recent_mutations.retain(|_, (ts, _)| {
                        req_ms.saturating_sub(*ts) <= DUPLICATE_BURST_WINDOW_MS
                    });
                }
            }
        }

        let (redacted_attrs, redacted_fields) = redact_attributes(&attrs, &policy);
        let trace_id = short_id("rec");
        let span_id = short_id("sp");
        let fingerprint =
            sha256_hex(format!("{ws_id}:{env_name}:{trace_id}:{span_id}:{raw_op}").as_bytes())
                [..24]
                .to_string();

        let event = CanonicalEvent {
            event_id: format!("ev-{}", &fingerprint[..12]),
            workspace_id: ws_id.clone(),
            environment_name: env_name.clone(),
            schema_version: "1.0".into(),
            event_type: "http.request".into(),
            category: EventCategory::HttpOperation,
            source: "flight_recorder".into(),
            timestamp: req_ts,
            timestamp_unix_ms: req_ms,
            trace_id,
            span_id,
            parent_span_id: None,
            service_name: svc_name.clone(),
            operation_name: raw_op,
            normalized_operation: norm_op,
            duration_ms: elapsed_ms,
            status: if is_error {
                EventStatus::Error
            } else {
                EventStatus::Success
            },
            evidence_class: EvidenceClass::RuntimeObserved,
            attributes: redacted_attrs,
            redacted_fields,
            fingerprint,
        };
        let _ = store.insert_telemetry_events(&ws_id, &env_name, &[event]);

        cap_clone.fetch_add(1, Ordering::Relaxed);
        if is_error {
            err_clone.fetch_add(1, Ordering::Relaxed);
        }
        if drifted {
            drift_clone.fetch_add(1, Ordering::Relaxed);
        }
        if dup_burst {
            dup_clone.fetch_add(1, Ordering::Relaxed);
        }

        resp
    })?;

    Ok(FlightRecorderHandle {
        server,
        captured_count,
        error_count,
        drift_count,
        dup_mutation_count,
    })
}

fn forward_http_request(upstream: SocketAddr, req: &HttpRequest) -> io::Result<HttpResponse> {
    let mut stream = TcpStream::connect_timeout(&upstream, Duration::from_secs(5))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_nodelay(true);

    let target = if req.query.is_empty() {
        req.path.clone()
    } else {
        format!("{}?{}", req.path, req.query)
    };
    let mut raw_req = format!(
        "{} {} HTTP/1.1\r\nHost: {upstream}\r\nConnection: close\r\n",
        req.method, target
    );
    for (k, v) in &req.headers {
        let lk = k.to_ascii_lowercase();
        if matches!(
            lk.as_str(),
            "host"
                | "connection"
                | "keep-alive"
                | "transfer-encoding"
                | "content-length"
                | "accept-encoding"
        ) {
            continue;
        }
        if v.contains('\r') || v.contains('\n') {
            continue;
        }
        raw_req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !req.body.is_empty() {
        raw_req.push_str(&format!("Content-Length: {}\r\n", req.body.len()));
    }
    raw_req.push_str("\r\n");

    stream.write_all(raw_req.as_bytes())?;
    if !req.body.is_empty() {
        stream.write_all(&req.body)?;
    }
    stream.flush()?;

    read_http_response(&mut stream)
}

fn read_http_response(stream: &mut TcpStream) -> io::Result<HttpResponse> {
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    let n = reader.read_line(&mut status_line)?;
    if n == 0 {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "empty response from upstream",
        ));
    }
    let mut parts = status_line.trim_end_matches(['\r', '\n']).splitn(3, ' ');
    let _ver = parts.next();
    let status: u16 = parts.next().and_then(|s| s.parse().ok()).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidData, "invalid upstream HTTP status")
    })?;

    let mut headers = BTreeMap::new();
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    let mut hdr_count = 0usize;
    loop {
        let mut line = String::new();
        let r = reader.read_line(&mut line)?;
        if r == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        hdr_count += 1;
        if hdr_count > 128 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "upstream sent too many headers",
            ));
        }
        if let Some((k, v)) = line.trim_end_matches(['\r', '\n']).split_once(':') {
            let lk = k.trim().to_ascii_lowercase();
            let lv = v.trim().to_string();
            if lk == "content-length" {
                content_length = lv.parse::<usize>().ok();
            } else if lk == "transfer-encoding" && lv.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            }
            if !matches!(
                lk.as_str(),
                "connection" | "keep-alive" | "transfer-encoding" | "content-length"
            ) {
                headers.insert(lk, lv);
            }
        }
    }

    let body = if is_chunked {
        read_chunked_body(&mut reader, MAX_OTLP_BODY_BYTES)?
    } else if let Some(len) = content_length {
        if len > MAX_OTLP_BODY_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "upstream response exceeded 2 MiB capture limit",
            ));
        }
        let mut buf = vec![0u8; len];
        reader.read_exact(&mut buf)?;
        buf
    } else {
        let mut buf = Vec::new();
        let mut limited = reader.take((MAX_OTLP_BODY_BYTES + 1) as u64);
        limited.read_to_end(&mut buf)?;
        if buf.len() > MAX_OTLP_BODY_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "upstream response exceeded 2 MiB capture limit",
            ));
        }
        buf
    };

    Ok(HttpResponse {
        status,
        reason: if status >= 500 {
            "Internal Server Error"
        } else if status >= 400 {
            "Bad Request"
        } else {
            "OK"
        },
        headers,
        body,
    })
}

fn read_chunked_body<R: BufRead>(reader: &mut R, limit: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let mut size_line = String::new();
        let n = reader.read_line(&mut size_line)?;
        if n == 0 {
            break;
        }
        let hex_part = size_line.trim().split(';').next().unwrap_or("").trim();
        let chunk_len = usize::from_str_radix(hex_part, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid chunk size"))?;
        if chunk_len == 0 {
            break;
        }
        if out.len() + chunk_len > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "chunked response exceeded 2 MiB capture limit",
            ));
        }
        let mut chunk = vec![0u8; chunk_len];
        reader.read_exact(&mut chunk)?;
        out.extend_from_slice(&chunk);
        let mut crlf = String::new();
        let _ = reader.read_line(&mut crlf);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_shape_dna_strips_all_values_and_detects_structural_drift() {
        let a = br#"{"id":1,"email":"alice@secret.test","items":[{"price":9.99,"sku":"A1"}]}"#;
        let b = br#"{"id":999,"email":"bob@other.test","items":[{"price":42.5,"sku":"Z9"}]}"#;
        let c = br#"{"id":"999","email":"bob@other.test","items":[{"price":42.5}]}"#;

        let (dna_a, hash_a) = extract_json_shape_dna(a).unwrap();
        let (dna_b, hash_b) = extract_json_shape_dna(b).unwrap();
        let (dna_c, hash_c) = extract_json_shape_dna(c).unwrap();

        assert_eq!(dna_a, dna_b);
        assert_eq!(hash_a, hash_b);
        assert!(!dna_a.contains("alice@secret.test"));
        assert!(!dna_a.contains("A1"));
        assert_ne!(hash_a, hash_c);
        assert!(dna_c.contains("id:str"));
    }

    #[test]
    fn flight_recorder_captures_shape_drift_and_duplicate_mutation_burst() {
        let upstream_hits = Arc::new(AtomicUsize::new(0));
        let hits_clone = upstream_hits.clone();
        let upstream_addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let mut upstream = spawn_http_server(upstream_addr, 65536, 2, move |req| {
            let n = hits_clone.fetch_add(1, Ordering::SeqCst);
            if req.path == "/orders/42" {
                if n == 0 {
                    HttpResponse::json(200, r#"{"id":42,"total":19.99}"#)
                } else {
                    HttpResponse::json(200, r#"{"id":"42","total_cents":1999}"#)
                }
            } else {
                HttpResponse::json(201, r#"{"created":true}"#)
            }
        })
        .unwrap();

        let store = LocalStore::open_in_memory();
        let mut rec = start_flight_recorder(
            RecorderConfig {
                listen_addr: "127.0.0.1:0".parse().unwrap(),
                upstream_addr: upstream.local_addr(),
                workspace_id: "ws-rec".into(),
                environment_name: "local".into(),
                service_name: "shop-api".into(),
                allow_non_loopback: false,
                max_requests: None,
            },
            store.clone(),
        )
        .unwrap();

        let send = |method: &str, path: &str, body: &str| {
            let mut s = TcpStream::connect(rec.local_addr()).unwrap();
            let req = format!(
                "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            s.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            s.read_to_string(&mut resp).unwrap();
            resp
        };

        assert!(send("GET", "/orders/42", "").contains("19.99"));
        assert!(send("GET", "/orders/42", "").contains("total_cents"));
        assert!(send("POST", "/checkout", r#"{"sku":"X"}"#).contains("created"));
        assert!(send("POST", "/checkout", r#"{"sku":"X"}"#).contains("created"));

        let stats = rec.stats();
        assert_eq!(stats.captured, 4);
        assert_eq!(stats.shape_drifts, 1);
        assert_eq!(stats.duplicate_mutations, 1);

        let events = store.list_events("ws-rec", 20);
        assert_eq!(events.len(), 4);
        let serialized = events
            .iter()
            .map(|e| e.to_json().to_json_string())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(serialized.contains("GET /orders/:id"));
        assert!(!serialized.contains("19.99")); // zero raw body value leaked

        rec.stop();
        upstream.stop();
    }
}
