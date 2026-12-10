import React, { useState } from 'react';
import type {
  BehaviourFinding,
  CanonicalEvent,
  DiscoveredWorkflow,
  EnvironmentKind,
  EnvironmentRecord,
  ExecutionRun,
  NavSectionId,
  Project,
  RealityContractRecord,
  ScenarioRecord,
} from '../engine/types';
import {
  ArrowRight,
  Check,
  Download,
  GitBranch,
  Plus,
  Radio,
  ShieldAlert,
  Trash2,
} from 'lucide-react';

interface OverviewProps {
  project: Project | null;
  environments: EnvironmentRecord[];
  events: CanonicalEvent[];
  workflows: DiscoveredWorkflow[];
  contracts: RealityContractRecord[];
  scenarios: ScenarioRecord[];
  findings: BehaviourFinding[];
  runs: ExecutionRun[];
  onNavigate: (section: NavSectionId) => void;
}

export function OverviewView({
  project,
  environments,
  events,
  workflows,
  contracts,
  scenarios,
  findings,
  runs,
  onNavigate,
}: OverviewProps) {
  if (!project) {
    return (
      <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-10 max-w-2xl space-y-5">
        <div className="space-y-2">
          <p className="text-xs font-mono text-slate-500 dark:text-slate-400">
            SQLite-Backed Workspace · Zero Pre-Seeded Data
          </p>
          <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
            Register Your First Project
          </h2>
          <p className="text-sm text-slate-600 dark:text-slate-400 leading-relaxed">
            Verprax starts cleanly empty. Register a real software project to generate isolated environments, issue scoped <code className="font-mono text-xs">vpx_</code> API tokens for OpenTelemetry OTLP ingestion (<code className="font-mono text-xs">POST /v1/traces</code>), run live HTTP verification scenarios, and expose project-scoped MCP tools on <code className="font-mono text-xs">POST /mcp</code>.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-3">
          <button
            type="button"
            onClick={() => onNavigate('projects')}
            className="inline-flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-blue-700 hover:bg-blue-800 text-white transition-colors"
          >
            <Plus className="w-4 h-4" aria-hidden="true" />
            Register Project
          </button>
          <button
            type="button"
            onClick={() => onNavigate('integrations')}
            className="inline-flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors"
          >
            Issue API Token
          </button>
        </div>
      </div>
    );
  }

  const uniqueTraces = new Set(events.map((e) => e.traceId)).size;
  const redactedCount = events.reduce((acc, e) => acc + (e.redactedFields?.length ?? 0), 0);
  const confirmedRegressions = findings.filter(
    (f) => f.classification === 'confirmed_regression',
  ).length;
  const verifiedContracts = contracts.filter((c) => c.runtimeVerified).length;
  const approvedScenarios = scenarios.filter((s) => s.approved).length;
  const errorEvents = events.filter((e) => e.status !== 'success').length;

  return (
    <div className="space-y-8">
      <div className="flex flex-col lg:flex-row lg:items-end lg:justify-between gap-4 border-b border-slate-200 dark:border-slate-800 pb-6">
        <div className="space-y-1.5 max-w-2xl">
          <p className="text-xs font-medium text-slate-500 dark:text-slate-400">
            Registered Project · {project.slug} · {project.languages.join(' / ')}
          </p>
          <h2 className="text-2xl font-semibold tracking-tight text-slate-900 dark:text-slate-50">
            {project.name}
          </h2>
          <p className="text-sm text-slate-600 dark:text-slate-400 leading-relaxed">
            Evidence-backed runtime model persisted in SQLite from ingested OpenTelemetry traces, Reality Contracts, and live HTTP scenario executions.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-3 shrink-0">
          <button
            type="button"
            onClick={() => onNavigate('runtime-explorer')}
            className="inline-flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-blue-700 hover:bg-blue-800 text-white transition-colors whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-blue-600"
          >
            <Radio className="w-4 h-4" aria-hidden="true" />
            Ingest OTLP Telemetry
          </button>
          <button
            type="button"
            onClick={() => onNavigate('behaviour-map')}
            className="inline-flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-[#111827] text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors whitespace-nowrap shrink-0"
          >
            Open Behaviour Map
            <ArrowRight className="w-4 h-4" aria-hidden="true" />
          </button>
        </div>
      </div>

      {/* Primary KPI Grid */}
      <div className="grid grid-cols-2 lg:grid-cols-4 gap-4">
        <MetricCell
          label="Observed Traces"
          value={String(uniqueTraces)}
          detail={`${events.length} spans · ${redactedCount} fields redacted`}
          onClick={() => onNavigate('runtime-explorer')}
        />
        <MetricCell
          label="Discovered Workflows"
          value={String(workflows.length)}
          detail={`${environments.length} active environments`}
          onClick={() => onNavigate('workflows')}
        />
        <MetricCell
          label="Contract Verification"
          value={`${verifiedContracts} / ${contracts.length}`}
          detail={`${approvedScenarios} of ${scenarios.length} scenarios approved`}
          onClick={() => onNavigate('contracts')}
        />
        <MetricCell
          label="Confirmed Regressions"
          value={String(confirmedRegressions)}
          detail={`${errorEvents} non-success spans recorded`}
          tone={confirmedRegressions > 0 ? 'danger' : 'nominal'}
          onClick={() => onNavigate('regressions')}
        />
      </div>

      {/* Two-column operational summary */}
      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <section className="lg:col-span-8 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
          <div className="flex items-center justify-between">
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              Discovered Runtime Workflows
            </h3>
            <button
              type="button"
              onClick={() => onNavigate('workflows')}
              className="text-xs font-medium text-blue-700 dark:text-blue-400 hover:underline whitespace-nowrap shrink-0"
            >
              Inspect all workflows
            </button>
          </div>
          {workflows.length === 0 ? (
            <div className="py-8 text-center space-y-3">
              <p className="text-sm text-slate-600 dark:text-slate-400">
                No observed telemetry spans yet for this project. Send OpenTelemetry OTLP traces to{' '}
                <code className="font-mono text-xs">POST /v1/traces</code> or upload an OTLP JSON bundle in Runtime Explorer.
              </p>
              <button
                type="button"
                onClick={() => onNavigate('runtime-explorer')}
                className="px-3.5 py-2 text-xs font-medium rounded-lg bg-blue-700 text-white hover:bg-blue-800"
              >
                Open Runtime Explorer
              </button>
            </div>
          ) : (
            <div className="overflow-x-auto">
              <table className="w-full text-left border-collapse">
                <thead>
                  <tr className="border-b border-slate-200 dark:border-slate-800 text-xs font-medium text-slate-500 dark:text-slate-400">
                    <th className="py-2.5 pr-3">Workflow</th>
                    <th className="py-2.5 px-2.5 whitespace-nowrap">Provenance</th>
                    <th className="py-2.5 px-2.5 text-right whitespace-nowrap">Runs</th>
                    <th className="py-2.5 px-2.5 text-right whitespace-nowrap">p95</th>
                    <th className="py-2.5 pl-2.5 text-right whitespace-nowrap">Error Rate</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80 text-sm">
                  {workflows.slice(0, 6).map((wf) => (
                    <tr
                      key={wf.id}
                      className="hover:bg-slate-50 dark:hover:bg-slate-800/40 transition-colors"
                    >
                      <td className="py-3 pr-3">
                        <div className="font-medium text-slate-900 dark:text-slate-100 whitespace-nowrap">
                          {wf.name}
                        </div>
                        <div className="text-xs text-slate-500 dark:text-slate-400 font-mono truncate max-w-[210px]">
                          {wf.services.join(' · ')}
                        </div>
                      </td>
                      <td className="py-3 px-2.5 text-xs text-slate-600 dark:text-slate-300 whitespace-nowrap">
                        {wf.confirmedByHuman ? 'Observed · Confirmed' : 'Observed · Unreviewed'}
                      </td>
                      <td className="py-3 px-2.5 text-right font-mono tabular-nums text-slate-700 dark:text-slate-300 whitespace-nowrap">
                        {wf.observationCount}
                      </td>
                      <td className="py-3 px-2.5 text-right font-mono tabular-nums text-slate-700 dark:text-slate-300 whitespace-nowrap">
                        {wf.p95DurationMs}ms
                      </td>
                      <td
                        className={`py-3 pl-2.5 text-right font-mono tabular-nums font-medium whitespace-nowrap ${
                          wf.errorRate > 0
                            ? 'text-red-600 dark:text-red-400'
                            : 'text-emerald-700 dark:text-emerald-400'
                        }`}
                      >
                        {(wf.errorRate * 100).toFixed(1)}%
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>

        <section className="lg:col-span-4 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4">
          <div className="flex items-center justify-between">
            <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
              Recent Execution Runs
            </h3>
            <button
              type="button"
              onClick={() => onNavigate('execution-history')}
              className="text-xs font-medium text-blue-700 dark:text-blue-400 hover:underline whitespace-nowrap shrink-0"
            >
              Full history
            </button>
          </div>
          {runs.length === 0 ? (
            <p className="text-sm text-slate-500 dark:text-slate-400 py-4">
              No live HTTP scenario, replay, or MCP runs recorded for this project yet.
            </p>
          ) : (
            <ul className="divide-y divide-slate-100 dark:divide-slate-800/80">
              {runs.slice(0, 5).map((run) => (
                <li key={run.id} className="py-3 first:pt-0 last:pb-0 space-y-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-sm font-medium text-slate-900 dark:text-slate-100 truncate">
                      {run.title}
                    </span>
                    <span
                      className={`text-xs font-medium shrink-0 ${
                        run.status === 'passed'
                          ? 'text-emerald-700 dark:text-emerald-400'
                          : run.status === 'blocked'
                            ? 'text-amber-700 dark:text-amber-400'
                            : 'text-red-600 dark:text-red-400'
                      }`}
                    >
                      {run.status === 'passed'
                        ? 'Passed'
                        : run.status === 'blocked'
                          ? 'Blocked'
                          : 'Failed'}
                    </span>
                  </div>
                  <p className="text-xs text-slate-600 dark:text-slate-400 leading-relaxed">
                    {run.summary}
                  </p>
                  <p className="text-xs text-slate-500 dark:text-slate-500 font-mono tabular-nums">
                    {run.environmentName} · {run.durationMs}ms · {run.timestamp.slice(11, 19)} UTC
                  </p>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>
    </div>
  );
}

function MetricCell({
  label,
  value,
  detail,
  tone = 'neutral',
  onClick,
}: {
  label: string;
  value: string;
  detail: string;
  tone?: 'neutral' | 'nominal' | 'danger';
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="text-left bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 hover:border-slate-300 dark:hover:border-slate-700 transition-colors focus-visible:outline-2 focus-visible:outline-blue-600"
    >
      <div className="text-xs font-medium text-slate-500 dark:text-slate-400">{label}</div>
      <div
        className={`mt-2 text-2xl font-semibold font-mono tabular-nums ${
          tone === 'danger'
            ? 'text-red-600 dark:text-red-400'
            : tone === 'nominal'
              ? 'text-emerald-700 dark:text-emerald-400'
              : 'text-slate-900 dark:text-slate-50'
        }`}
      >
        {value}
      </div>
      <div className="mt-1.5 text-xs text-slate-500 dark:text-slate-400 truncate">{detail}</div>
    </button>
  );
}

interface ProjectsProps {
  projects: Project[];
  environments: EnvironmentRecord[];
  activeProjectId: string | null;
  onSelectProject: (id: string) => void;
  onCreateProject: (input: {
    name: string;
    slug: string;
    repositoryUrl: string;
    languages: string[];
    retentionDays: number;
    allowedReplayHosts: string[];
  }) => Promise<void>;
  onUpdateAllowedHosts: (projectId: string, hosts: string[]) => Promise<void>;
  onAddEnvironment: (projectId: string, name: string, kind: EnvironmentKind) => Promise<void>;
  onDeleteProject: (id: string) => Promise<void>;
  onExportProject: (id: string) => Promise<void>;
}

export function ProjectsView({
  projects,
  environments,
  activeProjectId,
  onSelectProject,
  onCreateProject,
  onUpdateAllowedHosts,
  onAddEnvironment,
  onDeleteProject,
  onExportProject,
}: ProjectsProps) {
  const [name, setName] = useState('');
  const [slug, setSlug] = useState('');
  const [repo, setRepo] = useState('');
  const [lang, setLang] = useState('Rust (Axum)');
  const [retention, setRetention] = useState('90');
  const [allowedHostsInput, setAllowedHostsInput] = useState('127.0.0.1');
  const [formError, setFormError] = useState('');
  const [submitting, setSubmitting] = useState(false);

  const [newEnvName, setNewEnvName] = useState('');
  const [newEnvKind, setNewEnvKind] = useState<EnvironmentKind>('testing');
  const [hostEdits, setHostEdits] = useState<Record<string, string>>({});
  const [hostSavedId, setHostSavedId] = useState<string | null>(null);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanName = name.trim();
    const cleanSlug = (slug.trim() || cleanName.toLowerCase().replace(/[^a-z0-9]+/g, '-')).replace(
      /^-|-$/g,
      '',
    );
    if (!cleanName || !cleanSlug) {
      setFormError('Project name and valid slug are required.');
      return;
    }
    setFormError('');
    setSubmitting(true);
    try {
      await onCreateProject({
        name: cleanName,
        slug: cleanSlug,
        repositoryUrl: repo.trim() || 'unlinked',
        languages: lang
          .split(',')
          .map((s) => s.trim())
          .filter(Boolean),
        retentionDays: Math.max(7, Number.parseInt(retention, 10) || 90),
        allowedReplayHosts: allowedHostsInput
          .split(',')
          .map((h) => h.trim().toLowerCase())
          .filter(Boolean),
      });
      setName('');
      setSlug('');
      setRepo('');
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'Failed to create project.');
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div className="space-y-8">
      <div className="border-b border-slate-200 dark:border-slate-800 pb-5">
        <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
          Projects & Environment Registry
        </h2>
        <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
          Persisted in SQLite with strict per-project isolation. Production environments remain read-only for replay by default, and outbound HTTP execution requires explicit per-project host allowlisting.
        </p>
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
        <div className="lg:col-span-7 space-y-4">
          {projects.length === 0 ? (
            <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-8 space-y-2">
              <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                No projects registered yet
              </h3>
              <p className="text-xs text-slate-600 dark:text-slate-400 leading-relaxed">
                Use the form on the right to register your first project. Verprax automatically provisions isolated <code className="font-mono">test</code>, <code className="font-mono">staging</code>, and read-only <code className="font-mono">production</code> environments.
              </p>
            </div>
          ) : (
            projects.map((p) => {
              const envs = environments.filter((e) => e.projectId === p.id);
              const isSelected = p.id === activeProjectId;
              const currentHostsValue =
                hostEdits[p.id] ?? (p.allowedReplayHosts ?? []).join(', ');
              return (
                <div
                  key={p.id}
                  className={`bg-white dark:bg-[#111827] border rounded-xl p-5 space-y-4 ${
                    isSelected
                      ? 'border-blue-600 dark:border-blue-500'
                      : 'border-slate-200 dark:border-slate-800'
                  }`}
                >
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div>
                      <div className="text-xs text-slate-500 dark:text-slate-400 font-mono">
                        {p.slug} · Retention {p.retentionDays}d · {p.languages.join(', ')}
                      </div>
                      <h3 className="mt-1 text-base font-semibold text-slate-900 dark:text-slate-100">
                        {p.name}
                      </h3>
                      <div className="mt-1 flex items-center gap-1.5 text-xs text-slate-500 dark:text-slate-400 font-mono">
                        <GitBranch className="w-3.5 h-3.5" aria-hidden="true" />
                        <span>{p.repositoryUrl}</span>
                      </div>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        type="button"
                        onClick={() => onSelectProject(p.id)}
                        className={`px-3 py-1.5 text-xs font-medium rounded-lg transition-colors whitespace-nowrap shrink-0 ${
                          isSelected
                            ? 'bg-blue-700 text-white'
                            : 'border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800'
                        }`}
                      >
                        {isSelected ? 'Active Workspace' : 'Switch Project'}
                      </button>
                      <button
                        type="button"
                        onClick={() => onExportProject(p.id)}
                        aria-label={`Export ${p.name} JSON`}
                        className="p-2 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-600 dark:text-slate-300 hover:bg-slate-50 dark:hover:bg-slate-800"
                      >
                        <Download className="w-4 h-4" aria-hidden="true" />
                      </button>
                      <button
                        type="button"
                        onClick={() => onDeleteProject(p.id)}
                        aria-label={`Delete project ${p.name}`}
                        className="p-2 rounded-lg border border-slate-200 dark:border-slate-700 text-red-600 dark:text-red-400 hover:bg-red-50 dark:hover:bg-red-950/40"
                      >
                        <Trash2 className="w-4 h-4" aria-hidden="true" />
                      </button>
                    </div>
                  </div>

                  {/* Allowlist Editor */}
                  <div className="border-t border-slate-100 dark:border-slate-800 pt-3 space-y-2">
                    <label
                      htmlFor={`allowlist-${p.id}`}
                      className="block text-xs font-medium text-slate-600 dark:text-slate-400"
                    >
                      SSRF-Safe Outbound HTTP Allowlist (hosts authorized for live scenarios & replays)
                    </label>
                    <div className="flex flex-wrap items-center gap-2">
                      <input
                        id={`allowlist-${p.id}`}
                        type="text"
                        value={currentHostsValue}
                        onChange={(e) =>
                          setHostEdits((prev) => ({ ...prev, [p.id]: e.target.value }))
                        }
                        placeholder="e.g. 127.0.0.1, staging.internal"
                        className="flex-1 min-w-[200px] px-3 py-1.5 text-xs font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                      />
                      <button
                        type="button"
                        onClick={async () => {
                          const hosts = currentHostsValue
                            .split(',')
                            .map((h) => h.trim().toLowerCase())
                            .filter(Boolean);
                          await onUpdateAllowedHosts(p.id, hosts);
                          setHostSavedId(p.id);
                          setTimeout(() => setHostSavedId(null), 2000);
                        }}
                        className="px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
                      >
                        {hostSavedId === p.id ? 'Saved' : 'Save Allowlist'}
                      </button>
                    </div>
                  </div>

                  <div className="border-t border-slate-100 dark:border-slate-800 pt-3">
                    <div className="text-xs font-medium text-slate-500 dark:text-slate-400 mb-2">
                      Registered Environments ({envs.length})
                    </div>
                    <div className="divide-y divide-slate-100 dark:divide-slate-800/70">
                      {envs.map((env) => (
                        <div
                          key={env.id}
                          className="py-2 flex items-center justify-between text-xs gap-2"
                        >
                          <span className="font-mono text-slate-800 dark:text-slate-200">
                            {env.name} <span className="text-slate-400">/ {env.kind}</span>
                          </span>
                          <span
                            className={
                              env.kind === 'production'
                                ? 'text-amber-700 dark:text-amber-400 font-medium'
                                : 'text-emerald-700 dark:text-emerald-400'
                            }
                          >
                            {env.kind === 'production'
                              ? 'Read-only · Replay Locked'
                              : 'Sandbox Execution Permitted'}
                          </span>
                        </div>
                      ))}
                    </div>
                    {isSelected && (
                      <div className="mt-3 flex flex-wrap items-center gap-2">
                        <label htmlFor={`env-name-${p.id}`} className="sr-only">
                          New environment name
                        </label>
                        <input
                          id={`env-name-${p.id}`}
                          type="text"
                          value={newEnvName}
                          onChange={(e) => setNewEnvName(e.target.value)}
                          placeholder="Add environment (e.g. qa-eu)"
                          className="flex-1 min-w-[160px] px-3 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                        />
                        <label htmlFor={`env-kind-${p.id}`} className="sr-only">
                          Environment kind
                        </label>
                        <select
                          id={`env-kind-${p.id}`}
                          value={newEnvKind}
                          onChange={(e) => setNewEnvKind(e.target.value as EnvironmentKind)}
                          className="px-2.5 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                        >
                          <option value="local">local</option>
                          <option value="development">development</option>
                          <option value="testing">testing</option>
                          <option value="staging">staging</option>
                          <option value="production">production</option>
                          <option value="custom">custom</option>
                        </select>
                        <button
                          type="button"
                          onClick={async () => {
                            if (newEnvName.trim()) {
                              await onAddEnvironment(p.id, newEnvName.trim(), newEnvKind);
                              setNewEnvName('');
                            }
                          }}
                          className="px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 text-slate-800 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 whitespace-nowrap shrink-0"
                        >
                          Add Environment
                        </button>
                      </div>
                    )}
                  </div>
                </div>
              );
            })
          )}
        </div>

        <form
          onSubmit={handleSubmit}
          className="lg:col-span-5 bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-6 space-y-4"
        >
          <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
            Register New Project
          </h3>
          <div className="space-y-3">
            <div>
              <label
                htmlFor="proj-name"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Project Name
              </label>
              <input
                id="proj-name"
                type="text"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="e.g. Payments Gateway Service"
                className="w-full px-3 py-2 text-sm rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
            <div>
              <label
                htmlFor="proj-slug"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Slug Identifier
              </label>
              <input
                id="proj-slug"
                type="text"
                value={slug}
                onChange={(e) => setSlug(e.target.value)}
                placeholder="payments-gateway"
                className="w-full px-3 py-2 text-sm font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
            <div>
              <label
                htmlFor="proj-repo"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Repository Reference
              </label>
              <input
                id="proj-repo"
                type="text"
                value={repo}
                onChange={(e) => setRepo(e.target.value)}
                placeholder="git@github.com:org/payments-gateway.git"
                className="w-full px-3 py-2 text-sm font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
            <div>
              <label
                htmlFor="proj-allowlist"
                className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
              >
                Allowed HTTP Replay / Test Hosts (comma-separated)
              </label>
              <input
                id="proj-allowlist"
                type="text"
                value={allowedHostsInput}
                onChange={(e) => setAllowedHostsInput(e.target.value)}
                placeholder="127.0.0.1, staging.internal"
                className="w-full px-3 py-2 text-sm font-mono rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
              />
            </div>
            <div className="grid grid-cols-2 gap-3">
              <div>
                <label
                  htmlFor="proj-lang"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Stack / Languages
                </label>
                <input
                  id="proj-lang"
                  type="text"
                  value={lang}
                  onChange={(e) => setLang(e.target.value)}
                  className="w-full px-3 py-2 text-sm rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
              <div>
                <label
                  htmlFor="proj-retention"
                  className="block text-xs font-medium text-slate-700 dark:text-slate-300 mb-1"
                >
                  Retention (Days)
                </label>
                <input
                  id="proj-retention"
                  type="number"
                  min={7}
                  max={3650}
                  value={retention}
                  onChange={(e) => setRetention(e.target.value)}
                  className="w-full px-3 py-2 text-sm font-mono tabular-nums rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-900 dark:text-slate-100"
                />
              </div>
            </div>
          </div>

          {formError && (
            <p className="text-xs text-red-600 dark:text-red-400" role="alert">
              {formError}
            </p>
          )}

          <button
            type="submit"
            disabled={submitting}
            className="w-full inline-flex items-center justify-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white transition-colors"
          >
            <Plus className="w-4 h-4" aria-hidden="true" />
            {submitting ? 'Registering...' : 'Register Isolated Project'}
          </button>
        </form>
      </div>
    </div>
  );
}

interface WorkflowsProps {
  workflows: DiscoveredWorkflow[];
  environments: EnvironmentRecord[];
  onToggleConfirm: (workflowId: string) => Promise<void>;
  onProposeScenarios: (workflow: DiscoveredWorkflow) => Promise<void>;
  onInspectTrace: (traceId: string) => void;
}

export function WorkflowsView({
  workflows,
  environments,
  onToggleConfirm,
  onProposeScenarios,
  onInspectTrace,
}: WorkflowsProps) {
  const [envFilter, setEnvFilter] = useState<string>('all');
  const envNameById = new Map(environments.map((e) => [e.id, e.name]));

  const visible = workflows.filter(
    (w) => envFilter === 'all' || w.environmentId === envFilter,
  );

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-end justify-between gap-4 border-b border-slate-200 dark:border-slate-800 pb-5">
        <div>
          <h2 className="text-xl font-semibold text-slate-900 dark:text-slate-50">
            Discovered Workflows & Behavioural Memory
          </h2>
          <p className="mt-1 text-sm text-slate-600 dark:text-slate-400">
            Execution sequences synthesized directly from correlated OpenTelemetry spans stored in SQLite. Confirm observed paths to promote them into project memory.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <label htmlFor="wf-env-filter" className="text-xs font-medium text-slate-600 dark:text-slate-400">
            Environment
          </label>
          <select
            id="wf-env-filter"
            value={envFilter}
            onChange={(e) => setEnvFilter(e.target.value)}
            className="px-3 py-1.5 text-xs rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-[#111827] text-slate-900 dark:text-slate-100"
          >
            <option value="all">All environments (separated per row)</option>
            {environments.map((env) => (
              <option key={env.id} value={env.id}>
                {env.name} ({env.kind})
              </option>
            ))}
          </select>
        </div>
      </div>

      {visible.length === 0 ? (
        <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-8 text-center">
          <p className="text-sm text-slate-600 dark:text-slate-400">
            No workflows discovered yet. Ingest real OpenTelemetry traces in Runtime Explorer or via <code className="font-mono text-xs">POST /v1/traces</code>.
          </p>
        </div>
      ) : (
        <div className="space-y-4">
          {visible.map((wf) => (
            <article
              key={wf.id}
              className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-5 space-y-4"
            >
              <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="space-y-1">
                  <div className="text-xs text-slate-500 dark:text-slate-400 font-mono tabular-nums">
                    Provenance: Observed · {envNameById.get(wf.environmentId) ?? wf.environmentId} · {wf.observationCount} traces · p95 {wf.p95DurationMs}ms · Error {(wf.errorRate * 100).toFixed(1)}%
                  </div>
                  <h3 className="text-base font-semibold text-slate-900 dark:text-slate-100">
                    {wf.name}
                  </h3>
                </div>
                <div className="flex flex-wrap items-center gap-2 shrink-0">
                  <button
                    type="button"
                    onClick={() => onToggleConfirm(wf.id)}
                    className={`inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg transition-colors whitespace-nowrap shrink-0 ${
                      wf.confirmedByHuman
                        ? 'bg-emerald-700 text-white hover:bg-emerald-800'
                        : 'border border-slate-300 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800'
                    }`}
                  >
                    <Check className="w-3.5 h-3.5" aria-hidden="true" />
                    {wf.confirmedByHuman ? 'Confirmed in Memory' : 'Confirm Workflow'}
                  </button>
                  <button
                    type="button"
                    onClick={() => onProposeScenarios(wf)}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 text-white transition-colors whitespace-nowrap shrink-0"
                  >
                    Propose Scenarios
                  </button>
                </div>
              </div>

              <div className="border-t border-slate-100 dark:border-slate-800 pt-3">
                <div className="text-xs font-medium text-slate-500 dark:text-slate-400 mb-2">
                  Observed Execution Sequence
                </div>
                <ol className="flex flex-wrap items-center gap-y-2 text-xs font-mono text-slate-800 dark:text-slate-200">
                  {wf.steps.map((step, i) => (
                    <li key={`${wf.id}-${i}`} className="flex items-center">
                      <span>{step}</span>
                      {i < wf.steps.length - 1 && (
                        <ArrowRight className="w-3.5 h-3.5 mx-2 text-slate-400" aria-hidden="true" />
                      )}
                    </li>
                  ))}
                </ol>
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-slate-500 dark:text-slate-400 border-t border-slate-100 dark:border-slate-800 pt-3">
                <div className="flex flex-wrap items-center gap-2">
                  <span>Evidence traces:</span>
                  {wf.sampleTraceIds.slice(0, 4).map((tid) => (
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
                {wf.errorRate > 0 && (
                  <span className="inline-flex items-center gap-1 text-red-600 dark:text-red-400 font-medium">
                    <ShieldAlert className="w-3.5 h-3.5" aria-hidden="true" />
                    Observed failures present
                  </span>
                )}
              </div>
            </article>
          ))}
        </div>
      )}
    </div>
  );
}
