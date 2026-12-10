import type {
  ApiTokenRecord,
  AuditEntry,
  AuthStatus,
  EnvironmentKind,
  EnvironmentRecord,
  ExecutionRun,
  Project,
  RealityContractRecord,
  RedactionPolicy,
  ScenarioCategory,
  ScenarioRecord,
  WorkspaceSnapshot,
} from '../engine/types';

export interface HttpExecutionResponse {
  run: ExecutionRun;
  httpStatus?: number;
  responsePreview?: string;
  assertionFailures?: string[];
}

export interface OtlpIngestResponse {
  accepted: number;
  deduplicated: number;
  redactedFields: number;
  errors: string[];
}

export class ApiError extends Error {
  status: number;
  code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

export class VerpraxApiClient {
  private token: string | null = null;

  setToken(token: string | null) {
    this.token = token;
  }

  getToken(): string | null {
    return this.token;
  }

  private async request<T>(path: string, init: RequestInit = {}): Promise<T> {
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
      ...(init.headers as Record<string, string> | undefined),
    };
    if (this.token) {
      headers.Authorization = `Bearer ${this.token}`;
    }

    const res = await fetch(path, { ...init, headers });
    const text = await res.text();
    let parsed: Record<string, unknown> = {};
    try {
      parsed = text ? (JSON.parse(text) as Record<string, unknown>) : {};
    } catch {
      parsed = { message: text };
    }

    if (!res.ok) {
      const code = String(parsed.error ?? `http_${res.status}`);
      const msg = String(
        parsed.message ??
          (Array.isArray(parsed.errors) ? parsed.errors.join('; ') : `Request failed (${res.status})`),
      );
      throw new ApiError(res.status, code, msg);
    }

    return parsed as unknown as T;
  }

  getAuthStatus(): Promise<AuthStatus> {
    return this.request<AuthStatus>('/api/v1/auth/status');
  }

  claimWorkspace(email: string, password: string): Promise<{ token: string; actor: string }> {
    return this.request('/api/v1/auth/claim', {
      method: 'POST',
      body: JSON.stringify({ email, password }),
    });
  }

  login(password: string): Promise<{ token: string; actor: string }> {
    return this.request('/api/v1/auth/login', {
      method: 'POST',
      body: JSON.stringify({ password }),
    });
  }

  listProjects(): Promise<{ projects: Project[]; environments: EnvironmentRecord[] }> {
    return this.request('/api/v1/projects');
  }

