import crypto from 'node:crypto';
import type { CanonicalEvent, EnvironmentRecord, ExecutionRun, RedactionPolicy } from '../src/engine/types';
import { evaluateReplaySafety, redactEventAttributes } from '../src/engine/verpraxEngine';
import type { StoredScenario } from './db';

export interface HttpExecutionOutcome {
  run: ExecutionRun;
  observedEvents: CanonicalEvent[];
  httpStatus?: number;
  responsePreview?: string;
  failedAssertions: string[];
}

/**
 * Executes a real outbound HTTP request for an approved scenario or sanitized replay,
 * strictly enforcing production safety lock, SSRF host allowlist, timeout, and redaction.
 */
export async function executeRealHttpScenario(params: {
  scenario: StoredScenario;
  environment: EnvironmentRecord;
  allowedReplayHosts: string[];
  redactionPolicy: RedactionPolicy;
}): Promise<HttpExecutionOutcome> {
  const { scenario, environment, allowedReplayHosts, redactionPolicy } = params;
  const runId = `run-${crypto.randomUUID().slice(0, 8)}`;
  const now = new Date().toISOString();

  if (!scenario.approved) {
    return {
      run: {
        id: runId,
        projectId: scenario.projectId,
        environmentId: environment.id,
        environmentName: environment.name,
        runKind: 'scenario',
        title: scenario.title,
        status: 'blocked',
        timestamp: now,
        durationMs: 0,
        summary: 'Execution blocked: scenario has not been approved yet.',
        evidenceRefs: [],
      },
      observedEvents: [],
      failedAssertions: ['Scenario approval required before execution.'],
    };
  }

  const safety = evaluateReplaySafety(environment, scenario.targetUrl, allowedReplayHosts, false);
  if (!safety.allowed) {
    return {
      run: {
        id: runId,
        projectId: scenario.projectId,
        environmentId: environment.id,
        environmentName: environment.name,
        runKind: 'scenario',
        title: scenario.title,
        status: 'blocked',
        timestamp: now,
        durationMs: 0,
        summary: safety.reason,
        evidenceRefs: [],
      },
      observedEvents: [],
      failedAssertions: [safety.reason],
    };
  }

  const method = scenario.httpMethod.toUpperCase();
  const timeoutMs = Math.min(Math.max(scenario.maxLatencyMs * 2, 1500), 15000);
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  const startedAt = performance.now();
  const traceId = `tr-exec-${crypto.randomUUID().slice(0, 12)}`;
  const spanId = `sp-${crypto.randomUUID().slice(0, 8)}`;

  try {
    const cleanHeaders: Record<string, string> = {};
    for (const [k, v] of Object.entries(scenario.requestHeaders || {})) {
      const lower = k.toLowerCase();
      if (lower !== 'host') cleanHeaders[k] = v;
    }

    const response = await fetch(scenario.targetUrl, {
      method,
      headers: cleanHeaders,
      body: method !== 'GET' && method !== 'HEAD' && scenario.requestBody ? scenario.requestBody : undefined,
      signal: controller.signal,
      redirect: 'manual',
    });

    const durationMs = Math.max(1, Math.round(performance.now() - startedAt));
    const rawBody = await response.text();
    const truncatedBody = rawBody.slice(0, 2000);

    const { attributes: redactedAttrs, redactedFields } = redactEventAttributes(
      {
        'http.method': method,
        'http.url': scenario.targetUrl,
        'http.status_code': response.status,
        'http.response.preview': truncatedBody,
      },
      redactionPolicy,
    );

    const failedAssertions: string[] = [];
    if (response.status !== scenario.expectedStatus) {
      failedAssertions.push(`Expected HTTP ${scenario.expectedStatus}, observed HTTP ${response.status}.`);
    }
    if (durationMs > scenario.maxLatencyMs) {
      failedAssertions.push(`Measured latency ${durationMs}ms exceeded threshold ${scenario.maxLatencyMs}ms.`);
    }
    if (scenario.expectedBodySubstring && !rawBody.includes(scenario.expectedBodySubstring)) {
      failedAssertions.push(`Response body did not contain required text "${scenario.expectedBodySubstring}".`);
    }
    if (scenario.prohibitedBodySubstring && rawBody.includes(scenario.prohibitedBodySubstring)) {
      failedAssertions.push(`Response body contained prohibited text "${scenario.prohibitedBodySubstring}".`);
    }

    const passed = failedAssertions.length === 0;
    const parsedUrl = new URL(scenario.targetUrl);

    const observedEvent: CanonicalEvent = {
      eventId: `ev-${crypto.randomUUID().slice(0, 10)}`,
      schemaVersion: '1.0',
      projectId: scenario.projectId,
      environmentId: environment.id,
      eventType: 'http.request',
      source: 'verprax-executor',
      timestamp: new Date().toISOString(),
      traceId,
      spanId,
      parentSpanId: null,
      serviceName: parsedUrl.hostname,
      operationName: `${method} ${parsedUrl.pathname}`,
      durationMs,
      status: passed ? 'success' : 'error',
      evidenceClass: 'observed',
      attributes: redactedAttrs,
      redactedFields,
    };

    return {
      run: {
        id: runId,
        projectId: scenario.projectId,
        environmentId: environment.id,
        environmentName: environment.name,
        runKind: 'scenario',
        title: scenario.title,
        status: passed ? 'passed' : 'failed',
        timestamp: now,
        durationMs,
        summary: passed
          ? `HTTP ${response.status} in ${durationMs}ms — all assertions passed (${redactedFields.length} fields redacted).`
          : `HTTP ${response.status} in ${durationMs}ms — ${failedAssertions.join(' ')}`,
        evidenceRefs: [traceId],
      },
      observedEvents: [observedEvent],
      httpStatus: response.status,
      responsePreview: String(redactedAttrs['http.response.preview'] ?? ''),
      failedAssertions,
    };
  } catch (err) {
    const durationMs = Math.max(1, Math.round(performance.now() - startedAt));
    const message = err instanceof Error ? err.message : String(err);

    const observedEvent: CanonicalEvent = {
      eventId: `ev-${crypto.randomUUID().slice(0, 10)}`,
      schemaVersion: '1.0',
      projectId: scenario.projectId,
      environmentId: environment.id,
      eventType: 'http.request',
      source: 'verprax-executor',
      timestamp: new Date().toISOString(),
      traceId,
      spanId,
      parentSpanId: null,
      serviceName: 'http-executor',
      operationName: `${method} ${scenario.targetUrl}`,
      durationMs,
      status: message.toLowerCase().includes('abort') ? 'timeout' : 'error',
      evidenceClass: 'observed',
      attributes: { 'error.message': message },
    };

    return {
      run: {
        id: runId,
        projectId: scenario.projectId,
        environmentId: environment.id,
        environmentName: environment.name,
        runKind: 'scenario',
        title: scenario.title,
        status: 'failed',
        timestamp: now,
        durationMs,
        summary: `Network/execution failure after ${durationMs}ms: ${message}`,
        evidenceRefs: [traceId],
      },
      observedEvents: [observedEvent],
      failedAssertions: [message],
    };
  } finally {
    clearTimeout(timer);
  }
}

