pub mod recorder;
pub use recorder::{
    FlightRecorderHandle, FlightRecorderStats, RecorderConfig, extract_json_shape_dna,
    start_flight_recorder,
};

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use verprax_core::crypto::sha256_hex;
use verprax_core::http::{HttpRequest, HttpResponse, ServerHandle, spawn_http_server};
use verprax_core::json::Value;
use verprax_core::log;
use verprax_core::time::{format_unix_nanos, now_rfc3339, now_unix_ms, parse_rfc3339_to_unix_ms};
use verprax_core::vjson;
use verprax_domain::{CanonicalEvent, EventCategory, EventStatus, EvidenceClass};
use verprax_security::{RedactionPolicy, redact_attributes};
use verprax_store::LocalStore;

/// Maximum OTLP HTTP request body size (2 MiB).
pub const MAX_OTLP_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum spans or logs accepted per single OTLP batch request.
pub const MAX_RECORDS_PER_BATCH: usize = 500;

#[derive(Debug, Clone)]
pub struct RawOtlpSpan {
    pub event_id: Option<String>,
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub service_name: String,
    pub operation_name: String,
    pub event_type: Option<String>,
    pub timestamp: String,
    pub timestamp_unix_ms: i64,
    pub duration_ms: u64,
    pub status: Option<EventStatus>,
    pub attributes: BTreeMap<String, Value>,
}

#[derive(Debug, Clone)]
pub struct IngestionBatchReport {
    pub accepted: Vec<CanonicalEvent>,
    pub deduplicated_count: usize,
    pub redacted_field_count: usize,
    pub errors: Vec<String>,
}

/// Normalizes dynamic URL/operation segments so workflow discovery collapses cleanly:
/// e.g. `POST /orders/12345/items/550e8400-e29b-41d4-a716-446655440000` -> `POST /orders/:id/items/:uuid`.
pub fn normalize_operation_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((verb, path)) = trimmed.split_once(' ')
        && path.starts_with('/')
    {
        return format!(
            "{} {}",
            verb.to_ascii_uppercase(),
            normalize_path_segments(path)
        );
    }
    if trimmed.starts_with('/') {
        return normalize_path_segments(trimmed);
    }
    trimmed.to_string()
}

fn normalize_path_segments(path: &str) -> String {
    let without_query = path.split('?').next().unwrap_or(path);
    let segs: Vec<String> = without_query
        .split('/')
        .map(|seg| {
            if seg.is_empty() {
                String::new()
            } else if looks_like_uuid(seg) {
                ":uuid".into()
            } else if !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_digit()) {
                ":id".into()
            } else if seg.len() >= 16 && seg.bytes().all(|b| b.is_ascii_hexdigit()) {
                ":hex".into()
            } else {
                seg.to_string()
            }
        })
        .collect();
    segs.join("/")
}

fn looks_like_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b[8] == b'-'
        && b[13] == b'-'
        && b[18] == b'-'
        && b[23] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, &c)| matches!(i, 8 | 13 | 18 | 23) || c.is_ascii_hexdigit())
}

