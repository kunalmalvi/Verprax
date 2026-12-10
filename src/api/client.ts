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
}

export const apiClient = new VerpraxApiClient();
