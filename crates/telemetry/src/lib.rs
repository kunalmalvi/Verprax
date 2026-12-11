use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    routing::post,
};
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::net::SocketAddr;
use std::sync::Arc;
use thiserror::Error;
use tokio::sync::Mutex;
use uuid::Uuid;
use verprax_database::LocalDatabase;
use verprax_domain::{
    CanonicalEvent, EnvironmentId, EventCategory, EventStatus, EvidenceClass, ProjectId,
};
use verprax_security::{RedactionPolicy, redact_attributes};

/// Maximum OTLP HTTP request body size (2 MiB) to protect the local MCP process from telemetry floods.
pub const MAX_OTLP_BODY_BYTES: usize = 2 * 1024 * 1024;
/// Maximum spans accepted per single OTLP batch request.
pub const MAX_SPANS_PER_BATCH: usize = 500;

#[derive(Debug, Error)]
pub enum IngestionError {
    #[error("empty service_name in telemetry record")]
    MissingServiceName,
    #[error("empty operation_name in telemetry record")]
    MissingOperationName,
    #[error("empty trace_id or span_id")]
    MissingTraceCorrelation,
    #[error("batch exceeds maximum span limit ({0})")]
    BatchTooLarge(usize),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawOtlpSpan {
    pub event_id: Option<String>,
    pub trace_id: String,
    pub span_id: String,
    pub parent_span_id: Option<String>,
    pub service_name: String,
    pub operation_name: String,
    pub event_type: Option<String>,
    pub timestamp: DateTime<Utc>,
    pub duration_ms: u64,
    pub status: Option<EventStatus>,
    pub attributes: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestionBatchReport {
    pub accepted: Vec<CanonicalEvent>,
    pub deduplicated_count: usize,
    pub redacted_field_count: usize,
    pub errors: Vec<String>,
}

/// Parses standard OpenTelemetry OTLP/HTTP JSON (`resourceSpans -> scopeSpans -> spans`) into `RawOtlpSpan`s.
pub fn parse_otlp_json_payload(
    payload: &serde_json::Value,
) -> Result<Vec<RawOtlpSpan>, IngestionError> {
    let mut out = Vec::new();
    let Some(resource_spans) = payload.get("resourceSpans").and_then(|v| v.as_array()) else {
        return Ok(out);
    };

    for rs in resource_spans {
        let mut service_name = "unknown-service".to_string();
        if let Some(res_attrs) = rs
            .get("resource")
            .and_then(|r| r.get("attributes"))
            .and_then(|a| a.as_array())
        {
            for attr in res_attrs {
                if attr.get("key").and_then(|k| k.as_str()) == Some("service.name")
                    && let Some(sv) = attr.get("value").and_then(extract_otlp_any_value)
                    && let Some(s) = sv.as_str()
                {
                    service_name = s.to_string();
                }
            }
        }

        let Some(scope_spans) = rs.get("scopeSpans").and_then(|v| v.as_array()) else {
            continue;
        };

        for ss in scope_spans {
            let Some(spans) = ss.get("spans").and_then(|v| v.as_array()) else {
                continue;
            };
            for sp in spans {
                if out.len() >= MAX_SPANS_PER_BATCH {
                    return Err(IngestionError::BatchTooLarge(MAX_SPANS_PER_BATCH));
                }
                let trace_id = sp
                    .get("traceId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let span_id = sp
                    .get("spanId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();
                let parent_span_id = sp
                    .get("parentSpanId")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(String::from);
                let operation_name = sp
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string();

                let start_ns = parse_u64_field(sp.get("startTimeUnixNano")).unwrap_or(0);
                let end_ns = parse_u64_field(sp.get("endTimeUnixNano")).unwrap_or(start_ns);
                let duration_ms = end_ns.saturating_sub(start_ns) / 1_000_000;
                let timestamp = if start_ns > 0 {
                    Utc.timestamp_nanos(start_ns as i64)
                } else {
                    Utc::now()
                };

                let status_code = sp
                    .get("status")
                    .and_then(|st| st.get("code"))
                    .and_then(|c| c.as_i64())
                    .unwrap_or(1);
                let status = if status_code == 2 {
                    EventStatus::Error
                } else {
                    EventStatus::Success
                };

                let mut attributes = BTreeMap::new();
                if let Some(arr) = sp.get("attributes").and_then(|v| v.as_array()) {
                    for attr in arr {
                        if let Some(key) = attr.get("key").and_then(|k| k.as_str())
                            && let Some(val) = attr.get("value").and_then(extract_otlp_any_value)
                        {
                            attributes.insert(key.to_string(), val);
                        }
                    }
                }

                out.push(RawOtlpSpan {
                    event_id: None,
                    trace_id,
                    span_id,
                    parent_span_id,
                    service_name: service_name.clone(),
                    operation_name,
                    event_type: Some("http.span".into()),
                    timestamp,
                    duration_ms,
                    status: Some(status),
                    attributes,
                });
            }
        }
    }

    Ok(out)
}

fn parse_u64_field(val: Option<&serde_json::Value>) -> Option<u64> {
    let v = val?;
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
}

fn extract_otlp_any_value(v: &serde_json::Value) -> Option<serde_json::Value> {
    if let Some(s) = v.get("stringValue").and_then(|x| x.as_str()) {
        return Some(serde_json::Value::String(s.to_string()));
    }
    if let Some(i) = v.get("intValue").and_then(|x| {
        x.as_i64()
            .or_else(|| x.as_str().and_then(|s| s.parse().ok()))
    }) {
        return Some(serde_json::json!(i));
    }
    if let Some(d) = v.get("doubleValue").and_then(|x| x.as_f64()) {
        return Some(serde_json::json!(d));
    }
    if let Some(b) = v.get("boolValue").and_then(|x| x.as_bool()) {
        return Some(serde_json::Value::Bool(b));
    }
    None
}

/// Validates, deduplicates, redacts, and normalizes raw OTLP spans into canonical Verprax events.
pub fn ingest_otlp_batch(
    project_id: ProjectId,
    environment_id: EnvironmentId,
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
            errors.push(IngestionError::MissingServiceName.to_string());
            continue;
        }
        if raw.operation_name.trim().is_empty() {
            errors.push(IngestionError::MissingOperationName.to_string());
            continue;
        }
        if raw.trace_id.trim().is_empty() || raw.span_id.trim().is_empty() {
            errors.push(IngestionError::MissingTraceCorrelation.to_string());
            continue;
        }

        let dedup_key = compute_dedup_hash(&project_id, &environment_id, &raw);
        if !seen_hashes.insert(dedup_key.clone()) {
            deduplicated_count += 1;
            continue;
        }

        let (redacted_attrs, redacted_keys) = redact_attributes(&raw.attributes, redaction_policy);
        redacted_field_count += redacted_keys.len();

        let event_type = raw.event_type.unwrap_or_else(|| "span.observed".into());
        let category = classify_event_category(&event_type);

        accepted.push(CanonicalEvent {
            event_id: raw.event_id.unwrap_or(dedup_key),
            schema_version: "1.0".into(),
            project_id,
            environment_id,
            event_type,
            category,
            source: "opentelemetry".into(),
            timestamp: raw.timestamp,
            trace_id: raw.trace_id,
            span_id: raw.span_id,
            parent_span_id: raw.parent_span_id,
            service_name: raw.service_name,
            operation_name: raw.operation_name,
            duration_ms: raw.duration_ms,
            status: raw.status.unwrap_or(EventStatus::Success),
            evidence_class: EvidenceClass::RuntimeObserved,
            attributes: redacted_attrs,
        });
    }

    IngestionBatchReport {
        accepted,
        deduplicated_count,
        redacted_field_count,
        errors,
    }
}

#[derive(Clone)]
pub struct OtlpReceiverState {
    pub db: Arc<LocalDatabase>,
    pub default_workspace_id: String,
    pub policy: RedactionPolicy,
    pub seen_hashes: Arc<Mutex<HashSet<String>>>,
}

/// Builds a loopback-safe Axum router receiving OTLP/HTTP JSON traces at `POST /v1/traces`.
pub fn otlp_receiver_router(state: OtlpReceiverState) -> Router {
    Router::new()
        .route("/v1/traces", post(handle_otlp_traces))
        .layer(DefaultBodyLimit::max(MAX_OTLP_BODY_BYTES))
        .with_state(state)
}

async fn handle_otlp_traces(
    State(state): State<OtlpReceiverState>,
    headers: HeaderMap,
    Json(payload): Json<serde_json::Value>,
) -> (StatusCode, Json<serde_json::Value>) {
    let raw_spans = match parse_otlp_json_payload(&payload) {
        Ok(spans) => spans,
        Err(err) => {
            return (
                StatusCode::PAYLOAD_TOO_LARGE,
                Json(serde_json::json!({ "status": "rejected", "error": err.to_string() })),
            );
        }
    };

    let env_name = headers
        .get("x-verprax-environment")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("local")
        .to_string();

    let mut seen = state.seen_hashes.lock().await;
    if seen.len() > 25_000 {
        seen.clear();
    }
    let report = ingest_otlp_batch(
        ProjectId(Uuid::nil()),
        EnvironmentId(Uuid::nil()),
        raw_spans,
        &mut seen,
        &state.policy,
    );
    drop(seen);

    let persisted = match state
        .db
        .insert_telemetry_events(&state.default_workspace_id, &env_name, &report.accepted)
        .await
    {
        Ok(n) => n,
        Err(err) => {
            tracing::error!(error = %err, "Failed to persist OTLP telemetry batch");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(
                    serde_json::json!({ "status": "error", "message": "failed to store telemetry" }),
                ),
            );
        }
    };

    tracing::info!(
        accepted = persisted,
        deduplicated = report.deduplicated_count,
        redacted_fields = report.redacted_field_count,
        "Processed OTLP/HTTP trace batch"
    );

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "accepted",
            "persisted": persisted,
            "deduplicated": report.deduplicated_count,
            "redacted_fields": report.redacted_field_count,
            "errors": report.errors,
        })),
    )
}

