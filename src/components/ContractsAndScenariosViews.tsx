import React, { useEffect, useMemo, useState } from 'react';
import type {
  CanonicalEvent,
  EnvironmentRecord,
  Project,
  RealityContractRecord,
  ScenarioCategory,
  ScenarioRecord,
} from '../engine/types';
import { STARTER_CONTRACT_TEMPLATE } from '../engine/brandInfo';
import { validateRealityContractYaml } from '../engine/verpraxEngine';
import type { HttpExecutionResponse } from '../api/client';
import { Check, Lock, Play, Plus, ShieldAlert } from 'lucide-react';

interface ContractsViewProps {
  contracts: RealityContractRecord[];
  onSaveContractYaml: (rawYaml: string, contractId?: string) => Promise<RealityContractRecord>;
}

export function BehaviourContractsView({
  contracts,
  onSaveContractYaml,
}: ContractsViewProps) {
  const [selectedId, setSelectedId] = useState<string>(contracts[0]?.id ?? '__new__');
  const active = contracts.find((c) => c.id === selectedId) ?? null;
  const [draft, setDraft] = useState<string>(
    active?.rawYaml ?? STARTER_CONTRACT_TEMPLATE,
  );
  const [savedNotice, setSavedNotice] = useState('');
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (selectedId !== '__new__' && !contracts.some((c) => c.id === selectedId)) {
      const next = contracts[0];
      if (next) {
        setSelectedId(next.id);
        setDraft(next.rawYaml);
      } else {
        setSelectedId('__new__');
        setDraft(STARTER_CONTRACT_TEMPLATE);
      }
    }
  }, [contracts, selectedId]);

  const liveReport = useMemo(() => validateRealityContractYaml(draft), [draft]);

  const handleSelect = (ctr: RealityContractRecord) => {
    setSelectedId(ctr.id);
    setDraft(ctr.rawYaml);
    setSavedNotice('');
  };

  const handleStartNew = () => {
    setSelectedId('__new__');
    setDraft(STARTER_CONTRACT_TEMPLATE);
    setSavedNotice('');
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const saved = await onSaveContractYaml(
        draft,
        selectedId === '__new__' ? undefined : selectedId,
      );
      setSelectedId(saved.id);
      setSavedNotice(
        saved.schemaValid
          ? `Persisted ${saved.contractKey} v${saved.version} to SQLite — Schema valid, awaiting live scenario verification.`
          : `Saved ${saved.contractKey} v${saved.version} draft with ${saved.errors.length} validation error(s).`,
      );
    } catch (err) {
      setSavedNotice(err instanceof Error ? err.message : 'Failed to save contract.');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4 border-b border-slate-200 dark:border-slate-800 pb-5">
        <div>
          <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
            Behaviour Contracts
          </h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
            Portable YAML invariants stored in SQLite and validated by schema and semantics. A contract is never marked runtime-verified until an approved live HTTP scenario passes.
          </p>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={handleStartNew}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
          >
            <Plus className="w-3.5 h-3.5" aria-hidden="true" />
            New Contract
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={handleSave}
            className="px-4 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white transition-colors whitespace-nowrap shrink-0"
          >
            {saving ? 'Saving...' : 'Validate & Save Version'}
          </button>
        </div>
      </div>

      {savedNotice && (
        <div
          role="status"
          className="px-4 py-2.5 text-xs rounded-xl bg-slate-100 dark:bg-slate-800/80 text-slate-800 dark:text-slate-200 border border-slate-200 dark:border-slate-700"
        >
          {savedNotice}
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <div className="lg:col-span-7 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <label
              htmlFor="contract-yaml-editor"
              className="text-xs font-medium text-slate-600 dark:text-slate-400 font-mono"
            >
              .verprax/contracts/{liveReport.contractId || 'new-contract'}.reality.yaml
            </label>
            <div className="flex flex-wrap items-center gap-1.5">
              {contracts.map((c) => (
                <button
                  key={c.id}
                  type="button"
                  onClick={() => handleSelect(c)}
                  className={`px-2.5 py-1 text-xs rounded-md font-mono ${
                    c.id === selectedId
                      ? 'bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900'
                      : 'text-slate-600 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800'
                  }`}
                >
                  {c.contractKey} v{c.version}
                </button>
              ))}
              {selectedId === '__new__' && (
                <span className="px-2.5 py-1 text-xs rounded-md font-mono bg-blue-700 text-white">
                  unsaved draft
                </span>
              )}
            </div>
          </div>

          <textarea
            id="contract-yaml-editor"
            value={draft}
            onChange={(e) => {
              setDraft(e.target.value);
              setSavedNotice('');
            }}
            rows={22}
            spellCheck={false}
            className="w-full p-4 font-mono text-xs leading-relaxed rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-[#0B0F17] text-slate-900 dark:text-slate-100 focus:outline-2 focus:outline-blue-600"
          />
        </div>

        <aside className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 space-y-5">
          <div className="space-y-1">
            <div className="text-xs font-medium text-slate-500 dark:text-slate-400">
              Live Validation Verdict
            </div>
            <div
              data-testid="contract-validation-status"
              className={`text-base font-semibold ${
                liveReport.schemaValid
                  ? 'text-emerald-700 dark:text-emerald-400'
                  : 'text-red-600 dark:text-red-400'
              }`}
            >
              {liveReport.schemaValid
                ? active?.runtimeVerified
                  ? 'Schema valid · Runtime verified'
                  : 'Schema valid · Runtime unverified'
                : `Schema invalid (${liveReport.errors.length} error${liveReport.errors.length === 1 ? '' : 's'})`}
            </div>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              Contract: <span className="font-mono">{liveReport.contractId}</span> · {liveReport.requirementCount} requirements · Services: {liveReport.services.join(', ') || 'none'}
            </p>
          </div>

          {liveReport.errors.length > 0 && (
            <div className="border-t border-slate-100 dark:border-slate-800 pt-4 space-y-2">
              <h3 className="text-xs font-semibold text-red-600 dark:text-red-400">
                Schema & Semantic Errors
              </h3>
              <ul className="space-y-1.5 text-xs text-red-700 dark:text-red-300 list-disc pl-4">
                {liveReport.errors.map((err, idx) => (
                  <li key={idx}>{err}</li>
                ))}
              </ul>
            </div>
          )}

          {liveReport.warnings.length > 0 && (
            <div className="border-t border-slate-100 dark:border-slate-800 pt-4 space-y-2">
              <h3 className="text-xs font-semibold text-amber-700 dark:text-amber-400">
                Safety Warnings
              </h3>
              <ul className="space-y-1.5 text-xs text-amber-800 dark:text-amber-300 list-disc pl-4">
                {liveReport.warnings.map((w, idx) => (
                  <li key={idx}>{w}</li>
                ))}
              </ul>
            </div>
          )}

          <div className="border-t border-slate-100 dark:border-slate-800 pt-4 space-y-2 text-xs text-slate-600 dark:text-slate-400">
            <h3 className="font-semibold text-slate-800 dark:text-slate-200">
              Verification Discipline
            </h3>
            <p className="leading-relaxed">
              Parsing a valid <code className="font-mono">verprax.reality.yaml</code> file proves syntax only. Runtime verification status remains{' '}
              <span className="font-medium text-slate-800 dark:text-slate-200">
                {active?.runtimeVerified ? 'Verified' : 'Unverified'}
              </span>{' '}
              until approved HTTP scenarios pass against a real service endpoint.
            </p>
          </div>
        </aside>
      </div>
    </div>
  );
}

interface ScenariosViewProps {
  project: Project;
  scenarios: ScenarioRecord[];
  environments: EnvironmentRecord[];
  onApproveScenario: (scenarioId: string) => Promise<void>;
  onRunScenario: (scenario: ScenarioRecord) => Promise<HttpExecutionResponse>;
  onCreateScenario: (input: {
    title: string;
    category: ScenarioCategory;
    sourceWorkflow: string;
    targetEnvironmentId: string;
    httpMethod: string;
    targetUrl: string;
    expectedStatus: number;
    maxLatencyMs: number;
    expectedBodySubstring?: string;
    prohibitedBodySubstring?: string;
  }) => Promise<void>;
}

const SCENARIO_CATEGORIES: ScenarioCategory[] = [
  'normal_operation',
  'boundary_condition',
  'invalid_input',
  'missing_data',
  'duplicate_operation',
  'concurrent_execution',
  'network_interruption',
  'timeout',
  'dependency_failure',
  'database_failure',
  'partial_transaction_failure',
  'recovery',
  'authentication_failure',
  'permission_failure',
  'unexpected_state_transition',
  'performance_threshold',
  'historical_incident_reproduction',
];

export function ScenariosView({
  project,
  scenarios,
  environments,
  onApproveScenario,
  onRunScenario,
  onCreateScenario,
}: ScenariosViewProps) {
  const [title, setTitle] = useState('');
  const [category, setCategory] = useState<ScenarioCategory>('normal_operation');
  const [httpMethod, setHttpMethod] = useState('GET');
  const [targetUrl, setTargetUrl] = useState('');
  const [expectedStatus, setExpectedStatus] = useState('200');
  const [maxLatencyMs, setMaxLatencyMs] = useState('2000');
  const [expectedBody, setExpectedBody] = useState('');
  const [prohibitedBody, setProhibitedBody] = useState('');
  const [targetEnv, setTargetEnv] = useState(
    environments.find((e) => e.kind !== 'production')?.id ?? environments[0]?.id ?? '',
  );
  const [error, setError] = useState('');
  const [creating, setCreating] = useState(false);
  const [runningId, setRunningId] = useState<string | null>(null);
  const [lastOutcome, setLastOutcome] = useState<HttpExecutionResponse | null>(null);

  const envById = new Map(environments.map((e) => [e.id, e]));

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!title.trim() || !targetUrl.trim()) {
      setError('Scenario title and real target HTTP URL are required.');
      return;
    }
    setError('');
    setCreating(true);
    try {
      await onCreateScenario({
        title: title.trim(),
        category,
        sourceWorkflow: 'Manual HTTP Verification',
        targetEnvironmentId: targetEnv || environments[0]?.id || '',
        httpMethod,
        targetUrl: targetUrl.trim(),
        expectedStatus: Number.parseInt(expectedStatus, 10) || 200,
        maxLatencyMs: Math.max(50, Number.parseInt(maxLatencyMs, 10) || 2000),
        expectedBodySubstring: expectedBody.trim() || undefined,
        prohibitedBodySubstring: prohibitedBody.trim() || undefined,
      });
      setTitle('');
      setTargetUrl('');
      setExpectedBody('');
      setProhibitedBody('');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to create scenario.');
    } finally {
      setCreating(false);
    }
  };

  const handleExecute = async (scn: ScenarioRecord) => {
    setRunningId(scn.id);
    setLastOutcome(null);
    try {
      const outcome = await onRunScenario(scn);
      setLastOutcome(outcome);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Scenario execution error.');
    } finally {
      setRunningId(null);
    }
  };

  return (
    <div className="space-y-6">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          Scenario Studio (Live HTTP Verification)
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Approved scenarios execute real outbound HTTP requests from the Verprax server against hosts in this project&apos;s SSRF allowlist ({project.allowedReplayHosts.join(', ') || 'none configured — configure in Projects'}), measure actual latency, validate assertions, redact responses, and record observed spans.
        </p>
      </div>

      {lastOutcome && (
        <div
          role="status"
          data-testid="scenario-run-outcome"
          className={`p-4 rounded-xl border text-xs space-y-2 ${
            lastOutcome.run.status === 'passed'
              ? 'bg-emerald-50 dark:bg-emerald-950/30 border-emerald-200 dark:border-emerald-900 text-emerald-900 dark:text-emerald-200'
              : lastOutcome.run.status === 'blocked'
                ? 'bg-amber-50 dark:bg-amber-950/30 border-amber-200 dark:border-amber-900 text-amber-900 dark:text-amber-200'
                : 'bg-red-50 dark:bg-red-950/30 border-red-200 dark:border-red-900 text-red-900 dark:text-red-200'
          }`}
        >
          <div className="font-semibold flex items-center justify-between gap-2">
            <span>
              {lastOutcome.run.title} — {lastOutcome.run.status.toUpperCase()}
            </span>
            <span className="font-mono tabular-nums">
              {lastOutcome.httpStatus ? `HTTP ${lastOutcome.httpStatus} · ` : ''}
              {lastOutcome.run.durationMs}ms
            </span>
          </div>
          <p className="leading-relaxed">{lastOutcome.run.summary}</p>
          {lastOutcome.responsePreview && (
            <pre className="p-2.5 rounded-lg bg-slate-950 text-slate-100 font-mono text-[11px] overflow-x-auto max-h-32">
              {lastOutcome.responsePreview}
            </pre>
          )}
        </div>
      )}

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <div className="lg:col-span-7 space-y-4">
          {scenarios.length === 0 ? (
            <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-8 text-center text-sm text-slate-500 dark:text-slate-400">
              No HTTP verification scenarios defined yet. Create one using the form on the right or propose scenarios from discovered Workflows.
            </div>
          ) : (
            scenarios.map((scn) => {
              const env = envById.get(scn.targetEnvironmentId);
              return (
                <article
                  key={scn.id}
                  className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 space-y-3"
                >
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="space-y-1">
                      <div className="text-xs font-mono text-slate-500 dark:text-slate-400">
                        {scn.category} · Target: {env?.name ?? scn.targetEnvironmentId} ·{' '}
                        {scn.approved ? 'Approved' : 'Awaiting Approval'}
                      </div>
                      <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                        {scn.title}
                      </h3>
                      {scn.targetUrl && (
                        <div className="text-xs font-mono text-blue-700 dark:text-blue-400 break-all">
                          {scn.httpMethod ?? 'GET'} {scn.targetUrl}
                        </div>
                      )}
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      {!scn.approved && (
                        <button
                          type="button"
                          onClick={() => onApproveScenario(scn.id)}
                          aria-label={`Approve scenario ${scn.title}`}
                          className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
                        >
                          <Check className="w-3.5 h-3.5" aria-hidden="true" />
                          Approve
                        </button>
                      )}
                      <button
                        type="button"
                        disabled={!scn.approved || runningId === scn.id}
                        onClick={() => handleExecute(scn)}
                        aria-label={`Execute scenario ${scn.title}`}
                        className={`inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg transition-colors whitespace-nowrap shrink-0 ${
                          scn.approved
                            ? 'bg-blue-700 hover:bg-blue-800 text-white'
                            : 'bg-slate-100 dark:bg-slate-800 text-slate-400 cursor-not-allowed'
                        }`}
                      >
                        <Play className="w-3.5 h-3.5" aria-hidden="true" />
                        {runningId === scn.id ? 'Executing...' : 'Run Live HTTP'}
                      </button>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 sm:grid-cols-2 gap-3 text-xs border-t border-slate-100 dark:border-slate-800 pt-3">
                    <div>
                      <div className="font-medium text-slate-600 dark:text-slate-400 mb-1">
                        Assertions
                      </div>
                      <ul className="space-y-1 text-slate-700 dark:text-slate-300 list-disc pl-4">
                        {scn.assertions.map((a, i) => (
                          <li key={i}>{a}</li>
                        ))}
                      </ul>
                    </div>
                    <div>
                      <div className="font-medium text-slate-600 dark:text-slate-400 mb-1">
                        Prohibited Side Effects
                      </div>
                      <ul className="space-y-1 text-slate-700 dark:text-slate-300 list-disc pl-4">
                        {scn.prohibitedSideEffects.map((p, i) => (
                          <li key={i}>{p}</li>
                        ))}
                      </ul>
                    </div>
                  </div>

                  {scn.lastRunStatus && (
                    <div className="text-xs font-mono pt-1">
                      Last live execution:{' '}
                      <span
                        className={
                          scn.lastRunStatus === 'passed'
                            ? 'text-emerald-700 dark:text-emerald-400 font-medium'
                            : scn.lastRunStatus === 'blocked'
                              ? 'text-amber-700 dark:text-amber-400 font-medium'
                              : 'text-red-600 dark:text-red-400 font-medium'
                        }
                      >
                        {scn.lastRunStatus.toUpperCase()}
                      </span>
                    </div>
                  )}
                </article>
              );
            })
          )}
        </div>

        <form
          onSubmit={handleCreate}
          className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 space-y-4"
        >
          <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            Create Live HTTP Verification Scenario
          </h3>
          <div className="space-y-3">
            <div>
              <label
                htmlFor="scn-title"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Scenario Title
              </label>
              <input
                id="scn-title"
                type="text"
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder="Verify health endpoint responds 200 within SLA"
                className="w-full px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
            <div className="grid grid-cols-3 gap-2">
              <div>
                <label
                  htmlFor="scn-method"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Method
                </label>
                <select
                  id="scn-method"
                  value={httpMethod}
                  onChange={(e) => setHttpMethod(e.target.value)}
                  className="w-full px-2.5 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                >
                  <option value="GET">GET</option>
                  <option value="POST">POST</option>
                  <option value="PUT">PUT</option>
                  <option value="HEAD">HEAD</option>
                </select>
              </div>
              <div className="col-span-2">
                <label
                  htmlFor="scn-url"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Target Endpoint URL (Allowlisted Host)
                </label>
                <input
                  id="scn-url"
                  type="url"
                  value={targetUrl}
                  onChange={(e) => setTargetUrl(e.target.value)}
                  placeholder="http://127.0.0.1:3000/api/v1/health"
                  className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
            </div>
            <div className="grid grid-cols-2 gap-2">
              <div>
                <label
                  htmlFor="scn-status"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Expected HTTP Status
                </label>
                <input
                  id="scn-status"
                  type="number"
                  value={expectedStatus}
                  onChange={(e) => setExpectedStatus(e.target.value)}
                  className="w-full px-3 py-2 text-xs font-mono tabular-nums rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
              <div>
                <label
                  htmlFor="scn-latency"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Max Latency (ms)
                </label>
                <input
                  id="scn-latency"
                  type="number"
                  min={50}
                  value={maxLatencyMs}
                  onChange={(e) => setMaxLatencyMs(e.target.value)}
                  className="w-full px-3 py-2 text-xs font-mono tabular-nums rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
            </div>
            <div>
              <label
                htmlFor="scn-cat"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Category (17 supported)
              </label>
              <select
                id="scn-cat"
                value={category}
                onChange={(e) => setCategory(e.target.value as ScenarioCategory)}
                className="w-full px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              >
                {SCENARIO_CATEGORIES.map((c) => (
                  <option key={c} value={c}>
                    {c}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label
                htmlFor="scn-env"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Target Environment
              </label>
              <select
                id="scn-env"
                value={targetEnv}
                onChange={(e) => setTargetEnv(e.target.value)}
                className="w-full px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              >
                {environments.map((env) => (
                  <option key={env.id} value={env.id}>
                    {env.name} ({env.kind})
                  </option>
                ))}
              </select>
            </div>
            <div className="grid grid-cols-2 gap-2">
              <div>
                <label
                  htmlFor="scn-body-inc"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Must Contain (optional)
                </label>
                <input
                  id="scn-body-inc"
                  type="text"
                  value={expectedBody}
                  onChange={(e) => setExpectedBody(e.target.value)}
                  placeholder="ok"
                  className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
              <div>
                <label
                  htmlFor="scn-body-exc"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Must Not Contain (optional)
                </label>
                <input
                  id="scn-body-exc"
                  type="text"
                  value={prohibitedBody}
                  onChange={(e) => setProhibitedBody(e.target.value)}
                  placeholder="stack_trace"
                  className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
            </div>
          </div>
          {error && (
            <p className="text-xs text-red-600 dark:text-red-400" role="alert">
              {error}
            </p>
          )}
          <button
            type="submit"
            disabled={creating}
            className="w-full inline-flex items-center justify-center gap-1.5 px-4 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white"
          >
            <Plus className="w-3.5 h-3.5" aria-hidden="true" />
            {creating ? 'Saving...' : 'Add Unapproved Scenario'}
          </button>
        </form>
      </div>
    </div>
  );
}

interface ReplayViewProps {
  project: Project;
  events: CanonicalEvent[];
  environments: EnvironmentRecord[];
  initialTraceId: string | null;
  onExecuteReplay: (input: {
    sourceTraceId: string;
    targetEnvironmentId: string;
    method: string;
    targetUrl: string;
  }) => Promise<HttpExecutionResponse>;
}

export function RealityReplayView({
  project,
  events,
  environments,
  initialTraceId,
  onExecuteReplay,
}: ReplayViewProps) {
  const uniqueTraces = useMemo(() => {
    const map = new Map<string, CanonicalEvent>();
    for (const ev of events) {
      if (!map.has(ev.traceId) || !ev.parentSpanId) {
        map.set(ev.traceId, ev);
      }
    }
    return [...map.values()];
  }, [events]);

  const [traceId, setTraceId] = useState(
    initialTraceId ?? uniqueTraces[0]?.traceId ?? 'manual-replay',
  );
  const [targetEnvId, setTargetEnvId] = useState(
    environments.find((e) => e.kind === 'production')?.id ?? environments[0]?.id ?? '',
  );
  const [method, setMethod] = useState('GET');
  const [targetUrl, setTargetUrl] = useState('');
  const [running, setRunning] = useState(false);
  const [outcome, setOutcome] = useState<HttpExecutionResponse | null>(null);
  const [error, setError] = useState('');

  const targetEnv = environments.find((e) => e.id === targetEnvId);

  const handleAttemptReplay = async () => {
    if (!targetUrl.trim()) {
      setError('Enter a target HTTP URL to execute the replay.');
      return;
    }
    setError('');
    setRunning(true);
    try {
      const res = await onExecuteReplay({
        sourceTraceId: traceId || 'manual-replay',
        targetEnvironmentId: targetEnvId,
        method,
        targetUrl: targetUrl.trim(),
      });
      setOutcome(res);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Replay request failed.');
    } finally {
      setRunning(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          Reality Replay Engine (Live HTTP Execution)
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Re-execute real HTTP requests against isolated sandboxes directly from the server. Production environments and non-allowlisted hosts are rejected server-side and audited in SQLite.
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <div className="lg:col-span-7 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
          <div>
            <label
              htmlFor="replay-trace-select"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              Source Observed Trace Reference
            </label>
            <select
              id="replay-trace-select"
              value={traceId}
              onChange={(e) => {
                setTraceId(e.target.value);
                setOutcome(null);
              }}
              className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
            >
              <option value="manual-replay">Manual HTTP Replay (no prior trace)</option>
              {uniqueTraces.map((tr) => (
                <option key={tr.traceId} value={tr.traceId}>
                  {tr.traceId} — {tr.operationName} ({tr.status})
                </option>
              ))}
            </select>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label
                htmlFor="replay-env-select"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Destination Environment
              </label>
              <select
                id="replay-env-select"
                value={targetEnvId}
                onChange={(e) => {
                  setTargetEnvId(e.target.value);
                  setOutcome(null);
                }}
                className="w-full px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              >
                {environments.map((env) => (
                  <option key={env.id} value={env.id}>
                    {env.name} ({env.kind})
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label
                htmlFor="replay-method-select"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                HTTP Method
              </label>
              <select
                id="replay-method-select"
                value={method}
                onChange={(e) => setMethod(e.target.value)}
                className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              >
                <option value="GET">GET</option>
                <option value="POST">POST</option>
                <option value="HEAD">HEAD</option>
              </select>
            </div>
            <div>
              <label
                htmlFor="replay-url-input"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Sandbox Endpoint URL
              </label>
              <input
                id="replay-url-input"
                type="url"
                value={targetUrl}
                onChange={(e) => setTargetUrl(e.target.value)}
                placeholder="http://127.0.0.1:3000/api/v1/health"
                className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
          </div>

          {error && (
            <p className="text-xs text-red-600 dark:text-red-400" role="alert">
              {error}
            </p>
          )}

          <div className="flex flex-wrap items-center gap-3 pt-1">
            <button
              type="button"
              disabled={running}
              onClick={handleAttemptReplay}
              className="inline-flex items-center gap-2 px-4 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white transition-colors whitespace-nowrap shrink-0"
            >
              <Play className="w-3.5 h-3.5" aria-hidden="true" />
              {running ? 'Executing Live Replay...' : 'Run Live Sanitized Replay'}
            </button>
            {targetEnv?.kind === 'production' && (
              <button
                type="button"
                onClick={() => {
                  const sandbox = environments.find((e) => e.kind === 'testing');
                  if (sandbox) setTargetEnvId(sandbox.id);
                  setOutcome(null);
                }}
                className="px-3.5 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
              >
                Re-target Test Sandbox
              </button>
            )}
          </div>

          {outcome && (
            <div
              role="status"
              data-testid="replay-result-banner"
              className={`p-4 rounded-xl border text-xs space-y-2 ${
                outcome.run.status === 'blocked'
                  ? 'bg-amber-50 dark:bg-amber-950/30 border-amber-200 dark:border-amber-900 text-amber-900 dark:text-amber-200'
                  : outcome.run.status === 'passed'
                    ? 'bg-emerald-50 dark:bg-emerald-950/30 border-emerald-200 dark:border-emerald-900 text-emerald-900 dark:text-emerald-200'
                    : 'bg-red-50 dark:bg-red-950/30 border-red-200 dark:border-red-900 text-red-900 dark:text-red-200'
              }`}
            >
              <div className="font-semibold flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5">
                  {outcome.run.status === 'blocked' ? (
                    <Lock className="w-4 h-4 shrink-0" aria-hidden="true" />
                  ) : (
                    <ShieldAlert className="w-4 h-4 shrink-0" aria-hidden="true" />
                  )}
                  <span>
                    {outcome.run.status === 'blocked'
                      ? 'Server Safety Guard Blocked Replay'
                      : outcome.run.status === 'passed'
                        ? 'Live HTTP Sandbox Replay Succeeded'
                        : 'Live HTTP Sandbox Replay Failed'}
                  </span>
                </span>
                <span className="font-mono tabular-nums">
                  {outcome.httpStatus ? `HTTP ${outcome.httpStatus} · ` : ''}
                  {outcome.run.durationMs}ms
                </span>
              </div>
              <p className="leading-relaxed">{outcome.run.summary}</p>
              {outcome.run.approximateNotice && (
                <p className="text-[11px] opacity-80">{outcome.run.approximateNotice}</p>
              )}
              {outcome.responsePreview && (
                <pre className="p-2.5 rounded-lg bg-slate-950 text-slate-100 font-mono text-[11px] overflow-x-auto max-h-32">
                  {outcome.responsePreview}
                </pre>
              )}
            </div>
          )}
        </div>

        <aside className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 space-y-4 text-xs text-slate-600 dark:text-slate-400">
          <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
            Server-Enforced Replay Guards
          </h3>
          <ul className="space-y-2 list-disc pl-4 leading-relaxed">
            <li>Production environments are read-only by default — direct production replay is blocked server-side and recorded in the audit log.</li>
            <li>Active SSRF allowlist for <span className="font-mono text-slate-800 dark:text-slate-200">{project.slug}</span>:{' '}
              <code className="font-mono text-slate-900 dark:text-slate-100">
                {project.allowedReplayHosts.length > 0 ? project.allowedReplayHosts.join(', ') : 'none (configure in Projects)'}
              </code>
            </li>
            <li>Cloud metadata IPs (169.254.169.254) and non-allowlisted hosts are unconditionally rejected before any socket is opened.</li>
            <li>All responses pass through the active redaction policy before previewing or storing observed spans.</li>
          </ul>
        </aside>
      </div>
    </div>
  );
}