/// Parses OpenTelemetry OTLP/HTTP JSON (`resourceSpans`) OR canonical Verprax span batches (`spans`).
pub fn parse_otlp_json_payload(payload: &Value) -> Result<Vec<RawOtlpSpan>, String> {
    let mut out = Vec::new();

    if let Some(resource_spans) = payload.get_array("resourceSpans") {
        for rs in resource_spans {
            let resource_attrs = extract_otlp_attrs(
                rs.get("resource")
                    .and_then(|r| r.get_array("attributes"))
                    .unwrap_or(&[]),
            );
            let service_name = resource_attrs
                .get("service.name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("unknown-service")
                .to_string();

            let Some(scope_spans) = rs.get_array("scopeSpans") else {
                continue;
            };
            for ss in scope_spans {
                let Some(spans) = ss.get_array("spans") else {
                    continue;
                };
                for sp in spans {
                    if out.len() >= MAX_RECORDS_PER_BATCH {
                        return Err(format!(
                            "batch exceeds maximum span limit ({MAX_RECORDS_PER_BATCH})"
                        ));
                    }
                    let trace_id = sp.get_str("traceId").unwrap_or("").trim().to_string();
                    let span_id = sp.get_str("spanId").unwrap_or("").trim().to_string();
                    let parent_span_id = sp
                        .get_str("parentSpanId")
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(String::from);
                    let operation_name = sp.get_str("name").unwrap_or("").trim().to_string();

                    let start_ns = parse_u128_field(sp.get("startTimeUnixNano")).unwrap_or(0);
                    let end_ns = parse_u128_field(sp.get("endTimeUnixNano")).unwrap_or(start_ns);
                    let duration_ms = (end_ns.saturating_sub(start_ns) / 1_000_000) as u64;
                    let (timestamp, timestamp_unix_ms) = if start_ns > 0 {
                        (
                            format_unix_nanos(start_ns),
                            (start_ns / 1_000_000).min(i64::MAX as u128) as i64,
                        )
                    } else {
                        (now_rfc3339(), now_unix_ms())
                    };

                    let mut attributes = resource_attrs.clone();
                    if let Some(span_attrs) = sp.get_array("attributes") {
                        for (k, v) in extract_otlp_attrs(span_attrs) {
                            attributes.insert(k, v);
                        }
                    }
                    if let Some(msg) = sp.get("status").and_then(|s| s.get_str("message"))
                        && !msg.is_empty()
                    {
                        attributes.insert("otel.status_description".into(), Value::from(msg));
                    }
                    // Capture exception/event messages and types attached to the span
                    let mut saw_exception_event = false;
                    if let Some(events) = sp.get_array("events") {
                        let mut exc_messages = Vec::new();
                        for ev in events.iter().take(5) {
                            let ev_name = ev.get_str("name").unwrap_or("");
                            let ev_attrs =
                                extract_otlp_attrs(ev.get_array("attributes").unwrap_or(&[]));
                            if ev_name == "exception" || ev_attrs.contains_key("exception.message")
                            {
                                saw_exception_event = true;
                                let exc_type = ev_attrs
                                    .get("exception.type")
                                    .and_then(Value::as_str)
                                    .unwrap_or("");
                                let msg = ev_attrs
                                    .get("exception.message")
                                    .and_then(Value::as_str)
                                    .unwrap_or(ev_name);
                                if !exc_type.is_empty() {
                                    attributes
                                        .entry("exception.type".into())
                                        .or_insert_with(|| Value::from(exc_type));
                                    exc_messages.push(Value::from(format!("{exc_type}: {msg}")));
                                } else {
                                    exc_messages.push(Value::from(msg));
                                }
                            }
                        }
                        if !exc_messages.is_empty() {
                            attributes.insert("otel.exceptions".into(), Value::Array(exc_messages));
                        }
                    }

                    // Enrich generic span names like "HTTP" or "POST" with route/path semantics
                    let operation_name = enrich_operation_name(&operation_name, &attributes);

                    let status_code = sp
                        .get("status")
                        .and_then(|st| st.get_i64("code"))
                        .unwrap_or(0);
                    let http_status = attributes
                        .get("http.response.status_code")
                        .or_else(|| attributes.get("http.status_code"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    let status = if status_code == 2
                        || (status_code == 0 && (http_status >= 500 || saw_exception_event))
                    {
                        EventStatus::Error
                    } else {
                        EventStatus::Success
                    };

                    let event_type = if attributes.contains_key("http.method")
                        || attributes.contains_key("http.request.method")
                    {
                        "http.request"
                    } else if attributes.contains_key("db.system") {
                        "db.query"
                    } else if attributes.contains_key("rpc.system") {
                        "dep.rpc"
                    } else {
                        "span.observed"
                    };

                    out.push(RawOtlpSpan {
                        event_id: None,
                        trace_id,
                        span_id,
                        parent_span_id,
                        service_name: service_name.clone(),
                        operation_name,
                        event_type: Some(event_type.into()),
                        timestamp,
                        timestamp_unix_ms,
                        duration_ms,
                        status: Some(status),
                        attributes,
                    });
                }
            }
        }
        return Ok(out);
    }

    // Fallback: canonical Verprax JSON span batch (`{"spans": [...]}`)
    if let Some(spans) = payload.get_array("spans") {
        for raw in spans {
            if out.len() >= MAX_RECORDS_PER_BATCH {
                return Err(format!(
                    "batch exceeds maximum span limit ({MAX_RECORDS_PER_BATCH})"
                ));
            }
            let ts = raw
                .get_str("timestamp")
                .map(String::from)
                .unwrap_or_else(now_rfc3339);
            let ts_ms = parse_rfc3339_to_unix_ms(&ts).unwrap_or_else(now_unix_ms);
            let attrs = raw.get_object("attributes").cloned().unwrap_or_default();
            out.push(RawOtlpSpan {
                event_id: raw
                    .get_str("event_id")
                    .or_else(|| raw.get_str("eventId"))
                    .map(String::from),
                trace_id: raw
                    .get_str("trace_id")
                    .or_else(|| raw.get_str("traceId"))
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                span_id: raw
                    .get_str("span_id")
                    .or_else(|| raw.get_str("spanId"))
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                parent_span_id: raw
                    .get_str("parent_span_id")
                    .or_else(|| raw.get_str("parentSpanId"))
                    .map(String::from),
                service_name: raw
                    .get_str("service_name")
                    .or_else(|| raw.get_str("serviceName"))
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                operation_name: raw
                    .get_str("operation_name")
                    .or_else(|| raw.get_str("operationName"))
                    .unwrap_or("")
                    .trim()
                    .to_string(),
                event_type: raw
                    .get_str("event_type")
                    .or_else(|| raw.get_str("eventType"))
                    .map(String::from),
                timestamp: ts,
                timestamp_unix_ms: ts_ms,
                duration_ms: raw
                    .get_u64("duration_ms")
                    .or_else(|| raw.get_u64("durationMs"))
                    .unwrap_or(0),
                status: raw.get_str("status").map(EventStatus::parse),
                attributes: attrs,
            });
        }
    }

    Ok(out)
}

/// Parses OpenTelemetry OTLP/HTTP JSON Logs (`resourceLogs`) into canonical events correlated by `traceId`/`spanId`.
pub fn parse_otlp_logs_payload(payload: &Value) -> Result<Vec<RawOtlpSpan>, String> {
    let mut out = Vec::new();
    let Some(resource_logs) = payload.get_array("resourceLogs") else {
        return Ok(out);
    };
    for rl in resource_logs {
        let resource_attrs = extract_otlp_attrs(
            rl.get("resource")
                .and_then(|r| r.get_array("attributes"))
                .unwrap_or(&[]),
        );
        let service_name = resource_attrs
            .get("service.name")
            .and_then(Value::as_str)
            .unwrap_or("unknown-service")
            .to_string();
        let Some(scope_logs) = rl.get_array("scopeLogs") else {
            continue;
        };
        for sl in scope_logs {
            let Some(records) = sl.get_array("logRecords") else {
                continue;
            };
            for rec in records {
                if out.len() >= MAX_RECORDS_PER_BATCH {
                    return Err(format!(
                        "log batch exceeds maximum limit ({MAX_RECORDS_PER_BATCH})"
                    ));
                }
                let trace_id = rec
                    .get_str("traceId")
                    .filter(|s| !s.is_empty())
                    .unwrap_or("uncorrelated-log")
                    .to_string();
                let time_ns = parse_u128_field(rec.get("timeUnixNano")).unwrap_or(0);
                let (timestamp, ts_ms) = if time_ns > 0 {
                    (
                        format_unix_nanos(time_ns),
                        (time_ns / 1_000_000).min(i64::MAX as u128) as i64,
                    )
                } else {
                    (now_rfc3339(), now_unix_ms())
                };
                let sev = rec.get_i64("severityNumber").unwrap_or(9);
                let status = if sev >= 17 {
                    EventStatus::Error
                } else {
                    EventStatus::Success
                };
                let body_text = rec
                    .get("body")
                    .and_then(extract_otlp_any_value)
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_else(|| "log.record".into());
                let span_id = rec
                    .get_str("spanId")
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .unwrap_or_else(|| {
                        sha256_hex(format!("{trace_id}:{ts_ms}:{body_text}").as_bytes())[..16]
                            .to_string()
                    });

                let mut attributes = resource_attrs.clone();
                if let Some(rec_attrs) = rec.get_array("attributes") {
                    for (k, v) in extract_otlp_attrs(rec_attrs) {
                        attributes.insert(k, v);
                    }
                }
                attributes.insert(
                    "log.body".into(),
                    Value::from(body_text.chars().take(1000).collect::<String>()),
                );
                if let Some(st) = rec.get_str("severityText") {
                    attributes.insert("log.severity".into(), Value::from(st));
                }

                out.push(RawOtlpSpan {
                    event_id: None,
                    trace_id,
                    span_id,
                    parent_span_id: None,
                    service_name: service_name.clone(),
                    operation_name: format!(
                        "LOG {}",
                        body_text.chars().take(80).collect::<String>()
                    ),
                    event_type: Some("log.record".into()),
                    timestamp,
                    timestamp_unix_ms: ts_ms,
                    duration_ms: 0,
                    status: Some(status),
                    attributes,
                });
            }
        }
    }
    Ok(out)
}

fn enrich_operation_name(raw_name: &str, attrs: &BTreeMap<String, Value>) -> String {
    let trimmed = raw_name.trim();
    let generic = trimmed.is_empty()
        || matches!(
            trimmed.to_ascii_uppercase().as_str(),
            "HTTP" | "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS" | "REQUEST"
        );
    if !generic {
        return trimmed.to_string();
    }
    let method = attrs
        .get("http.request.method")
        .or_else(|| attrs.get("http.method"))
        .and_then(Value::as_str);
    let route = attrs
        .get("http.route")
        .or_else(|| attrs.get("url.path"))
        .or_else(|| attrs.get("http.target"))
        .and_then(Value::as_str);
    match (method, route) {
        (Some(m), Some(r)) if !r.trim().is_empty() => format!("{} {}", m.to_ascii_uppercase(), r),
        (Some(m), None) if trimmed.is_empty() => m.to_ascii_uppercase(),
        (None, Some(r)) if !r.trim().is_empty() => r.to_string(),
        _ => trimmed.to_string(),
    }
}

fn parse_u128_field(val: Option<&Value>) -> Option<u128> {
    let v = val?;
    v.as_u64()
        .map(|u| u as u128)
        .or_else(|| v.as_str().and_then(|s| s.parse::<u128>().ok()))
}

fn extract_otlp_attrs(list: &[Value]) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for attr in list {
        if let Some(key) = attr.get_str("key")
            && let Some(val) = attr.get("value").and_then(extract_otlp_any_value)
        {
            out.insert(key.to_string(), val);
        }
    }
    out
}

fn extract_otlp_any_value(v: &Value) -> Option<Value> {
    if let Some(s) = v.get_str("stringValue") {
        return Some(Value::String(s.to_string()));
    }
    if let Some(i) = v.get("intValue").and_then(|x| {
        x.as_i64()
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
    }) {
        return Some(Value::from(i));
    }
    if let Some(d) = v.get("doubleValue").and_then(Value::as_f64) {
        return Some(Value::from(d));
    }
    if let Some(b) = v.get_bool("boolValue") {
        return Some(Value::Bool(b));
    }
    if let Some(arr) = v.get("arrayValue").and_then(|a| a.get_array("values")) {
        let items: Vec<Value> = arr.iter().filter_map(extract_otlp_any_value).collect();
        return Some(Value::Array(items));
    }
    if let Some(kvs) = v.get("kvlistValue").and_then(|k| k.get_array("values")) {
        return Some(Value::Object(extract_otlp_attrs(kvs)));
    }
    None
}

/// Validates, deduplicates, recursively redacts, normalizes routes, and builds canonical events.
pub fn ingest_otlp_batch(
    workspace_id: &str,
    environment_name: &str,
    spans: Vec<RawOtlpSpan>,
    seen_hashes: &mut HashSet<String>,
    redaction_policy: &RedactionPolicy,
) -> IngestionBatchReport {
    let mut accepted = Vec::new();
    let mut deduplicated_count = 0usize;
    let mut redacted_field_count = 0usize;
    let mut errors = Vec::new();

    for raw in spans {
        if raw.service_name.trim().is_empty() {
            errors.push("empty service_name in telemetry record".into());
            continue;
        }
        if raw.operation_name.trim().is_empty() {
            errors.push("empty operation_name in telemetry record".into());
            continue;
        }
        if raw.trace_id.trim().is_empty() || raw.span_id.trim().is_empty() {
            errors.push("empty trace_id or span_id in telemetry record".into());
            continue;
        }

        let dedup_key = sha256_hex(
            format!(
                "{workspace_id}:{environment_name}:{}:{}:{}",
                raw.trace_id, raw.span_id, raw.operation_name
            )
            .as_bytes(),
        )[..24]
            .to_string();
        if !seen_hashes.insert(dedup_key.clone()) {
            deduplicated_count += 1;
            continue;
        }

        let (redacted_attrs, redacted_keys) = redact_attributes(&raw.attributes, redaction_policy);
        redacted_field_count += redacted_keys.len();

        let event_type = raw.event_type.unwrap_or_else(|| "span.observed".into());
        let category = classify_event_category(&event_type);
        let normalized_operation = normalize_operation_name(&raw.operation_name);

        accepted.push(CanonicalEvent {
            event_id: raw
                .event_id
                .unwrap_or_else(|| format!("ev-{}", &dedup_key[..12])),
            workspace_id: workspace_id.to_string(),
            environment_name: environment_name.to_string(),
            schema_version: "1.0".into(),
            event_type,
            category,
            source: "opentelemetry".into(),
            timestamp: raw.timestamp,
            timestamp_unix_ms: raw.timestamp_unix_ms,
            trace_id: raw.trace_id,
            span_id: raw.span_id,
            parent_span_id: raw.parent_span_id,
            service_name: raw.service_name,
            operation_name: raw.operation_name,
            normalized_operation,
            duration_ms: raw.duration_ms,
            status: raw.status.unwrap_or(EventStatus::Success),
            evidence_class: EvidenceClass::RuntimeObserved,
            attributes: redacted_attrs,
            redacted_fields: redacted_keys,
            fingerprint: dedup_key,
        });
    }

    IngestionBatchReport {
        accepted,
        deduplicated_count,
        redacted_field_count,
        errors,
    }
}

pub fn ensure_loopback_bind(addr: &SocketAddr, allow_non_loopback: bool) -> Result<(), String> {
    if !allow_non_loopback && !addr.ip().is_loopback() {
        return Err(format!(
            "refusing to bind listener to non-loopback address '{addr}' without --allow-non-loopback"
        ));
    }
    Ok(())
}

/// Starts the pure-Rust loopback-safe OTLP/HTTP JSON receiver (`POST /v1/traces`, `POST /v1/logs`, `GET /healthz`).
pub fn start_otlp_receiver(
    addr: SocketAddr,
    store: LocalStore,
    default_workspace_id: String,
    allow_non_loopback: bool,
) -> io::Result<ServerHandle> {
    ensure_loopback_bind(&addr, allow_non_loopback)
        .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e))?;

    let policy = RedactionPolicy::default();
    let seen = Arc::new(Mutex::new(HashSet::<String>::new()));

    spawn_http_server(addr, MAX_OTLP_BODY_BYTES, 4, move |req: HttpRequest| {
        if req.method == "GET" && req.path == "/healthz" {
            return HttpResponse::json(
                200,
                &vjson!({ "status": "ok", "otlp": true }).to_json_string(),
            );
        }
        if req.method != "POST" || (req.path != "/v1/traces" && req.path != "/v1/logs") {
            return HttpResponse::json(
                404,
                &vjson!({ "error": "expected POST /v1/traces or POST /v1/logs" }).to_json_string(),
            );
        }
        let body_str = match std::str::from_utf8(&req.body) {
            Ok(s) => s,
            Err(_) => {
                return HttpResponse::json(
                    400,
                    &vjson!({ "error": "OTLP body must be valid UTF-8 JSON" }).to_json_string(),
                );
            }
        };
        let payload = match Value::parse(body_str) {
            Ok(v) => v,
            Err(e) => {
                return HttpResponse::json(
                    400,
                    &vjson!({ "error": (e.to_string()) }).to_json_string(),
                );
            }
        };

        let raw_items = if req.path == "/v1/logs" {
            parse_otlp_logs_payload(&payload)
        } else {
            parse_otlp_json_payload(&payload)
        };
        let spans = match raw_items {
            Ok(s) => s,
            Err(e) => {
                return HttpResponse::json(
                    413,
                    &vjson!({ "status": "rejected", "error": e }).to_json_string(),
                );
            }
        };

        let env_name = req
            .header("x-verprax-environment")
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("local");

        // Route to an already-registered workspace ID if explicitly provided; never create arbitrary paths.
        let target_ws = req
            .header("x-verprax-workspace")
            .filter(|id| store.get_workspace(id).is_some())
            .unwrap_or(&default_workspace_id);

        let mut seen_guard = seen.lock().unwrap_or_else(|e| e.into_inner());
        if seen_guard.len() > 25_000 {
            seen_guard.clear();
        }
        let report = ingest_otlp_batch(target_ws, env_name, spans, &mut seen_guard, &policy);
        drop(seen_guard);

        let persisted = match store.insert_telemetry_events(target_ws, env_name, &report.accepted) {
            Ok(n) => n,
            Err(e) => {
                log::error(&format!("Failed to persist OTLP batch: {e}"));
                return HttpResponse::json(
                    500,
                    &vjson!({ "status": "error", "message": "failed to persist telemetry" })
                        .to_json_string(),
                );
            }
        };

        log::info(&format!(
            "OTLP {} accepted={persisted} dedup={} redacted={}",
            req.path, report.deduplicated_count, report.redacted_field_count
        ));

        HttpResponse::json(
            200,
            &vjson!({
                "status": "accepted",
                "persisted": persisted,
                "deduplicated": (report.deduplicated_count),
                "redacted_fields": (report.redacted_field_count),
                "errors": (report.errors)
            })
            .to_json_string(),
        )
    })
}