/// Validates that an OTLP bind address is loopback-only (`127.0.0.1` or `::1`) unless explicitly allowed.
pub fn ensure_loopback_bind(addr: &SocketAddr, allow_non_loopback: bool) -> Result<(), String> {
    if !allow_non_loopback && !addr.ip().is_loopback() {
        return Err(format!(
            "refusing to bind OTLP receiver to non-loopback address '{addr}' by default"
        ));
    }
    Ok(())
}

fn compute_dedup_hash(project_id: &ProjectId, env_id: &EnvironmentId, raw: &RawOtlpSpan) -> String {
    let mut hasher = Sha256::new();
    hasher.update(project_id.to_string().as_bytes());
    hasher.update(env_id.to_string().as_bytes());
    hasher.update(raw.trace_id.as_bytes());
    hasher.update(raw.span_id.as_bytes());
    hasher.update(raw.operation_name.as_bytes());
    hex::encode(hasher.finalize())[..24].to_string()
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
    fn parses_otlp_json_and_redacts_secrets_with_dedup() {
        let payload = serde_json::json!({
            "resourceSpans": [{
                "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "order-service" } }] },
                "scopeSpans": [{
                    "spans": [{
                        "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
                        "spanId": "00f067aa0ba902b7",
                        "name": "POST /orders",
                        "startTimeUnixNano": "1765353600000000000",
                        "endTimeUnixNano": "1765353600042000000",
                        "status": { "code": 1 },
                        "attributes": [
                            { "key": "http.header.authorization", "value": { "stringValue": "Bearer topsecret" } },
                            { "key": "customer.email", "value": { "stringValue": "user@example.com" } }
                        ]
                    }]
                }]
            }]
        });
        let spans = parse_otlp_json_payload(&payload).unwrap();
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].duration_ms, 42);

        let mut seen = HashSet::new();
        let r1 = ingest_otlp_batch(
            ProjectId(Uuid::nil()),
            EnvironmentId(Uuid::nil()),
            spans.clone(),
            &mut seen,
            &RedactionPolicy::default(),
        );
        assert_eq!(r1.accepted.len(), 1);
        assert_eq!(
            r1.accepted[0].evidence_class,
            EvidenceClass::RuntimeObserved
        );
        assert_eq!(r1.redacted_field_count, 2);

        let r2 = ingest_otlp_batch(
            ProjectId(Uuid::nil()),
            EnvironmentId(Uuid::nil()),
            spans,
            &mut seen,
            &RedactionPolicy::default(),
        );
        assert_eq!(r2.accepted.len(), 0);
        assert_eq!(r2.deduplicated_count, 1);
    }

    #[test]
    fn rejects_non_loopback_otlp_bind_by_default() {
        let public_addr: SocketAddr = "0.0.0.0:4318".parse().unwrap();
        let local_addr: SocketAddr = "127.0.0.1:4318".parse().unwrap();
        assert!(ensure_loopback_bind(&public_addr, false).is_err());
        assert!(ensure_loopback_bind(&local_addr, false).is_ok());
    }
}
