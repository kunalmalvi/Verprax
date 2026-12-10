import React, { useEffect, useState } from 'react';
import { Check, CheckCircle2, Copy, Moon, Play, Sun, Terminal, XCircle } from 'lucide-react';
import { BRAND_METADATA } from './engine/brandInfo';

type HarnessId =
  | 'claude-code'
  | 'codex'
  | 'cursor'
  | 'windsurf'
  | 'gemini-cli'
  | 'vscode'
  | 'claude-desktop'
  | 'generic';

interface HarnessAdapter {
  id: HarnessId;
  name: string;
  configPath: string;
  instructionPath: string;
  primaryNote: string;
  buildStdio: () => string;
  buildHttp: (mcpUrl: string) => string;
}

const HARNESS_ADAPTERS: HarnessAdapter[] = [
  {
    id: 'claude-code',
    name: 'Claude Code',
    configPath: '.mcp.json (project) or CLI',
    instructionPath: 'agent-integration/claude-code/project-instructions.md',
    primaryNote: 'Host launches Verprax over STDIO automatically on session start. Zero daemon or login required.',
    buildStdio: () =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: {
              command: 'verprax',
              args: ['serve', '--transport', 'stdio'],
            },
          },
        },
        null,
        2,
      ),
    buildHttp: (mcpUrl) =>
      `claude mcp add --transport http verprax ${mcpUrl}`,
  },
  {
    id: 'codex',
    name: 'OpenAI Codex',
    configPath: '~/.codex/config.toml',
    instructionPath: 'agent-integration/codex/AGENTS.md',
    primaryNote: 'Codex automatically reads Verprax server-wide instructions during MCP initialize and invokes tools with strict schemas.',
    buildStdio: () =>
      `[mcp_servers.verprax]\ncommand = "verprax"\nargs = ["serve", "--transport", "stdio"]`,
    buildHttp: (mcpUrl) =>
      `[mcp_servers.verprax]\nurl = "${mcpUrl}"`,
  },
  {
    id: 'cursor',
    name: 'Cursor',
    configPath: '.cursor/mcp.json',
    instructionPath: 'agent-integration/cursor/rules/verprax.mdc',
    primaryNote: 'Pair with .cursor/rules/verprax.mdc for reliable autonomous invocation during bug fixes and refactors.',
    buildStdio: () =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: {
              command: 'verprax',
              args: ['serve', '--transport', 'stdio'],
            },
          },
        },
        null,
        2,
      ),
    buildHttp: (mcpUrl) =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: { url: mcpUrl },
          },
        },
        null,
        2,
      ),
  },
  {
    id: 'windsurf',
    name: 'Windsurf',
    configPath: '~/.codeium/windsurf/mcp_config.json',
    instructionPath: 'agent-integration/windsurf/instructions/verprax.md',
    primaryNote: 'Supports host-managed STDIO locally or remote Streamable HTTP via serverUrl.',
    buildStdio: () =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: {
              command: 'verprax',
              args: ['serve', '--transport', 'stdio'],
            },
          },
        },
        null,
        2,
      ),
    buildHttp: (mcpUrl) =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: { serverUrl: mcpUrl },
          },
        },
        null,
        2,
      ),
  },
  {
    id: 'gemini-cli',
    name: 'Gemini CLI',
    configPath: '~/.gemini/settings.json',
    instructionPath: 'agent-integration/gemini/GEMINI.md',
    primaryNote: 'Host-managed STDIO launches per session; optional remote Streamable HTTP uses httpUrl.',
    buildStdio: () =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: {
              command: 'verprax',
              args: ['serve', '--transport', 'stdio'],
            },
          },
        },
        null,
        2,
      ),
    buildHttp: (mcpUrl) =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: { httpUrl: mcpUrl },
          },
        },
        null,
        2,
      ),
  },
  {
    id: 'vscode',
    name: 'VS Code / Copilot',
    configPath: '.vscode/mcp.json',
    instructionPath: 'agent-integration/vscode/copilot-instructions.md',
    primaryNote: 'Uses top-level "servers" key with type "stdio" (local default) or "http" (remote).',
    buildStdio: () =>
      JSON.stringify(
        {
          servers: {
            verprax: {
              type: 'stdio',
              command: 'verprax',
              args: ['serve', '--transport', 'stdio'],
            },
          },
        },
        null,
        2,
      ),
    buildHttp: (mcpUrl) =>
      JSON.stringify(
        {
          servers: {
            verprax: { type: 'http', url: mcpUrl },
          },
        },
        null,
        2,
      ),
  },
  {
    id: 'claude-desktop',
    name: 'Claude Desktop',
    configPath: 'claude_desktop_config.json',
    instructionPath: 'agent-integration/shared/server-instructions.md',
    primaryNote: 'Launches local STDIO binary directly; pass VERPRAX_WORKSPACE_ROOT when targeting a specific repository.',
    buildStdio: () =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: {
              command: 'verprax',
              args: ['serve', '--transport', 'stdio'],
              env: { VERPRAX_WORKSPACE_ROOT: '/path/to/your/repo' },
            },
          },
        },
        null,
        2,
      ),
    buildHttp: (mcpUrl) =>
      JSON.stringify(
        {
          mcpServers: {
            verprax: { command: 'npx', args: ['-y', 'mcp-remote', mcpUrl] },
          },
        },
        null,
        2,
      ),
  },
  {
    id: 'generic',
    name: 'Generic MCP / Node Runtime',
    configPath: 'STDIO or Streamable HTTP',
    instructionPath: 'agent-integration/generic/MCP-INSTRUCTIONS.md',
    primaryNote: 'Use the native Rust binary (`verprax serve --transport stdio`) or Node STDIO mirror (`npm run --silent mcp:stdio`).',
    buildStdio: () =>
      `# Native Rust binary (primary)\nverprax serve --transport stdio\n\n# Node.js STDIO mirror in this workspace\nnpm run --silent mcp:stdio`,
    buildHttp: (mcpUrl) =>
      `curl -s ${mcpUrl.replace(/\/mcp$/, '/.well-known/mcp.json')}`,
  },
];