export async function executeRealHttpReplay(params: {
  projectId: string;
  sourceTraceId: string;
  method: string;
  targetUrl: string;
  environment: EnvironmentRecord;
  allowedReplayHosts: string[];
  redactionPolicy: RedactionPolicy;
}): Promise<HttpExecutionOutcome> {
  const { projectId, sourceTraceId, method, targetUrl, environment, allowedReplayHosts, redactionPolicy } = params;
  const runId = `run-replay-${crypto.randomUUID().slice(0, 8)}`;
  const now = new Date().toISOString();

  const safety = evaluateReplaySafety(environment, targetUrl, allowedReplayHosts, false);
  if (!safety.allowed) {
    return {
      run: {
        id: runId,
        projectId,
        environmentId: environment.id,
        environmentName: environment.name,
        runKind: 'http_replay',
        title: `Replay ${sourceTraceId} -> ${environment.name}`,
        status: 'blocked',
        timestamp: now,
        durationMs: 0,
        summary: safety.reason,
        evidenceRefs: [sourceTraceId],
        missingInputs: safety.missingInputs,
        approximateNotice: safety.approximateNotice,
      },
      observedEvents: [],
      failedAssertions: [safety.reason],
    };
  }

  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 10000);
  const startedAt = performance.now();
  const replayTraceId = `tr-replay-${crypto.randomUUID().slice(0, 10)}`;
  const spanId = `sp-${crypto.randomUUID().slice(0, 8)}`;

  try {
    const response = await fetch(targetUrl, {
      method: method.toUpperCase(),
      signal: controller.signal,
      redirect: 'manual',
    });
    const durationMs = Math.max(1, Math.round(performance.now() - startedAt));
    const bodyText = (await response.text()).slice(0, 1500);
    const { attributes: redactedAttrs, redactedFields } = redactEventAttributes(
      {
        'http.method': method.toUpperCase(),
        'http.url': targetUrl,
        'http.status_code': response.status,
        'replay.source_trace_id': sourceTraceId,
        'http.response.preview': bodyText,
      },
      redactionPolicy,
    );

    const ok = response.status >= 200 && response.status < 400;
    const parsedUrl = new URL(targetUrl);

    return {
      run: {
        id: runId,
        projectId,
        environmentId: environment.id,
        environmentName: environment.name,
        runKind: 'http_replay',
        title: `Replay ${sourceTraceId} -> ${environment.name}`,
        status: ok ? 'passed' : 'failed',
        timestamp: now,
        durationMs,
        summary: `Real HTTP ${method.toUpperCase()} returned ${response.status} in ${durationMs}ms (${redactedFields.length} fields redacted).`,
        evidenceRefs: [sourceTraceId, replayTraceId],
        missingInputs: safety.missingInputs,
        approximateNotice: safety.approximateNotice,
      },
      observedEvents: [
        {
          eventId: `ev-${crypto.randomUUID().slice(0, 10)}`,
          schemaVersion: '1.0',
          projectId,
          environmentId: environment.id,
          eventType: 'http.request',
          source: 'verprax-replay',
          timestamp: new Date().toISOString(),
          traceId: replayTraceId,
          spanId,
          parentSpanId: null,
          serviceName: parsedUrl.hostname,
          operationName: `${method.toUpperCase()} ${parsedUrl.pathname}`,
          durationMs,
          status: ok ? 'success' : 'error',
          evidenceClass: 'simulated',
          attributes: redactedAttrs,
          redactedFields,
        },
      ],
      httpStatus: response.status,
      responsePreview: String(redactedAttrs['http.response.preview'] ?? ''),
      failedAssertions: ok ? [] : [`Replay returned HTTP ${response.status}`],
    };
  } catch (err) {
    const durationMs = Math.max(1, Math.round(performance.now() - startedAt));
    const message = err instanceof Error ? err.message : String(err);
    return {
      run: {
        id: runId,
        projectId,
        environmentId: environment.id,
        environmentName: environment.name,
        runKind: 'http_replay',
        title: `Replay ${sourceTraceId} -> ${environment.name}`,
        status: 'failed',
        timestamp: now,
        durationMs,
        summary: `Replay request failed after ${durationMs}ms: ${message}`,
        evidenceRefs: [sourceTraceId],
        missingInputs: safety.missingInputs,
        approximateNotice: safety.approximateNotice,
      },
      observedEvents: [],
      failedAssertions: [message],
    };
  } finally {
    clearTimeout(timer);
  }
}