fn classify_event_category(event_type: &str) -> EventCategory {
    let lower = event_type.to_ascii_lowercase();
    if lower.starts_with("http.") {
        EventCategory::HttpOperation
    } else if lower.starts_with("browser.") {
        EventCategory::BrowserInteraction
    } else if lower.starts_with("state.") {
        EventCategory::StateTransition
    } else if lower.starts_with("db.") || lower.starts_with("dep.") {
        EventCategory::DependencyInteraction
    } else if lower.starts_with("log.") {
        EventCategory::Log
    } else if lower.starts_with("metric.") {
        EventCategory::Metric
    } else {
        EventCategory::Span
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_routes_and_parses_otlp_traces_and_logs() {
        assert_eq!(
            normalize_operation_name(
                "POST /orders/12345/items/550e8400-e29b-41d4-a716-446655440000"
            ),
            "POST /orders/:id/items/:uuid"
        );

        let payload = vjson!({
            "resourceSpans": [{
                "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "order-service" } }] },
                "scopeSpans": [{
                    "spans": [{
                        "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
                        "spanId": "00f067aa0ba902b7",
                        "name": "POST /orders/98765",
                        "startTimeUnixNano": "1765353600000000000",
                        "endTimeUnixNano": "1765353600042000000",
                        "status": { "code": 2, "message": "duplicate key violation" },
                        "attributes": [
                            { "key": "http.header.authorization", "value": { "stringValue": "Bearer secret_abc" } },
                            { "key": "customer.email", "value": { "stringValue": "bob@example.com" } }
                        ]
                    }]
                }]
            }]
        });

        let spans = parse_otlp_json_payload(&payload).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].duration_ms, 42);

        let mut seen = HashSet::new();
        let report = ingest_otlp_batch(
            "ws-1",
            "local",
            spans.clone(),
            &mut seen,
            &RedactionPolicy::default(),
        );
        assert_eq!(report.accepted.len(), 1);
        assert_eq!(report.accepted[0].normalized_operation, "POST /orders/:id");
        assert_eq!(report.accepted[0].redacted_fields.len(), 2);
        assert_eq!(report.accepted[0].status, EventStatus::Error);

        let dup = ingest_otlp_batch(
            "ws-1",
            "local",
            spans,
            &mut seen,
            &RedactionPolicy::default(),
        );
        assert_eq!(dup.accepted.len(), 0);
        assert_eq!(dup.deduplicated_count, 1);

        let logs_payload = vjson!({
            "resourceLogs": [{
                "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "order-service" } }] },
                "scopeLogs": [{
                    "logRecords": [{
                        "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
                        "severityNumber": 17,
                        "severityText": "ERROR",
                        "body": { "stringValue": "DB conflict for alice@example.com" }
                    }]
                }]
            }]
        });
        let logs = parse_otlp_logs_payload(&logs_payload).unwrap();
        let log_rep = ingest_otlp_batch(
            "ws-1",
            "local",
            logs,
            &mut seen,
            &RedactionPolicy::default(),
        );
        assert_eq!(log_rep.accepted.len(), 1);
        assert_eq!(log_rep.accepted[0].category, EventCategory::Log);
        assert!(
            log_rep.accepted[0].attributes["log.body"]
                .as_str()
                .unwrap()
                .contains("[REDACTED:email]")
        );
    }

    #[test]
    fn rejects_non_loopback_by_default() {
        let public_addr: SocketAddr = "0.0.0.0:4318".parse().unwrap();
        let local_addr: SocketAddr = "127.0.0.1:4318".parse().unwrap();
        assert!(ensure_loopback_bind(&public_addr, false).is_err());
        assert!(ensure_loopback_bind(&local_addr, false).is_ok());
    }

    #[test]
    fn infers_error_from_http_5xx_and_exceptions_and_enriches_generic_names() {
        let payload = vjson!({
            "resourceSpans": [{
                "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "checkout" } }] },
                "scopeSpans": [{
                    "spans": [
                        {
                            "traceId": "tr-503",
                            "spanId": "sp-503",
                            "name": "POST",
                            "attributes": [
                                { "key": "http.request.method", "value": { "stringValue": "POST" } },
                                { "key": "http.route", "value": { "stringValue": "/orders/99" } },
                                { "key": "http.response.status_code", "value": { "intValue": 503 } }
                            ]
                        },
                        {
                            "traceId": "tr-exc",
                            "spanId": "sp-exc",
                            "name": "db.insert",
                            "events": [{
                                "name": "exception",
                                "attributes": [
                                    { "key": "exception.type", "value": { "stringValue": "UniqueViolation" } },
                                    { "key": "exception.message", "value": { "stringValue": "duplicate key" } }
                                ]
                            }]
                        }
                    ]
                }]
            }]
        });
        let raw = parse_otlp_json_payload(&payload).unwrap();
        assert_eq!(raw.len(), 2);
        assert_eq!(raw[0].operation_name, "POST /orders/99");
        assert_eq!(raw[0].status, Some(EventStatus::Error));
        assert_eq!(raw[1].status, Some(EventStatus::Error));
        assert_eq!(
            raw[1]
                .attributes
                .get("exception.type")
                .and_then(Value::as_str),
            Some("UniqueViolation")
        );
    }
}
