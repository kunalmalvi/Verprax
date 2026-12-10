import React, { useMemo, useState } from 'react';
import type { CanonicalEvent, EnvironmentRecord, Project } from '../engine/types';
import type { OtlpIngestResponse } from '../api/client';
import { Check, Copy, RotateCcw, ShieldCheck, Upload } from 'lucide-react';

interface RuntimeExplorerProps {
  project: Project;
  events: CanonicalEvent[];
  environments: EnvironmentRecord[];
  selectedTraceId: string | null;
  onSelectTrace: (traceId: string) => void;
  onSubmitOtlpPayload: (
    environmentId: string,
    payload: Record<string, unknown>,
  ) => Promise<OtlpIngestResponse>;
  onSendToReplay: (traceId: string) => void;
  lastIngestionNotice: string | null;
}

export function RuntimeExplorerView({
  project,
  events,
  environments,
  selectedTraceId,
  onSelectTrace,
  onSubmitOtlpPayload,
  onSendToReplay,
  lastIngestionNotice,
}: RuntimeExplorerProps) {
  const [serviceFilter, setServiceFilter] = useState('all');
  const [envFilter, setEnvFilter] = useState('all');
  const [statusFilter, setStatusFilter] = useState<'all' | 'success' | 'error'>('all');
  const [minDuration, setMinDuration] = useState('');

  const [ingestOpen, setIngestOpen] = useState(events.length === 0);
  const [ingestEnvId, setIngestEnvId] = useState(
    environments.find((e) => e.kind === 'testing')?.id ?? environments[0]?.id ?? '',
  );
  const [jsonInput, setJsonInput] = useState('');
  const [ingestError, setIngestError] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [copiedCurl, setCopiedCurl] = useState(false);

  const origin = typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:3000';
  const selectedIngestEnv =
    environments.find((e) => e.id === ingestEnvId) ?? environments[0];

  const curlSnippet = `curl -X POST ${origin}/v1/traces \\
  -H "Authorization: Bearer <YOUR_VPX_API_TOKEN>" \\
  -H "X-Verprax-Project: ${project.slug}" \\
  -H "X-Verprax-Environment: ${selectedIngestEnv?.name ?? 'test'}" \\
  -H "Content-Type: application/json" \\
  -d @otlp-trace-export.json`;

  const envMap = useMemo(
    () => new Map(environments.map((e) => [e.id, e])),
    [environments],
  );

  const services = useMemo(
    () => Array.from(new Set(events.map((e) => e.serviceName))).sort(),
    [events],
  );

  const traces = useMemo(() => {
    const grouped = new Map<string, CanonicalEvent[]>();
    for (const ev of events) {
      const list = grouped.get(ev.traceId) ?? [];
      list.push(ev);
      grouped.set(ev.traceId, list);
    }

    const minDurNum = Number.parseInt(minDuration, 10) || 0;

    return [...grouped.entries()]
      .map(([traceId, spans]) => {
        const ordered = [...spans].sort((a, b) => a.timestamp.localeCompare(b.timestamp));
        const root = ordered.find((s) => !s.parentSpanId) ?? ordered[0];
        const maxDuration = Math.max(...ordered.map((s) => s.durationMs), 0);
        const hasError = ordered.some((s) => s.status !== 'success');
        const redactedTotal = ordered.reduce(
          (acc, s) => acc + (s.redactedFields?.length ?? 0),
          0,
        );
        return {
          traceId,
          root,
          spans: ordered,
          maxDuration,
          hasError,
          redactedTotal,
          environment: envMap.get(root.environmentId),
          servicesInTrace: Array.from(new Set(ordered.map((s) => s.serviceName))),
        };
      })
      .filter((t) => {
        if (serviceFilter !== 'all' && !t.servicesInTrace.includes(serviceFilter)) return false;
        if (envFilter !== 'all' && t.root.environmentId !== envFilter) return false;
        if (statusFilter === 'error' && !t.hasError) return false;
        if (statusFilter === 'success' && t.hasError) return false;
        if (minDurNum > 0 && t.maxDuration < minDurNum) return false;
        return true;
      })
      .sort((a, b) => b.root.timestamp.localeCompare(a.root.timestamp));
  }, [events, serviceFilter, envFilter, statusFilter, minDuration, envMap]);

  const activeTrace =
    traces.find((t) => t.traceId === selectedTraceId) ?? traces[0] ?? null;

  const handleFileUpload = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const text = await file.text();
    setJsonInput(text);
    setIngestError('');
  };

  const handleSubmitPayload = async (e: React.FormEvent) => {
    e.preventDefault();
    setIngestError('');
    if (!jsonInput.trim()) {
      setIngestError('Paste or upload an OpenTelemetry OTLP JSON (`resourceSpans`) or canonical `spans` document.');
      return;
    }
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(jsonInput) as Record<string, unknown>;
    } catch {
      setIngestError('Invalid JSON payload.');
      return;
    }

    setSubmitting(true);
    try {
      await onSubmitOtlpPayload(selectedIngestEnv?.id ?? ingestEnvId, parsed);
      setJsonInput('');
    } catch (err) {
      setIngestError(err instanceof Error ? err.message : 'OTLP ingestion failed.');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4 border-b border-slate-200 dark:border-slate-800 pb-5">
        <div>
          <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
            Runtime Explorer
          </h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
            Inspect live OpenTelemetry traces persisted in SQLite, nested span waterfalls, and server-side secret redaction.
          </p>
        </div>
        <button
          type="button"
          onClick={() => setIngestOpen((v) => !v)}
          className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 text-white transition-colors whitespace-nowrap shrink-0"
        >
          <Upload className="w-3.5 h-3.5" aria-hidden="true" />
          {ingestOpen ? 'Hide OTLP Ingestion' : 'Ingest OTLP JSON'}
        </button>
      </div>

      {lastIngestionNotice && (
        <div
          role="status"
          className="flex items-center gap-2 px-4 py-3 text-xs rounded-xl bg-emerald-50 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-900 text-emerald-900 dark:text-emerald-200"
        >
          <ShieldCheck className="w-4 h-4 shrink-0" aria-hidden="true" />
          <span>{lastIngestionNotice}</span>
        </div>
      )}

      {/* Real OTLP Receiver & JSON Upload Panel */}
      {ingestOpen && (
        <section className="grid grid-cols-1 lg:grid-cols-12 gap-6 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6">
          <div className="lg:col-span-5 space-y-3">
            <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              Live OpenTelemetry OTLP/HTTP Receiver
            </h3>
            <p className="text-xs text-slate-600 dark:text-slate-400 leading-relaxed">
              Point any OpenTelemetry SDK or collector directly to <code className="font-mono">{origin}/v1/traces</code> using a scoped <code className="font-mono">vpx_</code> API token from Integrations. Server-side SHA-256 deduplication and secret redaction run before SQLite insertion.
            </p>
            <div className="relative">
              <pre className="p-3.5 rounded-lg bg-slate-950 text-slate-100 font-mono text-[11px] overflow-x-auto leading-relaxed">
                {curlSnippet}
              </pre>
              <button
                type="button"
                onClick={() => {
                  navigator.clipboard?.writeText(curlSnippet);
                  setCopiedCurl(true);
                  setTimeout(() => setCopiedCurl(false), 1800);
                }}
                className="mt-2 inline-flex items-center gap-1 px-2.5 py-1 text-xs rounded-md border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800"
              >
                {copiedCurl ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
                {copiedCurl ? 'Copied curl command' : 'Copy curl command'}
              </button>
            </div>
          </div>

          <form onSubmit={handleSubmitPayload} className="lg:col-span-7 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <label
                htmlFor="otlp-json-input"
                className="text-sm font-semibold text-slate-900 dark:text-slate-100"
              >
                Submit Real OTLP / Canonical Spans JSON
              </label>
              <div className="flex items-center gap-2">
                <label htmlFor="ingest-env-select" className="text-xs text-slate-500 dark:text-slate-400">
                  Target Env
                </label>
                <select
                  id="ingest-env-select"
                  value={selectedIngestEnv?.id ?? ''}
                  onChange={(e) => setIngestEnvId(e.target.value)}
                  className="px-2.5 py-1 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                >
                  {environments.map((env) => (
                    <option key={env.id} value={env.id}>
                      {env.name} ({env.kind})
                    </option>
                  ))}
                </select>
                <label className="inline-flex items-center gap-1 px-2.5 py-1 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 cursor-pointer">
                  <span>Load .json file</span>
                  <input
                    type="file"
                    accept=".json,application/json"
                    onChange={handleFileUpload}
                    className="sr-only"
                  />
                </label>
              </div>
            </div>
            <textarea
              id="otlp-json-input"
              rows={7}
              value={jsonInput}
              onChange={(e) => setJsonInput(e.target.value)}
              spellCheck={false}
              placeholder='{"resourceSpans":[{"resource":{"attributes":[{"key":"service.name","value":{"stringValue":"my-api"}}]},"scopeSpans":[{"spans":[{"traceId":"...","spanId":"...","name":"GET /orders","startTimeUnixNano":"...","endTimeUnixNano":"..."}]}]}]}'
              className="w-full p-3 font-mono text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-[#0B0F17] text-slate-900 dark:text-slate-100"
            />
            {ingestError && (
              <p className="text-xs text-red-600 dark:text-red-400" role="alert">
                {ingestError}
              </p>
            )}
            <div className="flex items-center justify-end">
              <button
                type="submit"
                disabled={submitting}
                className="px-4 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white"
              >
                {submitting ? 'Ingesting & Redacting...' : 'Ingest & Persist to SQLite'}
              </button>
            </div>
          </form>
        </section>
      )}

      {/* Filters bar */}
      <div className="flex flex-wrap items-center gap-3 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-4">
        <div className="flex items-center gap-2">
          <label htmlFor="trace-env" className="text-xs font-medium text-slate-600 dark:text-slate-400">
            Environment
          </label>
          <select
            id="trace-env"
            value={envFilter}
            onChange={(e) => setEnvFilter(e.target.value)}
            className="px-2.5 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
          >
            <option value="all">All</option>
            {environments.map((env) => (
              <option key={env.id} value={env.id}>
                {env.name}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-2">
          <label htmlFor="trace-service" className="text-xs font-medium text-slate-600 dark:text-slate-400">
            Service
          </label>
          <select
            id="trace-service"
            value={serviceFilter}
            onChange={(e) => setServiceFilter(e.target.value)}
            className="px-2.5 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
          >
            <option value="all">All</option>
            {services.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
        </div>

        <div className="flex items-center gap-2">
          <label htmlFor="trace-status" className="text-xs font-medium text-slate-600 dark:text-slate-400">
            Status
          </label>
          <select
            id="trace-status"
            value={statusFilter}
            onChange={(e) => setStatusFilter(e.target.value as 'all' | 'success' | 'error')}
            className="px-2.5 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
          >
            <option value="all">All</option>
            <option value="success">Success only</option>
            <option value="error">Errors / Timeouts</option>
          </select>
        </div>

        <div className="flex items-center gap-2">
          <label htmlFor="trace-min-ms" className="text-xs font-medium text-slate-600 dark:text-slate-400">
            Min ms
          </label>
          <input
            id="trace-min-ms"
            type="number"
            min={0}
            value={minDuration}
            onChange={(e) => setMinDuration(e.target.value)}
            placeholder="0"
            className="w-20 px-2.5 py-1.5 text-xs font-mono tabular-nums rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
          />
        </div>
      </div>

      {/* Split Traces Table + Nested Span Timeline */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <div className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden">
          <div className="px-4 py-3 border-b border-slate-200 dark:border-slate-800 text-xs font-medium text-slate-500 dark:text-slate-400 font-mono tabular-nums">
            {traces.length} matching traces
          </div>
          {traces.length === 0 ? (
            <p className="p-6 text-sm text-slate-500 dark:text-slate-400">
              No persisted traces yet. Submit an OTLP JSON payload above or execute a live HTTP scenario.
            </p>
          ) : (
            <div className="divide-y divide-slate-100 dark:divide-slate-800/80 max-h-[540px] overflow-y-auto">
              {traces.map((t) => {
                const selected = activeTrace?.traceId === t.traceId;
                return (
                  <button
                    key={t.traceId}
                    type="button"
                    onClick={() => onSelectTrace(t.traceId)}
                    className={`w-full text-left px-4 py-3.5 transition-colors block ${
                      selected
                        ? 'bg-blue-50/70 dark:bg-blue-950/30'
                        : 'hover:bg-slate-50 dark:hover:bg-slate-800/40'
                    }`}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                        {t.root.operationName}
                      </span>
                      <span
                        className={`text-xs font-medium shrink-0 ${
                          t.hasError
                            ? 'text-red-600 dark:text-red-400'
                            : 'text-emerald-700 dark:text-emerald-400'
                        }`}
                      >
                        {t.hasError ? 'Error' : 'Success'}
                      </span>
                    </div>
                    <div className="mt-1 text-xs font-mono tabular-nums text-slate-500 dark:text-slate-400">
                      {t.traceId} · {t.environment?.name ?? 'env'} · {t.maxDuration}ms · {t.spans.length} spans
                    </div>
                  </button>
                );
              })}
            </div>
          )}
        </div>

        <div className="lg:col-span-7 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-5">
          {activeTrace ? (
            <>
              <div className="flex flex-wrap items-start justify-between gap-4 border-b border-slate-100 dark:border-slate-800 pb-4">
                <div>
                  <div className="text-xs font-mono text-slate-500 dark:text-slate-400">
                    Trace {activeTrace.traceId} · {activeTrace.environment?.name} ({activeTrace.environment?.kind}) · {activeTrace.root.versionTag ?? 'untagged'}
                  </div>
                  <h3 className="mt-1 text-base font-semibold text-slate-900 dark:text-slate-100">
                    {activeTrace.root.serviceName} / {activeTrace.root.operationName}
                  </h3>
                </div>
                <button
                  type="button"
                  onClick={() => onSendToReplay(activeTrace.traceId)}
                  className="inline-flex items-center gap-1.5 px-3.5 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
                >
                  <RotateCcw className="w-3.5 h-3.5" aria-hidden="true" />
                  Open in Reality Replay
                </button>
              </div>

              <div className="space-y-3">
                <h4 className="text-xs font-semibold text-slate-700 dark:text-slate-300">
                  Nested Span Timeline ({activeTrace.spans.length} spans · {activeTrace.redactedTotal} redacted fields)
                </h4>
                {activeTrace.spans.map((sp) => {
                  const depth = sp.parentSpanId ? (sp.parentSpanId === activeTrace.root.spanId ? 1 : 2) : 0;
                  const pct = Math.max(
                    6,
                    Math.min(100, Math.round((sp.durationMs / Math.max(activeTrace.maxDuration, 1)) * 100)),
                  );
                  return (
                    <div
                      key={sp.spanId}
                      style={{ marginLeft: `${depth * 18}px` }}
                      className="border border-slate-200 dark:border-slate-800 rounded-lg p-3.5 space-y-2.5"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                        <div className="font-mono font-medium text-slate-900 dark:text-slate-100">
                          {sp.serviceName} <span className="text-slate-400">::</span> {sp.operationName}
                        </div>
                        <div className="font-mono tabular-nums text-slate-600 dark:text-slate-400">
                          {sp.durationMs}ms ·{' '}
                          <span
                            className={
                              sp.status !== 'success'
                                ? 'text-red-600 dark:text-red-400 font-medium'
                                : 'text-emerald-700 dark:text-emerald-400'
                            }
                          >
                            {sp.status}
                          </span>
                        </div>
                      </div>
                      <div className="w-full h-1.5 rounded-full bg-slate-100 dark:bg-slate-800 overflow-hidden">
                        <div
                          className={`h-full rounded-full ${
                            sp.status !== 'success' ? 'bg-red-600' : 'bg-blue-600'
                          }`}
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-x-4 gap-y-1 text-xs font-mono">
                        {Object.entries(sp.attributes).map(([k, v]) => {
                          const isRedacted = String(v).includes('[REDACTED:');
                          return (
                            <div key={k} className="break-all">
                              <span className="text-slate-500 dark:text-slate-400">{k}: </span>
                              <span
                                className={
                                  isRedacted
                                    ? 'text-amber-700 dark:text-amber-400 font-medium'
                                    : 'text-slate-800 dark:text-slate-200'
                                }
                              >
                                {String(v)}
                              </span>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  );
                })}
              </div>
            </>
          ) : (
            <p className="text-sm text-slate-500 dark:text-slate-400">
              Select a trace from the list to inspect its nested spans and redacted attributes.
            </p>
          )}
        </div>
      </div>
    </div>
  );
}
