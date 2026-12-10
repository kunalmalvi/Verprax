import React, { useMemo, useState } from 'react';
import type {
  ApiTokenRecord,
  AuditEntry,
  BehaviourFinding,
  CanonicalEvent,
  EnvironmentRecord,
  ExecutionRun,
  Project,
  RealityContractRecord,
  RedactionPolicy,
} from '../engine/types';
import {
  assessCodeChangeImpact,
  compareBehaviourRuns,
  discoverWorkflowsFromEvents,
  MCP_TOOL_CATALOG,
} from '../engine/verpraxEngine';
import {
  BRAND_METADATA,
  BRAND_SCREENING_SUMMARY,
  RUST_WORKSPACE_MANIFEST,
} from '../engine/brandInfo';
import {
  AlertTriangle,
  Check,
  Copy,
  KeyRound,
  LogOut,
  Play,
  Terminal,
  Trash2,
} from 'lucide-react';

interface ComparisonsProps {
  projectId: string;
  events: CanonicalEvent[];
  environments: EnvironmentRecord[];
  contracts: RealityContractRecord[];
  onInspectTrace: (traceId: string) => void;
}

export function ComparisonsView({
  projectId,
  events,
  environments,
  contracts,
  onInspectTrace,
}: ComparisonsProps) {
  const [baselineEnvId, setBaselineEnvId] = useState(
    environments.find((e) => e.kind === 'testing')?.id ?? environments[0]?.id ?? '',
  );
  const [candidateEnvId, setCandidateEnvId] = useState(
    environments.find((e) => e.kind === 'staging')?.id ??
      environments[1]?.id ??
      environments[0]?.id ??
      '',
  );

  const [changeRef, setChangeRef] = useState('HEAD');
  const [changedServicesInput, setChangedServicesInput] = useState('');

  const baselineWfs = useMemo(
    () => discoverWorkflowsFromEvents(projectId, events, baselineEnvId),
    [projectId, events, baselineEnvId],
  );
  const candidateWfs = useMemo(
    () => discoverWorkflowsFromEvents(projectId, events, candidateEnvId),
    [projectId, events, candidateEnvId],
  );
  const findings = useMemo(
    () => compareBehaviourRuns(baselineWfs, candidateWfs),
    [baselineWfs, candidateWfs],
  );

  const allWorkflows = useMemo(
    () => discoverWorkflowsFromEvents(projectId, events),
    [projectId, events],
  );

  const assessment = useMemo(
    () =>
      assessCodeChangeImpact(
        changeRef,
        changedServicesInput
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean),
        allWorkflows,
        contracts,
      ),
    [changeRef, changedServicesInput, allWorkflows, contracts],
  );

  return (
    <div className="space-y-8">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          Behaviour Comparisons & Change Impact Assessment
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Compare observed runtime telemetry across environments and evaluate proposed code changes against persisted workflows and contracts.
        </p>
      </div>

      {/* Environment/Version diff */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-5">
        <div className="flex flex-wrap items-center justify-between gap-4">
          <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            Observed Drift Comparison
          </h3>
          <div className="flex flex-wrap items-center gap-3 text-xs">
            <label htmlFor="cmp-base" className="text-slate-500 dark:text-slate-400">
              Baseline
            </label>
            <select
              id="cmp-base"
              value={baselineEnvId}
              onChange={(e) => setBaselineEnvId(e.target.value)}
              className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
            >
              {environments.map((e) => (
                <option key={e.id} value={e.id}>
                  {e.name} ({e.kind})
                </option>
              ))}
            </select>
            <span className="text-slate-400">vs</span>
            <label htmlFor="cmp-cand" className="text-slate-500 dark:text-slate-400">
              Candidate
            </label>
            <select
              id="cmp-cand"
              value={candidateEnvId}
              onChange={(e) => setCandidateEnvId(e.target.value)}
              className="px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
            >
              {environments.map((e) => (
                <option key={e.id} value={e.id}>
                  {e.name} ({e.kind})
                </option>
              ))}
            </select>
          </div>
        </div>

        <FindingsList findings={findings} onInspectTrace={onInspectTrace} />
      </section>

      {/* Change Impact Assessment */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-5">
        <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
          Pre-Merge Change Impact Assessment
        </h3>
        <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
          <div>
            <label
              htmlFor="impact-ref"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              Commit / Branch / PR Reference
            </label>
            <input
              id="impact-ref"
              type="text"
              value={changeRef}
              onChange={(e) => setChangeRef(e.target.value)}
              placeholder="HEAD or pr/123"
              className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
            />
          </div>
          <div>
            <label
              htmlFor="impact-services"
              className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
            >
              Modified Services (comma-separated)
            </label>
            <input
              id="impact-services"
              type="text"
              value={changedServicesInput}
              onChange={(e) => setChangedServicesInput(e.target.value)}
              placeholder="e.g. api-gateway, billing-service"
              className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
            />
          </div>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-5 border-t border-slate-100 dark:border-slate-800 pt-4 text-xs">
          <div className="space-y-1.5">
            <div className="font-semibold text-slate-800 dark:text-slate-200">
              Affected Workflows ({assessment.affectedWorkflows.length})
            </div>
            <ul className="space-y-1 text-slate-600 dark:text-slate-400 list-disc pl-4">
              {assessment.affectedWorkflows.length > 0 ? (
                assessment.affectedWorkflows.map((w, i) => <li key={i}>{w}</li>)
              ) : (
                <li>No observed workflows mapped to listed services.</li>
              )}
            </ul>
          </div>
          <div className="space-y-1.5">
            <div className="font-semibold text-slate-800 dark:text-slate-200">
              Related Contracts & Historical Failures
            </div>
            <ul className="space-y-1 text-slate-600 dark:text-slate-400 list-disc pl-4">
              {assessment.relatedContracts.length === 0 && assessment.historicalFailures.length === 0 && (
                <li>No matching contracts or prior failures recorded.</li>
              )}
              {assessment.relatedContracts.map((c, i) => (
                <li key={`c-${i}`} className="font-mono">
                  {c}
                </li>
              ))}
              {assessment.historicalFailures.map((f, i) => (
                <li key={`f-${i}`} className="text-red-600 dark:text-red-400">
                  {f}
                </li>
              ))}
            </ul>
          </div>
          <div className="space-y-1.5">
            <div className="font-semibold text-slate-800 dark:text-slate-200">
              Unverified Assumptions
            </div>
            <ul className="space-y-1 text-slate-600 dark:text-slate-400 list-disc pl-4">
              {assessment.unverifiedAssumptions.map((u, i) => (
                <li key={i}>{u}</li>
              ))}
            </ul>
          </div>
        </div>
        <p className="text-xs text-slate-500 dark:text-slate-400 border-t border-slate-100 dark:border-slate-800 pt-3">
          {assessment.disclaimer}
        </p>
      </section>
    </div>
  );
}

export function RegressionsView({
  findings,
  onInspectTrace,
}: {
  findings: BehaviourFinding[];
  onInspectTrace: (traceId: string) => void;
}) {
  return (
    <div className="space-y-6">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          Regressions & Drift Triage
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Every reported difference carries supporting trace evidence and conservative classification (Confirmed regression, Potential regression, Expected difference, or Inconclusive).
        </p>
      </div>
      <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6">
        <FindingsList findings={findings} onInspectTrace={onInspectTrace} />
      </div>
    </div>
  );
}

function FindingsList({
  findings,
  onInspectTrace,
}: {
  findings: BehaviourFinding[];
  onInspectTrace: (traceId: string) => void;
}) {
  if (findings.length === 0) {
    return (
      <p className="text-sm text-slate-500 dark:text-slate-400">
        No baseline vs candidate findings available for the selected environments. Ingest traces into both baseline and candidate environments to compute drift.
      </p>
    );
  }
  return (
    <div className="divide-y divide-slate-100 dark:divide-slate-800">
      {findings.map((f) => (
        <div key={f.id} className="py-4 first:pt-0 last:pb-0 space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-sm font-semibold text-slate-900 dark:text-slate-100">
              {f.summary}
            </span>
            <span
              className={`text-xs font-medium ${
                f.classification === 'confirmed_regression'
                  ? 'text-red-600 dark:text-red-400'
                  : f.classification === 'potential_regression'
                    ? 'text-amber-700 dark:text-amber-400'
                    : 'text-emerald-700 dark:text-emerald-400'
              }`}
            >
              {f.classification === 'confirmed_regression'
                ? 'Confirmed regression'
                : f.classification === 'potential_regression'
                  ? 'Potential regression'
                  : f.classification === 'expected_difference'
                    ? 'Expected difference'
                    : 'Inconclusive'}
            </span>
          </div>
          <div className="text-xs font-mono text-slate-600 dark:text-slate-400">
            Baseline: {f.baselineValue} → Candidate: {f.candidateValue}
          </div>
          <p className="text-xs text-slate-500 dark:text-slate-400">{f.confidenceNotes}</p>
          {f.evidenceTraceIds.length > 0 && (
            <div className="flex flex-wrap items-center gap-2 text-xs">
              <span className="text-slate-500 dark:text-slate-400">Evidence:</span>
              {f.evidenceTraceIds.map((tid) => (
                <button
                  key={tid}
                  type="button"
                  onClick={() => onInspectTrace(tid)}
                  className="font-mono text-blue-700 dark:text-blue-400 hover:underline"
                >
                  {tid}
                </button>
              ))}
            </div>
          )}
        </div>
      ))}
    </div>
  );
}

interface IntegrationsProps {
  activeProject: Project | null;
  tokens: ApiTokenRecord[];
  onCreateToken: (name: string, projectId: string | null) => Promise<{ token: ApiTokenRecord; rawToken: string }>;
  onRevokeToken: (tokenId: string) => Promise<void>;
  redactionPolicy: RedactionPolicy;
  onUpdateRedactionPolicy: (next: RedactionPolicy) => Promise<void>;
}

export function IntegrationsView({
  activeProject,
  tokens,
  onCreateToken,
  onRevokeToken,
  redactionPolicy,
  onUpdateRedactionPolicy,
}: IntegrationsProps) {
  const [newKey, setNewKey] = useState('');
  const [tokenName, setTokenName] = useState('');
  const [scopeToProject, setScopeToProject] = useState(true);
  const [newlyIssuedToken, setNewlyIssuedToken] = useState<string | null>(null);
  const [copiedToken, setCopiedToken] = useState(false);
  const [tokenError, setTokenError] = useState('');

  const origin = typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:3000';

  const handleIssueToken = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!tokenName.trim()) {
      setTokenError('Provide a descriptive label for the API token.');
      return;
    }
    setTokenError('');
    try {
      const res = await onCreateToken(
        tokenName.trim(),
        scopeToProject && activeProject ? activeProject.id : null,
      );
      setNewlyIssuedToken(res.rawToken);
      setTokenName('');
      setCopiedToken(false);
    } catch (err) {
      setTokenError(err instanceof Error ? err.message : 'Failed to issue token.');
    }
  };

  return (
    <div className="space-y-6">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          API Tokens, OTLP Endpoints & Redaction Policy
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Issue SHA-256 hashed <code className="font-mono text-xs">vpx_</code> Bearer tokens for OpenTelemetry exporters and coding agents, and manage server-enforced redaction rules.
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <section className="lg:col-span-7 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-5">
          <div className="space-y-1">
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100 flex items-center gap-2">
              <KeyRound className="w-4 h-4 text-blue-700 dark:text-blue-400" aria-hidden="true" />
              Scoped API Tokens (OTLP & MCP Clients)
            </h3>
            <p className="text-xs text-slate-500 dark:text-slate-400">
              Tokens are hashed with SHA-256 before storage in SQLite. The raw secret is displayed once upon creation.
            </p>
          </div>

          <form onSubmit={handleIssueToken} className="space-y-3">
            <div className="flex flex-wrap gap-2">
              <label htmlFor="api-token-name" className="sr-only">
                Token name
              </label>
              <input
                id="api-token-name"
                type="text"
                value={tokenName}
                onChange={(e) => setTokenName(e.target.value)}
                placeholder="e.g. ci-otel-collector or cursor-mcp"
                className="flex-1 min-w-[200px] px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
              <button
                type="submit"
                className="px-3.5 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 text-white whitespace-nowrap shrink-0"
              >
                Issue vpx_ Token
              </button>
            </div>
            {activeProject && (
              <label className="inline-flex items-center gap-2 text-xs text-slate-600 dark:text-slate-400">
                <input
                  type="checkbox"
                  checked={scopeToProject}
                  onChange={(e) => setScopeToProject(e.target.checked)}
                />
                <span>Scope token to active project ({activeProject.slug})</span>
              </label>
            )}
            {tokenError && (
              <p className="text-xs text-red-600 dark:text-red-400" role="alert">
                {tokenError}
              </p>
            )}
          </form>

          {newlyIssuedToken && (
            <div
              role="status"
              data-testid="issued-token-banner"
              className="p-4 rounded-xl bg-emerald-50 dark:bg-emerald-950/30 border border-emerald-200 dark:border-emerald-900 space-y-2"
            >
              <div className="text-xs font-semibold text-emerald-900 dark:text-emerald-200">
                Copy this API token now — it cannot be shown again:
              </div>
              <div className="flex items-center gap-2">
                <code className="flex-1 p-2 rounded bg-slate-950 text-emerald-300 font-mono text-xs break-all">
                  {newlyIssuedToken}
                </code>
                <button
                  type="button"
                  onClick={() => {
                    navigator.clipboard?.writeText(newlyIssuedToken);
                    setCopiedToken(true);
                  }}
                  className="inline-flex items-center gap-1 px-2.5 py-2 text-xs rounded-lg border border-emerald-300 dark:border-emerald-800 text-emerald-900 dark:text-emerald-200 whitespace-nowrap shrink-0"
                >
                  {copiedToken ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
                  {copiedToken ? 'Copied' : 'Copy'}
                </button>
              </div>
            </div>
          )}

          <div className="border-t border-slate-100 dark:border-slate-800 pt-4">
            {tokens.length === 0 ? (
              <p className="text-xs text-slate-500 dark:text-slate-400">
                No API tokens issued yet.
              </p>
            ) : (
              <div className="divide-y divide-slate-100 dark:divide-slate-800/80">
                {tokens.map((t) => (
                  <div key={t.id} className="py-2.5 flex items-center justify-between gap-3 text-xs">
                    <div className="min-w-0">
                      <div className="font-medium text-slate-900 dark:text-slate-100 truncate">
                        {t.name}{' '}
                        <span className="font-mono text-slate-500 dark:text-slate-400">
                          ({t.prefix}...)
                        </span>
                      </div>
                      <div className="text-[11px] font-mono text-slate-500 dark:text-slate-400">
                        Scopes: {t.scopes.join(', ')} · Created {t.createdAt.slice(0, 10)}
                        {t.revokedAt ? ' · REVOKED' : ''}
                      </div>
                    </div>
                    {!t.revokedAt && (
                      <button
                        type="button"
                        onClick={() => onRevokeToken(t.id)}
                        aria-label={`Revoke token ${t.name}`}
                        className="inline-flex items-center gap-1 px-2.5 py-1 text-xs rounded-lg border border-red-200 dark:border-red-900 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40 whitespace-nowrap shrink-0"
                      >
                        <Trash2 className="w-3.5 h-3.5" aria-hidden="true" />
                        Revoke
                      </button>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>

        <div className="lg:col-span-5 space-y-6">
          <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-3">
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              Live Protocol Endpoints
            </h3>
            <dl className="space-y-2 text-xs font-mono">
              <div className="flex flex-col gap-0.5 py-1.5 border-b border-slate-100 dark:border-slate-800">
                <dt className="text-slate-500 dark:text-slate-400">OTLP/HTTP Traces Receiver</dt>
                <dd className="text-slate-900 dark:text-slate-100 break-all">POST {origin}/v1/traces</dd>
              </div>
              <div className="flex flex-col gap-0.5 py-1.5 border-b border-slate-100 dark:border-slate-800">
                <dt className="text-slate-500 dark:text-slate-400">MCP Streamable HTTP (JSON-RPC 2.0)</dt>
                <dd className="text-slate-900 dark:text-slate-100 break-all">POST {origin}/mcp</dd>
              </div>
              <div className="flex flex-col gap-0.5 py-1.5">
                <dt className="text-slate-500 dark:text-slate-400">Health Check</dt>
                <dd className="text-slate-900 dark:text-slate-100 break-all">GET {origin}/api/v1/health</dd>
              </div>
            </dl>
          </section>

          <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              Server Redaction Policy ({redactionPolicy.blockedKeys.length} keys)
            </h3>
            <p className="text-xs text-slate-600 dark:text-slate-400">
              Enforced on every OTLP ingestion and HTTP execution before SQLite persistence.
            </p>
            <div className="text-xs font-mono text-slate-700 dark:text-slate-300 leading-relaxed">
              {redactionPolicy.blockedKeys.join(' · ')}
            </div>
            <div className="flex gap-2">
              <label htmlFor="redaction-key-input" className="sr-only">
                Add custom redacted attribute key
              </label>
              <input
                id="redaction-key-input"
                type="text"
                value={newKey}
                onChange={(e) => setNewKey(e.target.value)}
                placeholder="Add blocked key (e.g. x-csrf-token)"
                className="flex-1 px-3 py-1.5 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
              <button
                type="button"
                onClick={async () => {
                  const trimmed = newKey.trim().toLowerCase();
                  if (trimmed && !redactionPolicy.blockedKeys.includes(trimmed)) {
                    await onUpdateRedactionPolicy({
                      ...redactionPolicy,
                      blockedKeys: [...redactionPolicy.blockedKeys, trimmed],
                    });
                    setNewKey('');
                  }
                }}
                className="px-3.5 py-1.5 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 text-white whitespace-nowrap shrink-0"
              >
                Save Rule
              </button>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}

interface AgentConnectionsProps {
  project: Project;
  environments: EnvironmentRecord[];
  onInvokeMcpRpc: (body: {
    jsonrpc: '2.0';
    id: string | number;
    method: string;
    params?: Record<string, unknown>;
  }) => Promise<Record<string, unknown>>;
}

const SUPPORTED_AGENTS = [
  { id: 'cursor', name: 'Cursor', transport: 'Streamable HTTP', configPath: '.cursor/mcp.json' },
  { id: 'vscode', name: 'VS Code / Copilot', transport: 'Streamable HTTP', configPath: '.vscode/mcp.json' },
  { id: 'codex', name: 'OpenAI Codex', transport: 'Streamable HTTP / STDIO', configPath: '~/.codex/config.toml' },
  { id: 'claude-code', name: 'Claude Code', transport: 'Streamable HTTP / STDIO', configPath: '~/.claude.json' },
  { id: 'windsurf', name: 'Windsurf', transport: 'Streamable HTTP', configPath: '~/.codeium/windsurf/mcp_config.json' },
  { id: 'gemini-cli', name: 'Gemini CLI', transport: 'Streamable HTTP / STDIO', configPath: '~/.gemini/settings.json' },
];

export function AgentConnectionsView({
  project,
  environments,
  onInvokeMcpRpc,
}: AgentConnectionsProps) {
  const [selectedAgent, setSelectedAgent] = useState(SUPPORTED_AGENTS[0].id);
  const [rpcMethod, setRpcMethod] = useState<'tools/call' | 'initialize' | 'tools/list' | 'resources/list' | 'prompts/list'>('tools/call');
  const [selectedTool, setSelectedTool] = useState<string>('verprax_project_overview');
  const [mcpEnv, setMcpEnv] = useState<string>(
    environments.find((e) => e.kind === 'testing')?.name ?? environments[0]?.name ?? 'test',
  );
  const [extraArgsJson, setExtraArgsJson] = useState('{}');
  const [toolOutput, setToolOutput] = useState<string>('');
  const [invoking, setInvoking] = useState(false);
  const [copied, setCopied] = useState(false);

  const origin = typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:3000';
  const agentMeta = SUPPORTED_AGENTS.find((a) => a.id === selectedAgent) ?? SUPPORTED_AGENTS[0];

  const configPreview = useMemo(() => {
    if (agentMeta.id === 'codex') {
      return `# Backup existing ~/.codex/config.toml before appending\n[mcp_servers.verprax]\nurl = "${origin}/mcp"\nbearer_token_env_var = "VERPRAX_API_TOKEN"\n`;
    }
    return JSON.stringify(
      {
        mcpServers: {
          verprax: {
            url: `${origin}/mcp`,
            transport: 'streamable-http',
            headers: {
              Authorization: 'Bearer <YOUR_VPX_API_TOKEN>',
            },
          },
        },
      },
      null,
      2,
    );
  }, [agentMeta, origin]);

  const handleRunMcpRpc = async () => {
    setInvoking(true);
    try {
      let extra: Record<string, unknown> = {};
      if (rpcMethod === 'tools/call' && extraArgsJson.trim()) {
        try {
          extra = JSON.parse(extraArgsJson) as Record<string, unknown>;
        } catch {
          setToolOutput(JSON.stringify({ error: 'Invalid extra arguments JSON' }, null, 2));
          setInvoking(false);
          return;
        }
      }

      const payload =
        rpcMethod === 'tools/call'
          ? {
              jsonrpc: '2.0' as const,
              id: Date.now(),
              method: 'tools/call',
              params: {
                name: selectedTool,
                arguments: {
                  project_id: project.slug,
                  environment: mcpEnv,
                  ...extra,
                },
              },
            }
          : {
              jsonrpc: '2.0' as const,
              id: Date.now(),
              method: rpcMethod,
              params: {},
            };

      const res = await onInvokeMcpRpc(payload);
      setToolOutput(JSON.stringify(res, null, 2));
    } catch (err) {
      setToolOutput(
        JSON.stringify(
          { error: err instanceof Error ? err.message : 'MCP RPC call failed' },
          null,
          2,
        ),
      );
    } finally {
      setInvoking(false);
    }
  };

  return (
    <div className="space-y-6">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          Agent Connections & Live MCP Server (<code className="font-mono text-base">POST /mcp</code>)
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Live JSON-RPC 2.0 Streamable HTTP Model Context Protocol server backed directly by SQLite and the live HTTP execution runner, exposing all 23 typed <code className="font-mono text-xs">verprax_*</code> tools.
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        {/* Live MCP JSON-RPC 2.0 Playground */}
        <section className="lg:col-span-7 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
          <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            Live JSON-RPC 2.0 Client ({MCP_TOOL_CATALOG.length} registered tools)
          </h3>

          <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
            <div>
              <label
                htmlFor="mcp-rpc-method"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                JSON-RPC Method
              </label>
              <select
                id="mcp-rpc-method"
                value={rpcMethod}
                onChange={(e) => setRpcMethod(e.target.value as typeof rpcMethod)}
                className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              >
                <option value="tools/call">tools/call</option>
                <option value="initialize">initialize</option>
                <option value="tools/list">tools/list</option>
                <option value="resources/list">resources/list</option>
                <option value="prompts/list">prompts/list</option>
              </select>
            </div>
            <div>
              <label
                htmlFor="mcp-tool-select"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                MCP Tool
              </label>
              <select
                id="mcp-tool-select"
                disabled={rpcMethod !== 'tools/call'}
                value={selectedTool}
                onChange={(e) => setSelectedTool(e.target.value)}
                className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100 disabled:opacity-50"
              >
                {MCP_TOOL_CATALOG.map((t) => (
                  <option key={t.name} value={t.name}>
                    {t.name}
                  </option>
                ))}
              </select>
            </div>
            <div>
              <label
                htmlFor="mcp-env-select"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Scoped Environment
              </label>
              <select
                id="mcp-env-select"
                disabled={rpcMethod !== 'tools/call'}
                value={mcpEnv}
                onChange={(e) => setMcpEnv(e.target.value)}
                className="w-full px-3 py-2 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100 disabled:opacity-50"
              >
                {environments.map((e) => (
                  <option key={e.id} value={e.name}>
                    {e.name} ({e.kind})
                  </option>
                ))}
              </select>
            </div>
          </div>

          {rpcMethod === 'tools/call' && (
            <>
              <p className="text-xs text-slate-600 dark:text-slate-400">
                {MCP_TOOL_CATALOG.find((t) => t.name === selectedTool)?.description}
              </p>
              <div>
                <label
                  htmlFor="mcp-extra-args"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Additional Tool Arguments (JSON)
                </label>
                <input
                  id="mcp-extra-args"
                  type="text"
                  value={extraArgsJson}
                  onChange={(e) => setExtraArgsJson(e.target.value)}
                  className="w-full px-3 py-2 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
            </>
          )}

          <button
            type="button"
            disabled={invoking}
            onClick={handleRunMcpRpc}
            className="inline-flex items-center gap-2 px-4 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white whitespace-nowrap shrink-0"
          >
            <Play className="w-3.5 h-3.5" aria-hidden="true" />
            {invoking ? 'Sending POST /mcp...' : `Send ${rpcMethod}`}
          </button>

          {toolOutput && (
            <pre
              data-testid="mcp-tool-output"
              className="p-4 rounded-lg bg-slate-950 text-slate-100 font-mono text-xs overflow-x-auto max-h-96 leading-relaxed"
            >
              {toolOutput}
            </pre>
          )}
        </section>

        {/* Cross-agent safe config generator */}
        <section className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
          <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            Host Configuration Adapter (Live URL)
          </h3>
          <div className="flex flex-wrap gap-1.5">
            {SUPPORTED_AGENTS.map((a) => (
              <button
                key={a.id}
                type="button"
                onClick={() => {
                  setSelectedAgent(a.id);
                  setCopied(false);
                }}
                className={`px-2.5 py-1.5 text-xs font-medium rounded-lg transition-colors whitespace-nowrap shrink-0 ${
                  selectedAgent === a.id
                    ? 'bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900'
                    : 'bg-slate-100 dark:bg-slate-800 text-slate-700 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700'
                }`}
              >
                {a.name}
              </button>
            ))}
          </div>

          <div className="text-xs text-slate-500 dark:text-slate-400 font-mono">
            Transport: {agentMeta.transport} · Target: {agentMeta.configPath}
          </div>

          <pre className="p-3.5 rounded-lg bg-slate-950 text-slate-100 font-mono text-xs overflow-x-auto">
            {configPreview}
          </pre>

          <div className="flex items-center justify-between gap-2 text-xs">
            <span className="text-amber-700 dark:text-amber-400 inline-flex items-center gap-1">
              <AlertTriangle className="w-3.5 h-3.5 shrink-0" aria-hidden="true" />
              Issue a vpx_ API token in Integrations first.
            </span>
            <button
              type="button"
              onClick={() => {
                navigator.clipboard?.writeText(configPreview);
                setCopied(true);
              }}
              className="inline-flex items-center gap-1 px-2.5 py-1.5 rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
            >
              {copied ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
              {copied ? 'Copied' : 'Copy'}
            </button>
          </div>
        </section>
      </div>
    </div>
  );
}

export function ExecutionHistoryView({
  runs,
  auditLogs,
}: {
  runs: ExecutionRun[];
  auditLogs: AuditEntry[];
}) {
  return (
    <div className="space-y-8">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          Execution History & Security Audit Log
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Persisted SQLite ledger of live HTTP scenario executions, Reality Replay attempts, blocked production actions, API token events, and MCP invocations.
        </p>
      </div>

      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden">
        <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800 text-sm font-semibold text-slate-900 dark:text-slate-100">
          Project Execution Runs ({runs.length})
        </div>
        {runs.length === 0 ? (
          <p className="p-6 text-sm text-slate-500 dark:text-slate-400">
            No scenario or replay runs executed for this project yet.
          </p>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-slate-200 dark:border-slate-800 text-xs font-medium text-slate-500 dark:text-slate-400">
                  <th className="py-3 px-4">Timestamp (UTC)</th>
                  <th className="py-3 px-4">Kind</th>
                  <th className="py-3 px-4">Action / Title</th>
                  <th className="py-3 px-4">Environment</th>
                  <th className="py-3 px-4 text-right">Duration</th>
                  <th className="py-3 px-4 text-right">Outcome</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80 text-xs">
                {runs.map((r) => (
                  <tr key={r.id} className="hover:bg-slate-50 dark:hover:bg-slate-800/40">
                    <td className="py-3 px-4 font-mono tabular-nums text-slate-500 dark:text-slate-400 whitespace-nowrap">
                      {r.timestamp.replace('T', ' ').slice(0, 19)}
                    </td>
                    <td className="py-3 px-4 font-mono text-slate-700 dark:text-slate-300">
                      {r.runKind}
                    </td>
                    <td className="py-3 px-4">
                      <div className="font-medium text-slate-900 dark:text-slate-100">{r.title}</div>
                      <div className="text-slate-500 dark:text-slate-400 mt-0.5">{r.summary}</div>
                    </td>
                    <td className="py-3 px-4 font-mono text-slate-700 dark:text-slate-300">
                      {r.environmentName}
                    </td>
                    <td className="py-3 px-4 text-right font-mono tabular-nums text-slate-700 dark:text-slate-300">
                      {r.durationMs}ms
                    </td>
                    <td
                      className={`py-3 px-4 text-right font-medium ${
                        r.status === 'passed'
                          ? 'text-emerald-700 dark:text-emerald-400'
                          : r.status === 'blocked'
                            ? 'text-amber-700 dark:text-amber-400'
                            : 'text-red-600 dark:text-red-400'
                      }`}
                    >
                      {r.status}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden">
        <div className="px-5 py-3.5 border-b border-slate-200 dark:border-slate-800 text-sm font-semibold text-slate-900 dark:text-slate-100">
          Workspace Security Audit Log ({auditLogs.length})
        </div>
        {auditLogs.length === 0 ? (
          <p className="p-6 text-sm text-slate-500 dark:text-slate-400">
            No workspace audit events recorded yet.
          </p>
        ) : (
          <div className="overflow-x-auto">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-slate-200 dark:border-slate-800 text-xs font-medium text-slate-500 dark:text-slate-400">
                  <th className="py-3 px-4">Timestamp (UTC)</th>
                  <th className="py-3 px-4">Actor</th>
                  <th className="py-3 px-4">Action</th>
                  <th className="py-3 px-4">Target</th>
                  <th className="py-3 px-4 text-right">Outcome</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80 text-xs">
                {auditLogs.map((a) => (
                  <tr key={a.id} className="hover:bg-slate-50 dark:hover:bg-slate-800/40">
                    <td className="py-3 px-4 font-mono tabular-nums text-slate-500 dark:text-slate-400 whitespace-nowrap">
                      {(a.createdAt ?? '').replace('T', ' ').slice(0, 19)}
                    </td>
                    <td className="py-3 px-4 font-mono text-slate-700 dark:text-slate-300">
                      {a.actor}
                    </td>
                    <td className="py-3 px-4 font-mono text-slate-900 dark:text-slate-100">
                      {a.action}
                    </td>
                    <td className="py-3 px-4 font-mono text-slate-600 dark:text-slate-400">
                      {a.target}
                    </td>
                    <td className="py-3 px-4 text-right font-mono text-slate-700 dark:text-slate-300">
                      {a.outcome}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </div>
  );
}

interface SettingsProps {
  actor: string;
  darkMode: boolean;
  onToggleTheme: () => void;
  onSignOut: () => void;
}

export function SettingsView({
  actor,
  darkMode,
  onToggleTheme,
  onSignOut,
}: SettingsProps) {
  return (
    <div className="space-y-8">
      <div className="flex flex-wrap items-end justify-between gap-4 border-b border-slate-200 dark:border-slate-800 pb-5">
        <div>
          <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
            Settings, Brand Identity & Rust Cargo Workspace
          </h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
            Signed in as <span className="font-mono text-xs">{actor}</span> · Centralized brand configuration (<code className="font-mono text-xs">brand/brand.toml</code>) and Rust Edition 2024 workspace manifest.
          </p>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={onToggleTheme}
            className="px-3.5 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-[#111827] text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
          >
            {darkMode ? 'Switch to Light Mode' : 'Switch to Dark Mode'}
          </button>
          <button
            type="button"
            onClick={onSignOut}
            className="inline-flex items-center gap-1.5 px-3.5 py-2 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
          >
            <LogOut className="w-3.5 h-3.5" aria-hidden="true" />
            Sign Out
          </button>
        </div>
      </div>

      {/* Brand Identity Summary */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            Provisional Brand Identity — {BRAND_METADATA.name} ({BRAND_METADATA.pronunciation})
          </h3>
          <span className="text-xs font-mono text-slate-500 dark:text-slate-400">
            CLI: {BRAND_METADATA.cliCommand} · MCP: {BRAND_METADATA.mcpPrefix}* · Env: {BRAND_METADATA.envPrefix}*
          </span>
        </div>
        <p className="text-xs text-slate-600 dark:text-slate-400 leading-relaxed">
          {BRAND_METADATA.provisionalNotice}
        </p>
        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-xs">
            <thead>
              <tr className="border-b border-slate-200 dark:border-slate-800 text-slate-500 dark:text-slate-400">
                <th className="py-2 pr-3">Candidate</th>
                <th className="py-2 px-3">Pronunciation</th>
                <th className="py-2 px-3 text-right">Score</th>
                <th className="py-2 px-3">Outcome</th>
                <th className="py-2 pl-3">Live Web Screening Finding</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80">
              {BRAND_SCREENING_SUMMARY.map((row) => (
                <tr key={row.name}>
                  <td className="py-2.5 pr-3 font-semibold text-slate-900 dark:text-slate-100">
                    {row.name}
                  </td>
                  <td className="py-2.5 px-3 font-mono text-slate-600 dark:text-slate-400">
                    {row.pronunciation}
                  </td>
                  <td className="py-2.5 px-3 text-right font-mono tabular-nums text-slate-700 dark:text-slate-300">
                    {row.score > 0 ? `${row.score}/100` : '—'}
                  </td>
                  <td
                    className={`py-2.5 px-3 font-medium whitespace-nowrap ${
                      row.rank === 1
                        ? 'text-emerald-700 dark:text-emerald-400'
                        : row.score === 0
                          ? 'text-red-600 dark:text-red-400'
                          : 'text-slate-700 dark:text-slate-300'
                    }`}
                  >
                    {row.status}
                  </td>
                  <td className="py-2.5 pl-3 text-slate-600 dark:text-slate-400">{row.notes}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      {/* Rust Cargo Workspace Architecture Table */}
      <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
        <div className="flex items-center gap-2">
          <Terminal className="w-4 h-4 text-slate-500" aria-hidden="true" />
          <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            First-Party Rust Cargo Workspace (Edition 2024)
          </h3>
        </div>
        <div className="overflow-x-auto">
          <table className="w-full text-left border-collapse text-xs">
            <thead>
              <tr className="border-b border-slate-200 dark:border-slate-800 text-slate-500 dark:text-slate-400">
                <th className="py-2 pr-3">Workspace Path</th>
                <th className="py-2 px-3">Artifact</th>
                <th className="py-2 pl-3">Responsibility</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80">
              {RUST_WORKSPACE_MANIFEST.map((item) => (
                <tr key={item.path}>
                  <td className="py-2.5 pr-3 font-mono font-medium text-slate-900 dark:text-slate-100 whitespace-nowrap">
                    {item.path}
                  </td>
                  <td className="py-2.5 px-3 text-slate-600 dark:text-slate-400 whitespace-nowrap">
                    {item.kind}
                  </td>
                  <td className="py-2.5 pl-3 text-slate-600 dark:text-slate-400">
                    {item.responsibility}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
