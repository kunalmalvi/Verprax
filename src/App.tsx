import React, { useCallback, useEffect, useState } from 'react';
import {
  Activity,
  Bot,
  FileCode2,
  FolderKanban,
  GitCompare,
  History,
  LayoutDashboard,
  Menu,
  Moon,
  Network,
  PlayCircle,
  Plug,
  RotateCcw,
  Settings,
  ShieldAlert,
  Sun,
  Workflow,
  X,
} from 'lucide-react';
import type {
  ApiTokenRecord,
  AuditEntry,
  AuthStatus,
  DiscoveredWorkflow,
  EnvironmentKind,
  EnvironmentRecord,
  NavSectionId,
  Project,
  RedactionPolicy,
  ScenarioCategory,
  ScenarioRecord,
  WorkspaceSnapshot,
} from './engine/types';
import { DEFAULT_REDACTION_POLICY } from './engine/verpraxEngine';
import { BRAND_METADATA } from './engine/brandInfo';
import { apiClient, type HttpExecutionResponse, type OtlpIngestResponse } from './api/client';
import { AuthGate } from './components/AuthGate';
import {
  OverviewView,
  ProjectsView,
  WorkflowsView,
} from './components/OverviewAndProjectsViews';
import { BehaviourMapView } from './components/BehaviourMapView';
import { RuntimeExplorerView } from './components/RuntimeExplorerView';
import {
  BehaviourContractsView,
  RealityReplayView,
  ScenariosView,
} from './components/ContractsAndScenariosViews';
import {
  AgentConnectionsView,
  ComparisonsView,
  ExecutionHistoryView,
  IntegrationsView,
  RegressionsView,
  SettingsView,
} from './components/IntelligenceAndAgentViews';

const NAV_ITEMS: Array<{ id: NavSectionId; label: string; icon: React.ComponentType<{ className?: string }> }> = [
  { id: 'overview', label: 'Overview', icon: LayoutDashboard },
  { id: 'projects', label: 'Projects', icon: FolderKanban },
  { id: 'behaviour-map', label: 'Behaviour Map', icon: Network },
  { id: 'workflows', label: 'Workflows', icon: Workflow },
  { id: 'runtime-explorer', label: 'Runtime Explorer', icon: Activity },
  { id: 'scenarios', label: 'Scenarios', icon: PlayCircle },
  { id: 'reality-replay', label: 'Reality Replay', icon: RotateCcw },
  { id: 'contracts', label: 'Behaviour Contracts', icon: FileCode2 },
  { id: 'comparisons', label: 'Comparisons', icon: GitCompare },
  { id: 'regressions', label: 'Regressions', icon: ShieldAlert },
  { id: 'integrations', label: 'Integrations', icon: Plug },
  { id: 'agent-connections', label: 'Agent Connections', icon: Bot },
  { id: 'execution-history', label: 'Execution History', icon: History },
  { id: 'settings', label: 'Settings', icon: Settings },
];

