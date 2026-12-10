use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use thiserror::Error;
use verprax_domain::{
    CanonicalEvent, EnvironmentId, EventCategory, EventStatus, EvidenceClass, ProjectId,
};
use verprax_security::{redact_attributes, RedactionPolicy};

#[derive(Debug, Error)]
pub enum IngestionError {
    #[error("empty service_name in telemetry record")]
    MissingServiceName,
    #[error("empty operation_name in telemetry record")]
    MissingOperationName,
    #[error("empty trace_id or span_id")]
    MissingTraceCorrelation,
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
            evidence_class: EvidenceClass::Observed,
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