  createProject(input: {
    name: string;
    slug: string;
    repositoryUrl: string;
    languages: string[];
    retentionDays: number;
    allowedReplayHosts: string[];
  }): Promise<{ project: Project; environments: EnvironmentRecord[] }> {
    return this.request('/api/v1/projects', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }

  updateAllowedHosts(projectId: string, allowedReplayHosts: string[]): Promise<{ project: Project }> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/allowlist`, {
      method: 'PATCH',
      body: JSON.stringify({ allowedReplayHosts }),
    });
  }

  deleteProject(projectId: string): Promise<{ deleted: boolean }> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}`, {
      method: 'DELETE',
    });
  }

  addEnvironment(
    projectId: string,
    name: string,
    kind: EnvironmentKind,
  ): Promise<{ environment: EnvironmentRecord }> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/environments`, {
      method: 'POST',
      body: JSON.stringify({ name, kind }),
    });
  }

  exportProject(projectId: string): Promise<Record<string, unknown>> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/export`);
  }

  getWorkspace(projectId: string): Promise<WorkspaceSnapshot> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/workspace`);
  }

  ingestOtlpPayload(
    projectId: string,
    environmentId: string,
    payload: Record<string, unknown>,
  ): Promise<OtlpIngestResponse> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/ingest/otlp`, {
      method: 'POST',
      body: JSON.stringify({ ...payload, environmentId }),
    });
  }

  toggleConfirmWorkflow(projectId: string, workflowId: string): Promise<{ confirmed: boolean }> {
    return this.request(
      `/api/v1/projects/${encodeURIComponent(projectId)}/workflows/${encodeURIComponent(workflowId)}/confirm`,
      { method: 'POST' },
    );
  }

  saveContract(
    projectId: string,
    rawYaml: string,
    id?: string,
  ): Promise<{ contract: RealityContractRecord }> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/contracts`, {
      method: 'POST',
      body: JSON.stringify({ id, rawYaml }),
    });
  }

  createScenario(
    projectId: string,
    input: {
      title: string;
      category: ScenarioCategory;
      sourceWorkflow?: string;
      targetEnvironmentId: string;
      riskLevel?: 'low' | 'medium' | 'high';
      httpMethod: string;
      targetUrl: string;
      requestBody?: string;
      expectedStatus: number;
      maxLatencyMs: number;
      expectedBodySubstring?: string;
      prohibitedBodySubstring?: string;
    },
  ): Promise<{ scenario: ScenarioRecord }> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/scenarios`, {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }

  proposeScenarios(
    projectId: string,
    workflowId: string,
    baseUrl?: string,
  ): Promise<{ scenarios: ScenarioRecord[] }> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/scenarios/propose`, {
      method: 'POST',
      body: JSON.stringify({ workflowId, baseUrl }),
    });
  }

  approveScenario(projectId: string, scenarioId: string): Promise<{ approved: boolean }> {
    return this.request(
      `/api/v1/projects/${encodeURIComponent(projectId)}/scenarios/${encodeURIComponent(scenarioId)}/approve`,
      { method: 'POST' },
    );
  }

  runScenario(projectId: string, scenarioId: string): Promise<HttpExecutionResponse> {
    return this.request(
      `/api/v1/projects/${encodeURIComponent(projectId)}/scenarios/${encodeURIComponent(scenarioId)}/run`,
      { method: 'POST' },
    );
  }

  executeReplay(
    projectId: string,
    input: {
      sourceTraceId: string;
      targetEnvironmentId: string;
      method: string;
      targetUrl: string;
    },
  ): Promise<HttpExecutionResponse> {
    return this.request(`/api/v1/projects/${encodeURIComponent(projectId)}/replay`, {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }

  listTokens(): Promise<{ tokens: ApiTokenRecord[] }> {
    return this.request('/api/v1/tokens');
  }

  createToken(input: {
    name: string;
    scopes: string[];
    projectId?: string | null;
  }): Promise<{ token: ApiTokenRecord; rawToken: string }> {
    return this.request('/api/v1/tokens', {
      method: 'POST',
      body: JSON.stringify(input),
    });
  }

  revokeToken(tokenId: string): Promise<{ revoked: boolean }> {
    return this.request(`/api/v1/tokens/${encodeURIComponent(tokenId)}`, {
      method: 'DELETE',
    });
  }

  updateRedactionPolicy(policy: RedactionPolicy): Promise<{ redactionPolicy: RedactionPolicy }> {
    return this.request('/api/v1/policies/redaction', {
      method: 'PUT',
      body: JSON.stringify(policy),
    });
  }

  listAuditLogs(): Promise<{ auditLogs: AuditEntry[] }> {
    return this.request('/api/v1/audit');
  }

  invokeMcpRpc(body: {
    jsonrpc: '2.0';
    id: string | number;
    method: string;
    params?: Record<string, unknown>;
  }): Promise<Record<string, unknown>> {
    return this.request('/mcp', {
      method: 'POST',
      body: JSON.stringify(body),
    });
  }

  async getMcpDiscovery(): Promise<Record<string, unknown>> {
    const res = await fetch('/.well-known/mcp.json');
    if (!res.ok) {
      throw new ApiError(res.status, 'discovery_failed', `Discovery failed (${res.status})`);
    }
    return (await res.json()) as Record<string, unknown>;
  }

  async runMcpHandshake(): Promise<McpHandshakeReport> {
    const steps: McpHandshakeStep[] = [];
    const authHeader: Record<string, string> = this.token
      ? { Authorization: `Bearer ${this.token}` }
      : {};

    let sessionId: string | null = null;
    let negotiatedVersion = '2025-06-18';
    let toolCount = 0;
    let templateCount = 0;
    let promptCount = 0;

    const runStep = async (
      name: string,
      method: string,
      fn: () => Promise<{ ok: boolean; httpStatus: number; detail: string }>,
    ) => {
      const start = performance.now();
      try {
        const res = await fn();
        steps.push({
          name,
          method,
          ok: res.ok,
          httpStatus: res.httpStatus,
          latencyMs: Math.max(1, Math.round(performance.now() - start)),
          detail: res.detail,
        });
      } catch (err) {
        steps.push({
          name,
          method,
          ok: false,
          httpStatus: 0,
          latencyMs: Math.max(1, Math.round(performance.now() - start)),
          detail: err instanceof Error ? err.message : 'Network error',
        });
      }
    };

    // 1. initialize
    await runStep('Protocol Handshake', 'POST /mcp (initialize)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: {
          'Content-Type': 'application/json',
          Accept: 'application/json, text/event-stream',
          ...authHeader,
        },
        body: JSON.stringify({
          jsonrpc: '2.0',
          id: 1,
          method: 'initialize',
          params: {
            protocolVersion: '2025-06-18',
            capabilities: {},
            clientInfo: { name: 'verprax-harness-check', version: '1.0.0' },
          },
        }),
      });
      sessionId = res.headers.get('mcp-session-id');
      const data = (await res.json()) as {
        result?: { protocolVersion?: string; serverInfo?: { name?: string; version?: string } };
        error?: { message?: string };
      };
      if (data.result?.protocolVersion) {
        negotiatedVersion = data.result.protocolVersion;
      }
      const ok = res.ok && Boolean(sessionId) && Boolean(data.result?.protocolVersion);
      return {
        ok,
        httpStatus: res.status,
        detail: ok
          ? `Negotiated ${negotiatedVersion} · session ${sessionId?.slice(0, 14)}…`
          : data.error?.message ?? 'Missing session or protocol version',
      };
    });

    const sessionHeaders: Record<string, string> = {
      'Content-Type': 'application/json',
      Accept: 'application/json, text/event-stream',
      'MCP-Protocol-Version': negotiatedVersion,
      ...authHeader,
    };
    if (sessionId) {
      sessionHeaders['Mcp-Session-Id'] = sessionId;
    }

    // 2. notifications/initialized -> must return 202 Accepted with empty body
    await runStep('Client Initialized Notification', 'POST /mcp (notifications/initialized)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', method: 'notifications/initialized' }),
      });
      const text = await res.text();
      const ok = res.status === 202 && text.length === 0;
      return {
        ok,
        httpStatus: res.status,
        detail: ok ? 'HTTP 202 Accepted (empty body per Streamable HTTP spec)' : `Unexpected status ${res.status}`,
      };
    });

    // 3. ping
    await runStep('Liveness Ping', 'POST /mcp (ping)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'ping' }),
      });
      const data = (await res.json()) as { result?: Record<string, unknown>; error?: { message?: string } };
      const ok = res.ok && Boolean(data.result) && !data.error;
      return {
        ok,
        httpStatus: res.status,
        detail: ok ? 'Pong received with active Mcp-Session-Id' : data.error?.message ?? 'Ping failed',
      };
    });

    // 4. tools/list
    await runStep('Tool Schema & Annotations', 'POST /mcp (tools/list)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 3, method: 'tools/list' }),
      });
      const data = (await res.json()) as {
        result?: {
          tools?: Array<{
            name: string;
            inputSchema?: { additionalProperties?: boolean };
            annotations?: { readOnlyHint?: boolean };
          }>;
        };
      };
      const tools = data.result?.tools ?? [];
      toolCount = tools.length;
      const strictCount = tools.filter(
        (t) => t.inputSchema?.additionalProperties === false && t.annotations !== undefined,
      ).length;
      const ok = res.ok && toolCount > 0 && strictCount === toolCount;
      return {
        ok,
        httpStatus: res.status,
        detail: `${toolCount} tools exposed (${strictCount}/${toolCount} strict schemas + annotations)`,
      };
    });

    // 5. resources/templates/list
    await runStep('Resource Templates', 'POST /mcp (resources/templates/list)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 4, method: 'resources/templates/list' }),
      });
      const data = (await res.json()) as {
        result?: { resourceTemplates?: Array<{ uriTemplate: string }> };
      };
      templateCount = data.result?.resourceTemplates?.length ?? 0;
      const ok = res.ok && templateCount > 0;
      return {
        ok,
        httpStatus: res.status,
        detail: `${templateCount} verprax:// URI templates ready`,
      };
    });

    // 6. prompts/list
    await runStep('Workflow Prompts', 'POST /mcp (prompts/list)', async () => {
      const res = await fetch('/mcp', {
        method: 'POST',
        headers: sessionHeaders,
        body: JSON.stringify({ jsonrpc: '2.0', id: 5, method: 'prompts/list' }),
      });
      const data = (await res.json()) as { result?: { prompts?: Array<{ name: string }> } };
      promptCount = data.result?.prompts?.length ?? 0;
      const ok = res.ok && promptCount > 0;
      return {
        ok,
        httpStatus: res.status,
        detail: `${promptCount} structured investigation prompts available`,
      };
    });

    // 7. DELETE /mcp session teardown
    await runStep('Session Teardown', 'DELETE /mcp', async () => {
      const res = await fetch('/mcp', {
        method: 'DELETE',
        headers: sessionHeaders,
      });
      const ok = res.status === 204;
      return {
        ok,
        httpStatus: res.status,
        detail: ok ? 'HTTP 204 No Content · session cleanly revoked' : `Unexpected status ${res.status}`,
      };
    });

    return {
      passed: steps.every((s) => s.ok),
      protocolVersion: negotiatedVersion,
      toolCount,
      templateCount,
      promptCount,
      checkedAt: new Date().toISOString(),
      steps,
    };
  }
}

export interface McpHandshakeStep {
  name: string;
  method: string;
  ok: boolean;
  httpStatus: number;
  latencyMs: number;
  detail: string;
}

export interface McpHandshakeReport {
  passed: boolean;
  protocolVersion: string;
  toolCount: number;
  templateCount: number;
  promptCount: number;
  checkedAt: string;
  steps: McpHandshakeStep[];
}

export const apiClient = new VerpraxApiClient();