export default function App() {
  const [authStatus, setAuthStatus] = useState<AuthStatus | null>(null);
  const [authActor, setAuthActor] = useState<string | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);

  const [projects, setProjects] = useState<Project[]>([]);
  const [allEnvironments, setAllEnvironments] = useState<EnvironmentRecord[]>([]);
  const [activeProjectId, setActiveProjectId] = useState<string | null>(null);
  const [snapshot, setSnapshot] = useState<WorkspaceSnapshot | null>(null);
  const [tokens, setTokens] = useState<ApiTokenRecord[]>([]);
  const [auditLogs, setAuditLogs] = useState<AuditEntry[]>([]);
  const [redactionPolicy, setRedactionPolicy] = useState<RedactionPolicy>(DEFAULT_REDACTION_POLICY);

  const [activeSection, setActiveSection] = useState<NavSectionId>('overview');
  const [selectedTraceId, setSelectedTraceId] = useState<string | null>(null);
  const [replayTraceId, setReplayTraceId] = useState<string | null>(null);
  const [lastIngestionNotice, setLastIngestionNotice] = useState<string | null>(null);
  const [mobileNavOpen, setMobileNavOpen] = useState(false);
  const [darkMode, setDarkMode] = useState(false);

  useEffect(() => {
    document.documentElement.classList.toggle('dark', darkMode);
  }, [darkMode]);

  useEffect(() => {
    apiClient
      .getAuthStatus()
      .then((s) => setAuthStatus(s))
      .catch((err) => {
        setBootError(err instanceof Error ? err.message : 'Unable to reach Verprax server.');
      });
  }, []);

  const refreshGlobalData = useCallback(async (preferredProjectId?: string | null) => {
    const [projRes, tokRes, audRes] = await Promise.all([
      apiClient.listProjects(),
      apiClient.listTokens(),
      apiClient.listAuditLogs(),
    ]);
    setProjects(projRes.projects);
    setAllEnvironments(projRes.environments);
    setTokens(tokRes.tokens);
    setAuditLogs(audRes.auditLogs);

    const nextId =
      preferredProjectId !== undefined
        ? preferredProjectId
        : activeProjectId && projRes.projects.some((p) => p.id === activeProjectId)
          ? activeProjectId
          : projRes.projects[0]?.id ?? null;

    setActiveProjectId(nextId);

    if (nextId) {
      const ws = await apiClient.getWorkspace(nextId);
      setSnapshot(ws);
      setRedactionPolicy(ws.redactionPolicy);
    } else {
      setSnapshot(null);
    }
  }, [activeProjectId]);

  const refreshActiveWorkspace = useCallback(async (projectId: string | null) => {
    if (!projectId) {
      setSnapshot(null);
      return;
    }
    const [ws, audRes] = await Promise.all([
      apiClient.getWorkspace(projectId),
      apiClient.listAuditLogs(),
    ]);
    setSnapshot(ws);
    setRedactionPolicy(ws.redactionPolicy);
    setAuditLogs(audRes.auditLogs);
  }, []);

  const handleClaim = async (email: string, password: string) => {
    const res = await apiClient.claimWorkspace(email, password);
    apiClient.setToken(res.token);
    setAuthActor(res.actor);
    setAuthStatus({ initialized: true, mode: 'claimed_password', adminEmail: email });
    await refreshGlobalData(null);
  };

  const handleLogin = async (password: string) => {
    const res = await apiClient.login(password);
    apiClient.setToken(res.token);
    setAuthActor(res.actor);
    await refreshGlobalData();
  };

  const handleSignOut = () => {
    apiClient.setToken(null);
    setAuthActor(null);
    setProjects([]);
    setAllEnvironments([]);
    setSnapshot(null);
    setActiveProjectId(null);
  };

  const handleSelectProject = async (projectId: string) => {
    setActiveProjectId(projectId);
    setSelectedTraceId(null);
    setReplayTraceId(null);
    setLastIngestionNotice(null);
    await refreshActiveWorkspace(projectId);
  };

  const handleCreateProject = async (input: {
    name: string;
    slug: string;
    repositoryUrl: string;
    languages: string[];
    retentionDays: number;
    allowedReplayHosts: string[];
  }) => {
    const res = await apiClient.createProject(input);
    await refreshGlobalData(res.project.id);
  };

  const handleUpdateAllowedHosts = async (projectId: string, hosts: string[]) => {
    await apiClient.updateAllowedHosts(projectId, hosts);
    await refreshGlobalData(activeProjectId);
  };

  const handleAddEnvironment = async (projectId: string, name: string, kind: EnvironmentKind) => {
    await apiClient.addEnvironment(projectId, name, kind);
    await refreshGlobalData(activeProjectId);
  };

  const handleDeleteProject = async (projectId: string) => {
    await apiClient.deleteProject(projectId);
    await refreshGlobalData(activeProjectId === projectId ? null : activeProjectId);
  };

  const handleExportProject = async (projectId: string) => {
    const bundle = await apiClient.exportProject(projectId);
    const proj = projects.find((p) => p.id === projectId);
    const blob = new Blob([JSON.stringify(bundle, null, 2)], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${proj?.slug ?? projectId}-verprax-export.json`;
    a.click();
    URL.revokeObjectURL(url);
  };

  const handleSubmitOtlpPayload = async (
    environmentId: string,
    payload: Record<string, unknown>,
  ): Promise<OtlpIngestResponse> => {
    if (!activeProjectId) throw new Error('No active project selected.');
    const res = await apiClient.ingestOtlpPayload(activeProjectId, environmentId, payload);
    setLastIngestionNotice(
      `Persisted ${res.accepted} OTLP span(s) to SQLite (${res.redactedFields} sensitive fields redacted, ${res.deduplicated} deduplicated).`,
    );
    await refreshActiveWorkspace(activeProjectId);
    return res;
  };

  const handleToggleConfirmWorkflow = async (workflowId: string) => {
    if (!activeProjectId) return;
    await apiClient.toggleConfirmWorkflow(activeProjectId, workflowId);
    await refreshActiveWorkspace(activeProjectId);
  };

  const handleProposeScenarios = async (wf: DiscoveredWorkflow) => {
    if (!activeProjectId) return;
    await apiClient.proposeScenarios(activeProjectId, wf.id);
    await refreshActiveWorkspace(activeProjectId);
    setActiveSection('scenarios');
  };

  const handleSaveContractYaml = async (rawYaml: string, contractId?: string) => {
    if (!activeProjectId) throw new Error('No active project selected.');
    const res = await apiClient.saveContract(activeProjectId, rawYaml, contractId);
    await refreshActiveWorkspace(activeProjectId);
    return res.contract;
  };

  const handleCreateScenario = async (input: {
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
  }) => {
    if (!activeProjectId) throw new Error('No active project selected.');
    await apiClient.createScenario(activeProjectId, input);
    await refreshActiveWorkspace(activeProjectId);
  };

  const handleApproveScenario = async (scenarioId: string) => {
    if (!activeProjectId) return;
    await apiClient.approveScenario(activeProjectId, scenarioId);
    await refreshActiveWorkspace(activeProjectId);
  };

  const handleRunScenario = async (scn: ScenarioRecord): Promise<HttpExecutionResponse> => {
    if (!activeProjectId) throw new Error('No active project selected.');
    const outcome = await apiClient.runScenario(activeProjectId, scn.id);
    await refreshActiveWorkspace(activeProjectId);
    return outcome;
  };

  const handleExecuteReplay = async (input: {
    sourceTraceId: string;
    targetEnvironmentId: string;
    method: string;
    targetUrl: string;
  }): Promise<HttpExecutionResponse> => {
    if (!activeProjectId) throw new Error('No active project selected.');
    const outcome = await apiClient.executeReplay(activeProjectId, input);
    await refreshActiveWorkspace(activeProjectId);
    return outcome;
  };

  const handleCreateToken = async (name: string, projectId: string | null) => {
    const res = await apiClient.createToken({
      name,
      scopes: ['ingest', 'mcp', 'read'],
      projectId,
    });
    const [tokRes, audRes] = await Promise.all([
      apiClient.listTokens(),
      apiClient.listAuditLogs(),
    ]);
    setTokens(tokRes.tokens);
    setAuditLogs(audRes.auditLogs);
    return res;
  };

  const handleRevokeToken = async (tokenId: string) => {
    await apiClient.revokeToken(tokenId);
    const tokRes = await apiClient.listTokens();
    setTokens(tokRes.tokens);
  };

  const handleUpdateRedactionPolicy = async (next: RedactionPolicy) => {
    const res = await apiClient.updateRedactionPolicy(next);
    setRedactionPolicy(res.redactionPolicy);
    if (activeProjectId) {
      await refreshActiveWorkspace(activeProjectId);
    }
  };

  const handleInvokeMcpRpc = async (body: {
    jsonrpc: '2.0';
    id: string | number;
    method: string;
    params?: Record<string, unknown>;
  }) => {
    const res = await apiClient.invokeMcpRpc(body);
    if (activeProjectId) {
      await refreshActiveWorkspace(activeProjectId);
    }
    return res;
  };

  if (bootError) {
    return (
      <div className="min-h-screen flex items-center justify-center bg-slate-50 dark:bg-[#0B0F17] p-6">
        <div className="max-w-md bg-white dark:bg-[#111827] border border-red-200 dark:border-red-900 rounded-xl p-6 space-y-2">
          <h1 className="text-base font-semibold text-red-700 dark:text-red-400">
            Verprax Server Unreachable
          </h1>
          <p className="text-xs text-slate-600 dark:text-slate-400">{bootError}</p>
        </div>
      </div>
    );
  }

  if (!authStatus) {
    return (
      <div className="min-h-screen flex items-center justify-center bg-slate-50 dark:bg-[#0B0F17] text-xs font-mono text-slate-500">
        Connecting to Verprax SQLite workspace...
      </div>
    );
  }

  if (!authActor) {
    return <AuthGate status={authStatus} onClaim={handleClaim} onLogin={handleLogin} />;
  }

  const activeProject = snapshot?.project ?? projects.find((p) => p.id === activeProjectId) ?? null;
  const projectEnvs = snapshot?.environments ?? [];
  const projectEvents = snapshot?.events ?? [];
  const projectWorkflows = snapshot?.workflows ?? [];
  const behaviourGraph = snapshot?.graph ?? { projectId: '', nodes: [], edges: [] };
  const projectContracts = snapshot?.contracts ?? [];
  const projectScenarios = snapshot?.scenarios ?? [];
  const projectRuns = snapshot?.runs ?? [];
  const regressionFindings = snapshot?.findings ?? [];

  const currentNavLabel =
    NAV_ITEMS.find((n) => n.id === activeSection)?.label ?? 'Overview';

  const requireProjectPrompt = (
    <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-8 max-w-xl space-y-3">
      <h2 className="text-base font-semibold text-slate-900 dark:text-slate-100">
        Select or Register a Project
      </h2>
      <p className="text-xs text-slate-600 dark:text-slate-400 leading-relaxed">
        No active project is registered in this workspace yet. Create a project first to scope telemetry, contracts, scenarios, and MCP invocations.
      </p>
      <button
        type="button"
        onClick={() => setActiveSection('projects')}
        className="px-4 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 text-white"
      >
        Go to Projects
      </button>
    </div>
  );

  return (
    <div className="min-h-screen flex bg-slate-50 dark:bg-[#0B0F17] text-slate-900 dark:text-slate-100">
      {/* Desktop Sidebar */}
      <aside
        aria-label="Primary Navigation"
        className="hidden lg:flex lg:flex-col lg:w-64 shrink-0 border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-[#111827]"
      >
        <div className="h-16 px-5 flex items-center gap-2.5 border-b border-slate-200 dark:border-slate-800">
          <svg
            viewBox="0 0 64 64"
            className="w-7 h-7 shrink-0"
            fill="none"
            aria-hidden="true"
          >
            <rect width="64" height="64" rx="14" fill="#0F172A" />
            <path
              d="M16 18L30.5 47H33.5L48 18"
              stroke="#E2E8F0"
              strokeWidth="4.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <path
              d="M25 18L32 32.5L39 18"
              stroke="#3B82F6"
              strokeWidth="4.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            />
            <circle cx="32" cy="48" r="3.5" fill="#16A34A" />
          </svg>
          <span className="text-base font-bold tracking-tight text-slate-900 dark:text-slate-50 whitespace-nowrap shrink-0">
            {BRAND_METADATA.name}
          </span>
        </div>

        <nav className="flex-1 overflow-y-auto px-3 py-4 space-y-0.5">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = activeSection === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActiveSection(item.id)}
                className={`w-full flex items-center gap-2.5 px-3 py-2 text-sm rounded-lg transition-colors whitespace-nowrap shrink-0 text-left ${
                  active
                    ? 'bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900 font-medium'
                    : 'text-slate-600 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800/70 hover:text-slate-900 dark:hover:text-slate-100'
                }`}
              >
                <Icon className="w-4 h-4 shrink-0" aria-hidden="true" />
                <span className="truncate">{item.label}</span>
              </button>
            );
          })}
        </nav>
      </aside>

      {/* Mobile Navigation Drawer */}
      {mobileNavOpen && (
        <div className="fixed inset-0 z-50 lg:hidden flex">
          <div
            className="fixed inset-0 bg-slate-950/50"
            onClick={() => setMobileNavOpen(false)}
          />
          <aside className="relative w-72 max-w-[85vw] bg-white dark:bg-[#111827] h-full flex flex-col border-r border-slate-200 dark:border-slate-800">
            <div className="h-14 px-4 flex items-center justify-between border-b border-slate-200 dark:border-slate-800">
              <span className="text-base font-bold text-slate-900 dark:text-slate-50">
                {BRAND_METADATA.name}
              </span>
              <button
                type="button"
                aria-label="Close navigation menu"
                onClick={() => setMobileNavOpen(false)}
                className="p-2 rounded-lg text-slate-600 dark:text-slate-300"
              >
                <X className="w-5 h-5" aria-hidden="true" />
              </button>
            </div>
            <nav className="flex-1 overflow-y-auto p-3 space-y-1">
              {NAV_ITEMS.map((item) => {
                const Icon = item.icon;
                const active = activeSection === item.id;
                return (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => {
                      setActiveSection(item.id);
                      setMobileNavOpen(false);
                    }}
                    className={`w-full flex items-center gap-2.5 px-3 py-2.5 text-sm rounded-lg text-left ${
                      active
                        ? 'bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900 font-medium'
                        : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
                    }`}
                  >
                    <Icon className="w-4 h-4 shrink-0" aria-hidden="true" />
                    <span>{item.label}</span>
                  </button>
                );
              })}
            </nav>
          </aside>
        </div>
      )}

      {/* Main Content Area */}
      <div className="flex-1 flex flex-col min-w-0">
        <header className="h-16 px-4 lg:px-8 border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-[#111827] flex items-center justify-between gap-4 shrink-0">
          <div className="flex items-center gap-3 min-w-0">
            <button
              type="button"
              aria-label="Open navigation menu"
              onClick={() => setMobileNavOpen(true)}
              className="lg:hidden p-2 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200"
            >
              <Menu className="w-4 h-4" aria-hidden="true" />
            </button>
            <div className="flex items-center gap-2 text-sm truncate">
              <span className="text-slate-500 dark:text-slate-400 hidden sm:inline">
                {activeProject?.name ?? 'Workspace'}
              </span>
              <span className="text-slate-300 dark:text-slate-700 hidden sm:inline">/</span>
              <h1 className="font-semibold text-slate-900 dark:text-slate-50 truncate">
                {currentNavLabel}
              </h1>
            </div>
          </div>

          <div className="flex items-center gap-3 shrink-0">
            {projects.length > 0 && (
              <>
                <label htmlFor="header-project-select" className="sr-only">
                  Select active project
                </label>
                <select
                  id="header-project-select"
                  value={activeProject?.id ?? ''}
                  onChange={(e) => handleSelectProject(e.target.value)}
                  className="hidden sm:block px-3 py-1.5 text-xs font-medium rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-800 dark:text-slate-200 max-w-[260px] truncate"
                >
                  {projects.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name}
                    </option>
                  ))}
                </select>
              </>
            )}
            <button
              type="button"
              aria-label={darkMode ? 'Switch to light theme' : 'Switch to dark theme'}
              onClick={() => setDarkMode((d) => !d)}
              className="p-2 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 transition-colors shrink-0"
            >
              {darkMode ? (
                <Sun className="w-4 h-4" aria-hidden="true" />
              ) : (
                <Moon className="w-4 h-4" aria-hidden="true" />
              )}
            </button>
          </div>
        </header>

        <main className="flex-1 p-4 lg:p-8 max-w-[1320px] w-full mx-auto">
          {activeSection === 'overview' && (
            <OverviewView
              project={activeProject}
              environments={projectEnvs}
              events={projectEvents}
              workflows={projectWorkflows}
              contracts={projectContracts}
              scenarios={projectScenarios}
              findings={regressionFindings}
              runs={projectRuns}
              onNavigate={setActiveSection}
            />
          )}

          {activeSection === 'projects' && (
            <ProjectsView
              projects={projects}
              environments={allEnvironments}
              activeProjectId={activeProject?.id ?? null}
              onSelectProject={handleSelectProject}
              onCreateProject={handleCreateProject}
              onUpdateAllowedHosts={handleUpdateAllowedHosts}
              onAddEnvironment={handleAddEnvironment}
              onDeleteProject={handleDeleteProject}
              onExportProject={handleExportProject}
            />
          )}

          {activeSection === 'behaviour-map' &&
            (activeProject ? (
              <BehaviourMapView
                graph={behaviourGraph}
                onInspectTrace={(tid) => {
                  setSelectedTraceId(tid);
                  setActiveSection('runtime-explorer');
                }}
                onNavigateContracts={() => setActiveSection('contracts')}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'workflows' &&
            (activeProject ? (
              <WorkflowsView
                workflows={projectWorkflows}
                environments={projectEnvs}
                onToggleConfirm={handleToggleConfirmWorkflow}
                onProposeScenarios={handleProposeScenarios}
                onInspectTrace={(tid) => {
                  setSelectedTraceId(tid);
                  setActiveSection('runtime-explorer');
                }}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'runtime-explorer' &&
            (activeProject ? (
              <RuntimeExplorerView
                project={activeProject}
                events={projectEvents}
                environments={projectEnvs}
                selectedTraceId={selectedTraceId}
                onSelectTrace={setSelectedTraceId}
                onSubmitOtlpPayload={handleSubmitOtlpPayload}
                onSendToReplay={(tid) => {
                  setReplayTraceId(tid);
                  setActiveSection('reality-replay');
                }}
                lastIngestionNotice={lastIngestionNotice}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'scenarios' &&
            (activeProject ? (
              <ScenariosView
                project={activeProject}
                scenarios={projectScenarios}
                environments={projectEnvs}
                onApproveScenario={handleApproveScenario}
                onRunScenario={handleRunScenario}
                onCreateScenario={handleCreateScenario}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'reality-replay' &&
            (activeProject ? (
              <RealityReplayView
                project={activeProject}
                events={projectEvents}
                environments={projectEnvs}
                initialTraceId={replayTraceId}
                onExecuteReplay={handleExecuteReplay}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'contracts' &&
            (activeProject ? (
              <BehaviourContractsView
                contracts={projectContracts}
                onSaveContractYaml={handleSaveContractYaml}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'comparisons' &&
            (activeProject ? (
              <ComparisonsView
                projectId={activeProject.id}
                events={projectEvents}
                environments={projectEnvs}
                contracts={projectContracts}
                onInspectTrace={(tid) => {
                  setSelectedTraceId(tid);
                  setActiveSection('runtime-explorer');
                }}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'regressions' &&
            (activeProject ? (
              <RegressionsView
                findings={regressionFindings}
                onInspectTrace={(tid) => {
                  setSelectedTraceId(tid);
                  setActiveSection('runtime-explorer');
                }}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'integrations' && (
            <IntegrationsView
              activeProject={activeProject}
              tokens={tokens}
              onCreateToken={handleCreateToken}
              onRevokeToken={handleRevokeToken}
              redactionPolicy={redactionPolicy}
              onUpdateRedactionPolicy={handleUpdateRedactionPolicy}
            />
          )}

          {activeSection === 'agent-connections' &&
            (activeProject ? (
              <AgentConnectionsView
                project={activeProject}
                environments={projectEnvs}
                onInvokeMcpRpc={handleInvokeMcpRpc}
              />
            ) : (
              requireProjectPrompt
            ))}

          {activeSection === 'execution-history' && (
            <ExecutionHistoryView runs={projectRuns} auditLogs={auditLogs} />
          )}

          {activeSection === 'settings' && (
            <SettingsView
              actor={authActor}
              darkMode={darkMode}
              onToggleTheme={() => setDarkMode((d) => !d)}
              onSignOut={handleSignOut}
            />
          )}
        </main>
      </div>
    </div>
  );
}