interface ProbeStep {
  label: string;
  ok: boolean;
  httpStatus: number;
  latencyMs: number;
  detail: string;
}

interface WorkspaceContextSummary {
  slug: string;
  root_path: string;
  discovery_source: string;
  languages: string[];
  frameworks: string[];
  test_commands: string[];
  contract_files: string[];
}

interface LiveToolSummary {
  name: string;
  description: string;
  annotations?: { readOnlyHint?: boolean };
}

export default function App() {
  const [darkMode, setDarkMode] = useState(false);
  const [selectedHarness, setSelectedHarness] = useState<HarnessId>('claude-code');
  const [transportTab, setTransportTab] = useState<'stdio' | 'http'>('stdio');
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  const [workspaceCtx, setWorkspaceCtx] = useState<WorkspaceContextSummary | null>(null);
  const [serverInstructions, setServerInstructions] = useState<string>('');
  const [liveTools, setLiveTools] = useState<LiveToolSummary[]>([]);
  const [probeSteps, setProbeSteps] = useState<ProbeStep[]>([]);
  const [probing, setProbing] = useState(false);
  const [showInstructions, setShowInstructions] = useState(false);

  useEffect(() => {
    document.documentElement.classList.toggle('dark', darkMode);
  }, [darkMode]);

  const origin =
    typeof window !== 'undefined' ? window.location.origin : 'http://localhost:3000';
  const mcpUrl = `${origin}/mcp`;

  const runLiveConformanceProbe = async () => {
    setProbing(true);
    const steps: ProbeStep[] = [];
    let sessionId: string | null = null;
    let negotiatedVersion = '2025-06-18';

    const measure = async (
      label: string,
      fn: () => Promise<{ ok: boolean; httpStatus: number; detail: string }>,
    ) => {
      const start = performance.now();
      try {
        const res = await fn();
        steps.push({
          label,
          ok: res.ok,
          httpStatus: res.httpStatus,
          latencyMs: Math.max(1, Math.round(performance.now() - start)),
          detail: res.detail,
        });
      } catch (err) {
        steps.push({
          label,
          ok: false,
          httpStatus: 0,
          latencyMs: Math.max(1, Math.round(performance.now() - start)),
          detail: err instanceof Error ? err.message : 'Request error',
        });
      }
    };

    // 1. Initialize & check server-wide autonomous instructions
    await measure('initialize + server instructions', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream' },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 1,
          method: 'initialize',
          params: {
            protocolVersion: '2025-06-18',
            capabilities: {},
            clientInfo: { name: 'verprax-conformance-probe', version: '0.2.0' },
          },
        }),
      });
      sessionId = res.headers.get('mcp-session-id');
      const data = (await res.json()) as {
        result?: { protocolVersion?: string; instructions?: string; serverInfo?: { version?: string } };
      };
      if (data.result?.protocolVersion) negotiatedVersion = data.result.protocolVersion;
      if (data.result?.instructions) setServerInstructions(data.result.instructions);
      const ok = res.ok && Boolean(sessionId) && Boolean(data.result?.instructions);
      return {
        ok,
        httpStatus: res.status,
        detail: ok
          ? `v${data.result?.serverInfo?.version ?? '0.2.0'} · ${negotiatedVersion} · ${data.result?.instructions?.length ?? 0} chars instructions`
          : 'Missing session or instructions',
      };
    });

    const sessionHeaders: Record<string, string> = {
      'Content-Type': 'application/json',
      Accept: 'application/json, text/event-stream',
      'MCP-Protocol-Version': negotiatedVersion,
    };
    if (sessionId) sessionHeaders['Mcp-Session-Id'] = sessionId;

    // 2. notifications/initialized -> 202 empty
    await measure('notifications/initialized', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
      });
      const text = await res.text();
      return {
        ok: res.status === 202 && text.length === 0,
        httpStatus: res.status,
        detail: res.status === 202 ? 'HTTP 202 Accepted (empty body)' : `Got HTTP ${res.status}`,
      };
    });

    // 3. tools/list -> 32 autonomous tools
    await measure('tools/list (strict schemas)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'tools/list' }),
      });
      const data = (await res.json()) as {
        result?: {
          tools?: Array<LiveToolSummary & { inputSchema?: { additionalProperties?: boolean } }>;
        };
      };
      const tools = data.result?.tools ?? [];
      setLiveTools(tools);
      const strict = tools.filter((t) => t.inputSchema?.additionalProperties === false).length;
      return {
        ok: res.ok && tools.length === 32 && strict === 32,
        httpStatus: res.status,
        detail: `${tools.length} autonomous tools (${strict}/${tools.length} strict JSON Schemas)`,
      };
    });

    // 4. verprax_get_workspace_context (zero-input autonomous discovery)
    await measure('verprax_get_workspace_context (zero-input)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 3,
          method: 'tools/call',
          params: { name: 'verprax_get_workspace_context', arguments: {} },
        }),
      });
      const data = (await res.json()) as {
        result?: { structuredContent?: { workspace?: WorkspaceContextSummary } };
      };
      const ws = data.result?.structuredContent?.workspace;
      if (ws) setWorkspaceCtx(ws);
      return {
        ok: res.ok && Boolean(ws?.slug),
        httpStatus: res.status,
        detail: ws
          ? `Detected "${ws.slug}" via ${ws.discovery_source} (${ws.languages.join(', ')})`
          : 'Workspace detection failed',
      };
    });

    // 5. resources/list + prompts/list
    await measure('resources/list & prompts/list', async () => {
      const [rRes, pRes] = await Promise.all([
        fetch('/mcp', {
          method: 'POST',
          headers: sessionHeaders,
          body: JSON.stringify({ jsonrpc: '2.0', id: 4, method: 'resources/list' }),
        }),
        fetch('/mcp', {
          method: 'POST',
          headers: sessionHeaders,
          body: JSON.stringify({ jsonrpc: '2.0', id: 5, method: 'prompts/list' }),
        }),
      ]);
      const rData = (await rRes.json()) as { result?: { resources?: unknown[] } };
      const pData = (await pRes.json()) as { result?: { prompts?: unknown[] } };
      const rCount = rData.result?.resources?.length ?? 0;
      const pCount = pData.result?.prompts?.length ?? 0;
      return {
        ok: rRes.ok && pRes.ok && rCount >= 7 && pCount >= 7,
        httpStatus: rRes.status,
        detail: `${rCount} workspace resources · ${pCount} autonomous workflow prompts`,
      };
    });

    // 6. DELETE /mcp session teardown
    await measure('DELETE /mcp session teardown', async () => {
      const res = await fetch('/mcp', { method: 'DELETE', headers: sessionHeaders });
      return {
        ok: res.status === 204,
        httpStatus: res.status,
        detail: res.status === 204 ? 'HTTP 204 No Content · session revoked' : `Got HTTP ${res.status}`,
      };
    });

    setProbeSteps(steps);
    setProbing(false);
  };

  useEffect(() => {
    runLiveConformanceProbe();
  }, []);

  const currentAdapter =
    HARNESS_ADAPTERS.find((h) => h.id === selectedHarness) ?? HARNESS_ADAPTERS[0];
  const configText =
    transportTab === 'stdio'
      ? currentAdapter.buildStdio()
      : currentAdapter.buildHttp(mcpUrl);

  const handleCopy = async (key: string, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 1800);
    } catch {
      // ignore clipboard policy restriction
    }
  };

  const allPassed = probeSteps.length > 0 && probeSteps.every((s) => s.ok);

  return (
    <div className="min-h-screen bg-slate-50 dark:bg-[#0B0F17] text-slate-900 dark:text-slate-100">
      <header className="border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-[#111827]">
        <div className="max-w-5xl mx-auto px-4 sm:px-6 h-16 flex items-center justify-between gap-4">
          <div className="flex items-center gap-3 min-w-0">
            <svg viewBox="0 0 64 64" className="w-7 h-7 shrink-0" fill="none" aria-hidden="true">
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
            <div className="min-w-0">
              <h1 className="text-sm font-bold tracking-tight text-slate-900 dark:text-slate-50 truncate">
                {BRAND_METADATA.name} — Headless Autonomous MCP Server
              </h1>
              <p className="text-xs text-slate-500 dark:text-slate-400 truncate">
                One MCP. Any AI coding harness. Zero standalone dashboard or manual operation.
              </p>
            </div>
          </div>

          <button
            type="button"
            aria-label={darkMode ? 'Switch to light theme' : 'Switch to dark theme'}
            onClick={() => setDarkMode((d) => !d)}
            className="p-2 rounded-lg border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800 shrink-0"
          >
            {darkMode ? <Sun className="w-4 h-4" /> : <Moon className="w-4 h-4" />}
          </button>
        </div>
      </header>

      <main className="max-w-5xl mx-auto px-4 sm:px-6 py-8 space-y-8">
        {/* Headless Identity & Auto-Discovered Workspace */}
        <section className="space-y-4">
          <div className="flex flex-col sm:flex-row sm:items-end justify-between gap-4">
            <div className="space-y-1.5 max-w-2xl">
              <h2 className="text-xl font-semibold tracking-tight text-slate-900 dark:text-slate-50">
                Attach Once. Operated Autonomously by Your AI Harness.
              </h2>
              <p className="text-sm text-slate-600 dark:text-slate-400">
                Verprax is a headless, local-first Rust MCP server (with local SQLite storage and zero external daemons). Connect it once to Claude Code, Codex, Cursor, Windsurf, Gemini CLI, or VS Code Copilot—your AI automatically discovers the active workspace, investigates failures, plans verifications, and records real test evidence.
              </p>
            </div>
            <button
              type="button"
              onClick={runLiveConformanceProbe}
              disabled={probing}
              className="inline-flex items-center gap-1.5 px-4 py-2 text-xs font-medium rounded-lg bg-blue-700 hover:bg-blue-800 disabled:opacity-60 text-white shrink-0 self-start sm:self-auto"
            >
              <Play className="w-3.5 h-3.5" aria-hidden="true" />
              <span>{probing ? 'Probing MCP…' : 'Re-run MCP Conformance Probe'}</span>
            </button>
          </div>

          {/* Live Auto-Discovered Workspace Strip */}
          {workspaceCtx && (
            <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
              <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-4 space-y-1">
                <div className="text-[11px] font-medium text-slate-500 dark:text-slate-400">
                  Auto-Detected Active Workspace
                </div>
                <div className="text-sm font-semibold font-mono text-slate-900 dark:text-slate-50 truncate">
                  {workspaceCtx.slug}
                </div>
                <div className="text-[11px] font-mono text-slate-500 dark:text-slate-400 truncate">
                  via {workspaceCtx.discovery_source}
                </div>
              </div>

              <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-4 space-y-1">
                <div className="text-[11px] font-medium text-slate-500 dark:text-slate-400">
                  Detected Stack & Test Commands
                </div>
                <div className="text-xs font-mono text-slate-900 dark:text-slate-100 truncate">
                  {workspaceCtx.languages.join(' · ') || 'Generic'}
                </div>
                <div className="text-[11px] font-mono text-slate-500 dark:text-slate-400 truncate">
                  {workspaceCtx.test_commands.join(' | ') || 'No test scripts indexed yet'}
                </div>
              </div>

              <div className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl p-4 space-y-1">
                <div className="text-[11px] font-medium text-slate-500 dark:text-slate-400">
                  Headless Transports
                </div>
                <div className="text-xs font-mono text-slate-900 dark:text-slate-100 truncate">
                  STDIO: verprax serve --transport stdio
                </div>
                <div className="text-[11px] font-mono text-slate-500 dark:text-slate-400 truncate">
                  HTTP: {mcpUrl}
                </div>
              </div>
            </div>
          )}
        </section>

        {/* One-Time Harness Registration */}
        <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden">
          <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
            <div>
              <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                One-Time AI Harness Integration
              </h3>
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Host-managed STDIO is the primary local transport; Streamable HTTP is available for remote or shared sessions.
              </p>
            </div>
            <div className="inline-flex rounded-lg border border-slate-200 dark:border-slate-700 p-0.5 text-xs self-start sm:self-auto">
              <button
                type="button"
                onClick={() => setTransportTab('stdio')}
                className={`px-3 py-1 rounded-md font-medium transition-colors ${
                  transportTab === 'stdio'
                    ? 'bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900'
                    : 'text-slate-600 dark:text-slate-400'
                }`}
              >
                STDIO (Primary Local)
              </button>
              <button
                type="button"
                onClick={() => setTransportTab('http')}
                className={`px-3 py-1 rounded-md font-medium transition-colors ${
                  transportTab === 'http'
                    ? 'bg-slate-900 dark:bg-slate-100 text-white dark:text-slate-900'
                    : 'text-slate-600 dark:text-slate-400'
                }`}
              >
                Streamable HTTP
              </button>
            </div>
          </div>

          <div
            role="tablist"
            aria-label="Supported AI Coding Harnesses"
            className="px-5 pt-2 border-b border-slate-200 dark:border-slate-800 flex items-center gap-1 overflow-x-auto"
          >
            {HARNESS_ADAPTERS.map((h) => {
              const active = h.id === selectedHarness;
              return (
                <button
                  key={h.id}
                  role="tab"
                  aria-selected={active}
                  type="button"
                  onClick={() => setSelectedHarness(h.id)}
                  className={`px-3 py-2 text-xs font-medium whitespace-nowrap shrink-0 border-b-2 transition-colors ${
                    active
                      ? 'border-blue-700 dark:border-blue-400 text-slate-900 dark:text-slate-50'
                      : 'border-transparent text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200'
                  }`}
                >
                  {h.name}
                </button>
              );
            })}
          </div>

          <div className="p-5 space-y-4">
            <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-2 text-xs">
              <p className="text-slate-600 dark:text-slate-300">{currentAdapter.primaryNote}</p>
              <span className="font-mono text-[11px] text-slate-500 dark:text-slate-400 shrink-0">
                Config: {currentAdapter.configPath}
              </span>
            </div>

            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <span className="inline-flex items-center gap-1.5 text-xs font-medium text-slate-700 dark:text-slate-300">
                  <Terminal className="w-3.5 h-3.5 text-blue-700 dark:text-blue-400" aria-hidden="true" />
                  <span>{transportTab === 'stdio' ? 'Host-Managed STDIO Configuration' : 'Remote Streamable HTTP Configuration'}</span>
                </span>
                <button
                  type="button"
                  onClick={() => handleCopy('cfg', configText)}
                  className="inline-flex items-center gap-1.5 px-2.5 py-1 text-xs font-medium rounded-md border border-slate-200 dark:border-slate-700 text-slate-700 dark:text-slate-200 hover:bg-slate-50 dark:hover:bg-slate-800"
                >
                  {copiedKey === 'cfg' ? <Check className="w-3.5 h-3.5 text-emerald-600" /> : <Copy className="w-3.5 h-3.5" />}
                  <span>{copiedKey === 'cfg' ? 'Copied' : 'Copy'}</span>
                </button>
              </div>
              <pre className="p-4 rounded-lg bg-slate-950 text-slate-100 text-xs font-mono overflow-x-auto leading-relaxed">
                <code>{configText}</code>
              </pre>
            </div>

            <div className="text-xs text-slate-500 dark:text-slate-400 flex flex-wrap items-center justify-between gap-2 pt-1 border-t border-slate-100 dark:border-slate-800">
              <span>
                Host instruction adapter: <code className="font-mono text-slate-700 dark:text-slate-300">{currentAdapter.instructionPath}</code>
              </span>
              <span className="font-mono text-[11px]">
                CLI installer: verprax install --harness {currentAdapter.id} --dry-run
              </span>
            </div>
          </div>
        </section>

        {/* Live MCP Conformance Probe & Autonomous Server Instructions */}
        <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden">
          <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800 flex flex-wrap items-center justify-between gap-3">
            <div className="flex items-center gap-2">
              {allPassed ? (
                <CheckCircle2 className="w-4 h-4 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
              ) : (
                <XCircle className="w-4 h-4 text-amber-600 dark:text-amber-400" aria-hidden="true" />
              )}
              <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                Live Headless MCP Protocol Conformance ({probeSteps.filter((s) => s.ok).length}/{probeSteps.length} passed)
              </h3>
            </div>
            <button
              type="button"
              onClick={() => setShowInstructions((v) => !v)}
              className="text-xs font-medium text-blue-700 dark:text-blue-400 hover:underline"
            >
              {showInstructions ? 'Hide Server Instructions' : 'Inspect Server Instructions Sent on Initialize'}
            </button>
          </div>

          {showInstructions && serverInstructions && (
            <div className="p-5 border-b border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/40">
              <pre className="text-xs font-mono text-slate-800 dark:text-slate-200 whitespace-pre-wrap leading-relaxed">
                {serverInstructions}
              </pre>
            </div>
          )}

          <div className="overflow-x-auto">
            <table className="w-full text-left text-xs">
              <thead>
                <tr className="border-b border-slate-200 dark:border-slate-800 text-[11px] uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  <th className="py-2.5 px-5 font-medium">Protocol Step</th>
                  <th className="py-2.5 px-4 font-medium">HTTP</th>
                  <th className="py-2.5 px-4 font-medium">Latency</th>
                  <th className="py-2.5 px-5 font-medium">Live Verification</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80">
                {probeSteps.map((s) => (
                  <tr key={s.label}>
                    <td className="py-2.5 px-5 font-mono text-[11px] font-medium text-slate-900 dark:text-slate-100 whitespace-nowrap">
                      {s.label}
                    </td>
                    <td className="py-2.5 px-4 font-mono text-[11px] whitespace-nowrap">
                      <span className={s.ok ? 'text-emerald-700 dark:text-emerald-400' : 'text-red-600 dark:text-red-400'}>
                        {s.httpStatus || 'ERR'}
                      </span>
                    </td>
                    <td className="py-2.5 px-4 font-mono text-[11px] text-slate-500 whitespace-nowrap">
                      {s.latencyMs} ms
                    </td>
                    <td className="py-2.5 px-5 text-slate-600 dark:text-slate-300">
                      {s.detail}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>

        {/* Compact Autonomous Tool Surface Reference */}
        {liveTools.length > 0 && (
          <section className="bg-white dark:bg-[#111827] border border-slate-200 dark:border-slate-800 rounded-xl overflow-hidden">
            <div className="px-5 py-4 border-b border-slate-200 dark:border-slate-800">
              <h3 className="text-sm font-semibold text-slate-900 dark:text-slate-100">
                Autonomous MCP Tool Surface ({liveTools.length} tools)
              </h3>
              <p className="text-xs text-slate-500 dark:text-slate-400">
                Operated directly by connected AI coding harnesses with automatic workspace resolution and strict JSON Schemas.
              </p>
            </div>
            <div className="overflow-x-auto max-h-[380px] overflow-y-auto">
              <table className="w-full text-left text-xs">
                <thead className="sticky top-0 bg-white dark:bg-[#111827] border-b border-slate-200 dark:border-slate-800 text-[11px] uppercase tracking-wider text-slate-500 dark:text-slate-400">
                  <tr>
                    <th className="py-2.5 px-5 font-medium">Tool</th>
                    <th className="py-2.5 px-3 font-medium">Mode</th>
                    <th className="py-2.5 px-5 font-medium">Autonomous Purpose</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-slate-100 dark:divide-slate-800/80">
                  {liveTools.map((t) => {
                    const ro = t.annotations?.readOnlyHint !== false;
                    return (
                      <tr key={t.name}>
                        <td className="py-2 px-5 font-mono text-[11px] font-medium text-slate-900 dark:text-slate-100 whitespace-nowrap">
                          {t.name}
                        </td>
                        <td className="py-2 px-3 font-mono text-[11px] whitespace-nowrap">
                          <span className={ro ? 'text-slate-500 dark:text-slate-400' : 'text-amber-700 dark:text-amber-400'}>
                            {ro ? 'readOnly' : 'guarded'}
                          </span>
                        </td>
                        <td className="py-2 px-5 text-slate-600 dark:text-slate-300">
                          {t.description}
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </section>
        )}
      </main>
    </div>
  );
}
