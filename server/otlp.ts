import crypto from 'node:crypto';
import type { CanonicalEvent, EventStatus, RedactionPolicy } from '../src/engine/types';
import { redactEventAttributes } from '../src/engine/verpraxEngine';

interface OtlpKeyValue {
  key: string;
  value?: {
    stringValue?: string;
    intValue?: string | number;
    doubleValue?: number;
    boolValue?: boolean;
  };
}

interface OtlpSpan {
  traceId?: string;
  spanId?: string;
  parentSpanId?: string;
  name?: string;
  startTimeUnixNano?: string | number;
  endTimeUnixNano?: string | number;
  attributes?: OtlpKeyValue[];
  status?: { code?: number; message?: string };
}

interface OtlpPayload {
  resourceSpans?: Array<{
    resource?: { attributes?: OtlpKeyValue[] };
    scopeSpans?: Array<{ spans?: OtlpSpan[] }>;
  }>;
  spans?: Array<Record<string, unknown>>;
}

function extractOtlpAttrs(list?: OtlpKeyValue[]): Record<string, string | number | boolean> {
  const out: Record<string, string | number | boolean> = {};
  if (!Array.isArray(list)) return out;
  for (const item of list) {
    if (!item?.key || !item.value) continue;
    if (typeof item.value.stringValue === 'string') out[item.key] = item.value.stringValue;
    else if (typeof item.value.boolValue === 'boolean') out[item.key] = item.value.boolValue;
    else if (typeof item.value.doubleValue === 'number') out[item.key] = item.value.doubleValue;
    else if (item.value.intValue !== undefined) out[item.key] = Number(item.value.intValue);
  }
  return out;
}

function nanoToIso(ns?: string | number): string {
  if (!ns) return new Date().toISOString();
  const num = typeof ns === 'number' ? ns : Number(ns);
  if (!Number.isFinite(num) || num <= 0) return new Date().toISOString();
  return new Date(Math.floor(num / 1_000_000)).toISOString();
}

function computeDurationMs(start?: string | number, end?: string | number): number {
  const s = Number(start ?? 0);
  const e = Number(end ?? 0);
  if (!Number.isFinite(s) || !Number.isFinite(e) || e <= s) return 0;
  return Math.max(0, Math.round((e - s) / 1_000_000));
}

export interface NormalizedIngestResult {
  events: CanonicalEvent[];
  redactedFieldCount: number;
  errors: string[];
}

/**
 * Parses either standard OpenTelemetry OTLP/HTTP JSON (`resourceSpans`)
 * or canonical Verprax span batches (`spans`), applying mandatory server-side redaction.
 */
export function parseAndRedactTelemetryPayload(
  projectId: string,
  environmentId: string,
  rawBody: unknown,
  policy: RedactionPolicy,
): NormalizedIngestResult {
  const events: CanonicalEvent[] = [];
  const errors: string[] = [];
  let redactedFieldCount = 0;

  if (!rawBody || typeof rawBody !== 'object') {
    return { events, redactedFieldCount, errors: ['Telemetry payload must be a JSON object.'] };
  }

  const body = rawBody as OtlpPayload;

  // Path A: Standard OpenTelemetry OTLP/HTTP JSON
  if (Array.isArray(body.resourceSpans)) {
    for (const rs of body.resourceSpans) {
      const resourceAttrs = extractOtlpAttrs(rs.resource?.attributes);
      const serviceName = String(resourceAttrs['service.name'] || '').trim();
      const versionTag = resourceAttrs['service.version']
        ? String(resourceAttrs['service.version'])
        : undefined;

      for (const ss of rs.scopeSpans ?? []) {
        for (const span of ss.spans ?? []) {
          const traceId = String(span.traceId || '').trim();
          const spanId = String(span.spanId || '').trim();
          const operationName = String(span.name || '').trim();
          const resolvedService = serviceName || 'unknown-service';

          if (!traceId || !spanId || !operationName) {
            errors.push('Skipped OTLP span missing traceId, spanId, or name.');
            continue;
          }

          const rawAttrs = { ...resourceAttrs, ...extractOtlpAttrs(span.attributes) };
          if (span.status?.message) {
            rawAttrs['otel.status_description'] = span.status.message;
          }
          const { attributes, redactedFields } = redactEventAttributes(rawAttrs, policy);
          redactedFieldCount += redactedFields.length;

          const status: EventStatus = span.status?.code === 2 ? 'error' : 'success';
          const eventType =
            'http.method' in attributes || 'http.request.method' in attributes
              ? 'http.request'
              : 'db.system' in attributes
                ? 'db.query'
                : 'span.observed';

          events.push({
            eventId: `ev-${crypto.randomUUID().slice(0, 12)}`,
            schemaVersion: '1.0',
            projectId,
            environmentId,
            eventType,
            source: 'opentelemetry-otlp',
            timestamp: nanoToIso(span.startTimeUnixNano),
            traceId,
            spanId,
            parentSpanId: span.parentSpanId ? String(span.parentSpanId) : null,
            serviceName: resolvedService,
            operationName,
            durationMs: computeDurationMs(span.startTimeUnixNano, span.endTimeUnixNano),
            status,
            evidenceClass: 'observed',
            attributes,
            redactedFields,
            versionTag,
          });
        }
      }
    }
    return { events, redactedFieldCount, errors };
  }

  // Path B: Canonical Verprax JSON span batch
  if (Array.isArray(body.spans)) {
    for (const raw of body.spans) {
      const serviceName = String(raw.serviceName ?? raw.service_name ?? '').trim();
      const operationName = String(raw.operationName ?? raw.operation_name ?? '').trim();
      const traceId = String(raw.traceId ?? raw.trace_id ?? '').trim();
      const spanId = String(raw.spanId ?? raw.span_id ?? '').trim();

      if (!serviceName || !operationName || !traceId || !spanId) {
        errors.push('Skipped canonical span missing serviceName, operationName, traceId, or spanId.');
        continue;
      }

      const rawAttrs =
        raw.attributes && typeof raw.attributes === 'object'
          ? (raw.attributes as Record<string, string | number | boolean>)
          : {};
      const { attributes, redactedFields } = redactEventAttributes(rawAttrs, policy);
      redactedFieldCount += redactedFields.length;

      const rawStatus = String(raw.status ?? 'success').toLowerCase();
      const status: EventStatus =
        rawStatus === 'error' || rawStatus === 'timeout' || rawStatus === 'cancelled'
          ? rawStatus
          : 'success';

      events.push({
        eventId: String(raw.eventId ?? raw.event_id ?? `ev-${crypto.randomUUID().slice(0, 12)}`),
        schemaVersion: '1.0',
        projectId,
        environmentId,
        eventType: String(raw.eventType ?? raw.event_type ?? 'span.observed'),
        source: String(raw.source ?? 'http-ingest'),
        timestamp: String(raw.timestamp ?? new Date().toISOString()),
        traceId,
        spanId,
        parentSpanId: raw.parentSpanId
          ? String(raw.parentSpanId)
          : raw.parent_span_id
            ? String(raw.parent_span_id)
            : null,
        serviceName,
        operationName,
        durationMs: Math.max(0, Number(raw.durationMs ?? raw.duration_ms ?? 0) || 0),
        status,
        evidenceClass: 'observed',
        attributes,
        redactedFields,
        versionTag: raw.versionTag
          ? String(raw.versionTag)
          : raw.version_tag
            ? String(raw.version_tag)
            : undefined,
      });
    }
    return { events, redactedFieldCount, errors };
  }

  return {
    events,
    redactedFieldCount,
    errors: ['Payload must contain either OTLP "resourceSpans" array or canonical "spans" array.'],
  };
}
