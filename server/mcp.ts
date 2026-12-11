import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import type { AuthenticatedPrincipal } from './auth';
import type { EvidenceClassName, StoredProject, VerpraxDatabase } from './db';
import {
  findRelevantWorkspaceFiles,
  profileWorkspace,
  readSafeWorkspaceFile,
  type WorkspaceProfile,
} from './workspace';
import {
  computeChangeRisk,
  evaluateCompletionCoverage,
  findReverseImporters,
  inferTargetedTestCommands,
  rankRootCauseHypotheses,
  scoreTokenMatch,
  searchWorkspaceSymbolsAndContent,
  smartTokenize,
  summarizeToolPayload,
  validateToolArguments,
  verifyWorkspaceArtifacts,
  wrapUntrustedEvidence,
  type ToolSchemaProperty,
} from './intelligence';
import {
  assessCodeChangeImpact,
  buildBehaviourGraphFromEvents,
  compareBehaviourRuns,
  discoverWorkflowsFromEvents,
  proposeDeterministicScenariosForWorkflow,
  redactEventAttributes,
  validateRealityContractYaml,
} from '../src/engine/verpraxEngine';

export const SUPPORTED_MCP_PROTOCOL_VERSIONS = [
  '2025-06-18',
  '2025-03-26',
  '2024-11-05',
] as const;

export const DEFAULT_MCP_PROTOCOL_VERSION = '2025-03-26';

export interface JsonRpcMessage {
  jsonrpc?: string;
  id?: string | number | null;
  method?: string;
  params?: Record<string, unknown>;
}

export interface McpSession {
  id: string;
  actor: string;
  projectScope: string | null;
  protocolVersion: string;
  workspaceRoots: string[];
  createdAt: string;
  lastSeenAt: string;
}

export class McpSessionStore {
  private sessions = new Map<string, McpSession>();

  create(
    principal: AuthenticatedPrincipal,
    protocolVersion: string,
    workspaceRoots: string[] = [],
  ): McpSession {
    const now = new Date().toISOString();
    const session: McpSession = {
      id: `vpxs_${crypto.randomBytes(16).toString('hex')}`,
      actor: principal.actor,
      projectScope: principal.projectScope,
      protocolVersion,
      workspaceRoots,
      createdAt: now,
      lastSeenAt: now,
    };
    this.sessions.set(session.id, session);
    return session;
  }

  getOwned(sessionId: string, principal: AuthenticatedPrincipal): McpSession | null {
    const existing = this.sessions.get(sessionId);
    if (!existing) return null;
    if (existing.actor !== principal.actor || existing.projectScope !== principal.projectScope) {
      return null;
    }
    existing.lastSeenAt = new Date().toISOString();
    return existing;
  }

  deleteOwned(sessionId: string, principal: AuthenticatedPrincipal): boolean {
    const owned = this.getOwned(sessionId, principal);
    if (!owned) return false;
    return this.sessions.delete(sessionId);
  }
}

export interface McpHttpResult {
  httpStatus: number;
  body: Record<string, unknown> | Array<Record<string, unknown>> | null;
  sessionId?: string;
  protocolVersion?: string;
}

function loadCanonicalServerInstructions(): string {
  try {
    const p = path.resolve(process.cwd(), 'agent-integration/shared/server-instructions.md');
    if (fs.existsSync(p)) {
      return fs.readFileSync(p, 'utf8').trim();
    }
  } catch {
    // fallback below
  }
  return 'Verprax Universal Autonomous Runtime Behaviour Intelligence MCP Server. Automatically resolves the active workspace. Query verprax_get_workspace_context on non-trivial tasks, verprax_investigate_failure when debugging, verprax_analyze_change and verprax_get_verification_plan after edits, execute real tests via your harness tools, submit outcomes via verprax_record_verification_result, and check verprax_get_completion_evidence before finishing.';
}

export const CANONICAL_SERVER_INSTRUCTIONS = loadCanonicalServerInstructions();

interface AutonomousToolSpec {
  name: string;
  description: string;
  readOnly: boolean;
  properties: Record<string, Record<string, unknown>>;
  required?: string[];
}

const OPT_QUERY = { type: 'string', description: 'Optional natural-language query, file, symbol, or workflow name.' };
const OPT_LIMIT = { type: 'integer', minimum: 1, maximum: 50, description: 'Maximum bounded items (1-50).' };
const OPT_SCOPE = { type: 'string', description: 'Optional project slug override (defaults automatically to active workspace).' };
const OPT_ENV = { type: 'string', description: 'Optional environment name filter (defaults automatically).' };

export const AUTONOMOUS_TOOL_SPECS: AutonomousToolSpec[] = [
  // A. Automatic context
  {
    name: 'verprax_get_workspace_context',
    description: 'Automatically identify the active workspace and return repository structure, languages, frameworks, git state, test commands, and Reality Contracts.',
    readOnly: true,
    properties: { scope: OPT_SCOPE },
  },
  {
    name: 'verprax_get_project_intelligence',
    description: 'Return a concise behavioural understanding of the active project combining observed traces, contracts, memory, and coverage limitations.',
    readOnly: true,
    properties: { query: OPT_QUERY, scope: OPT_SCOPE, limit: OPT_LIMIT },
  },
  {
    name: 'verprax_get_relevant_context',
    description: 'Retrieve workflows, contracts, historical failures, and matching non-secret files relevant to a feature, file, symbol, or task.',
    readOnly: true,
    properties: { query: OPT_QUERY, file_path: { type: 'string', description: 'Optional workspace-relative file path.' }, scope: OPT_SCOPE, limit: OPT_LIMIT },
  },

  // B. Behaviour discovery
  {
    name: 'verprax_discover_behaviour',
    description: 'Discover or refresh observed workflows, service topology, and workspace contracts with explicit evidence provenance.',
    readOnly: true,
    properties: { scope: OPT_SCOPE, environment: OPT_ENV, limit: OPT_LIMIT },
  },
  {
    name: 'verprax_get_workflow',
    description: 'Return detailed steps, services, error rate, and sample trace refs for an observed or declared workflow.',
    readOnly: true,
    properties: { workflow: { type: 'string', description: 'Workflow name or ID substring.' }, scope: OPT_SCOPE },
  },
  {
    name: 'verprax_get_system_dependencies',
    description: 'Identify observed and declared service/operation dependencies in the active workspace.',
    readOnly: true,
    properties: { service: { type: 'string', description: 'Optional service name filter.' }, scope: OPT_SCOPE },
  },
  {
    name: 'verprax_search_behaviour_memory',
    description: 'Search persistent local behavioural memory (past workflows, failure patterns, edge cases, regressions).',
    readOnly: true,
    properties: { query: OPT_QUERY, scope: OPT_SCOPE, limit: OPT_LIMIT },
  },

  // C. Runtime evidence
  {
    name: 'verprax_search_runtime_evidence',
    description: 'Search redacted runtime traces, spans, and recorded harness verification executions (bounded max 50).',
    readOnly: true,
    properties: { query: OPT_QUERY, status: { type: 'string', description: 'Optional status filter (success, error, failed, passed).' }, environment: OPT_ENV, scope: OPT_SCOPE, limit: OPT_LIMIT },
  },
  {
    name: 'verprax_get_trace_details',
    description: 'Retrieve full redacted nested span timeline for a specific trace ID.',
    readOnly: true,
    properties: { trace_id: { type: 'string', description: 'Observed trace ID.' }, scope: OPT_SCOPE },
    required: ['trace_id'],
  },
  {
    name: 'verprax_find_related_failures',
    description: 'Find historical runtime errors and failed harness verifications related to a query, service, or file.',
    readOnly: true,
    properties: { query: OPT_QUERY, scope: OPT_SCOPE, limit: OPT_LIMIT },
  },
  {
    name: 'verprax_get_instrumentation_status',
    description: 'Check whether runtime telemetry, local contracts, and test evidence are available for the active workspace.',
    readOnly: true,
    properties: { scope: OPT_SCOPE },
  },

  // D. Code changes
  {
    name: 'verprax_analyze_change',
    description: 'Analyze active git changes (or supplied files/services) against observed workflows, contracts, and historical failures.',
    readOnly: true,
    properties: {
      change_ref: { type: 'string', description: 'Optional branch, commit, or PR reference (defaults to active git branch).' },
      changed_files: { type: 'array', items: { type: 'string' }, description: 'Optional list of modified files or services (auto-detected via git when omitted).' },
      scope: OPT_SCOPE,
    },
  },
  {
    name: 'verprax_get_affected_behaviours',
    description: 'Identify workflows, Reality Contracts, and dependencies potentially affected by active or proposed modifications.',
    readOnly: true,
    properties: {
      changed_files: { type: 'array', items: { type: 'string' }, description: 'Optional modified files or service names.' },
      scope: OPT_SCOPE,
    },
  },
  {
    name: 'verprax_get_verification_plan',
    description: 'Generate a targeted verification plan with native harness test commands, regression scenarios, and unverified contracts.',
    readOnly: true,
    properties: { query: OPT_QUERY, scope: OPT_SCOPE },
  },
  {
    name: 'verprax_find_regression_scenarios',
    description: 'Retrieve deterministic and historical regression scenarios relevant to the active workspace changes.',
    readOnly: true,
    properties: { query: OPT_QUERY, scope: OPT_SCOPE, limit: OPT_LIMIT },
  },

  // E. Contracts
  {
    name: 'verprax_list_behaviour_contracts',
    description: 'List Reality Contracts (verprax.reality.yaml) discovered in the workspace or stored locally with schema vs runtime status.',
    readOnly: true,
    properties: { scope: OPT_SCOPE },
  },
  {
    name: 'verprax_get_behaviour_contract',
    description: 'Read a specific Reality Contract YAML document and its verification history.',
    readOnly: true,
    properties: { contract: { type: 'string', description: 'Contract ID, key, or filename.' }, scope: OPT_SCOPE },
  },
  {
    name: 'verprax_validate_behaviour_contract',
    description: 'Validate a verprax.reality.yaml document (schema + semantics). Never marks unexecuted contracts as runtime-verified.',
    readOnly: true,
    properties: { raw_yaml: { type: 'string', description: 'Raw YAML document to validate.' } },
    required: ['raw_yaml'],
  },
  {
    name: 'verprax_propose_behaviour_contract',
    description: 'Draft a candidate Reality Contract YAML from active workspace intelligence (requires approval before becoming authoritative).',
    readOnly: true,
    properties: { workflow: { type: 'string', description: 'Optional workflow or feature name.' }, scope: OPT_SCOPE },
  },

  // F. Scenarios
  {
    name: 'verprax_propose_scenarios',
    description: 'Propose deterministic normal, boundary, invalid-input, timeout, and recovery scenarios from observed workflows or workspace context.',
    readOnly: true,
    properties: { query: OPT_QUERY, scope: OPT_SCOPE },
  },
  {
    name: 'verprax_get_scenario_details',
    description: 'Return steps, assertions, prohibited side effects, and approval state for a scenario.',
    readOnly: true,
    properties: { scenario_id: { type: 'string', description: 'Scenario ID.' }, scope: OPT_SCOPE },
  },
  {
    name: 'verprax_validate_scenario',
    description: 'Validate a scenario definition against production read-only locks and project SSRF host allowlists.',
    readOnly: true,
    properties: {
      target_url: { type: 'string', description: 'Target HTTP URL to validate.' },
      environment: OPT_ENV,
      scope: OPT_SCOPE,
    },
    required: ['target_url'],
  },
  {
    name: 'verprax_prepare_scenario_execution',
    description: 'Prepare structured, harness-executable verification steps, preconditions, and safety restrictions for a non-production scenario without executing mutating requests or trusting AI approval flags.',
    readOnly: true,
    properties: {
      scenario_id: { type: 'string', description: 'Scenario ID to prepare (optional; selects first stored scenario or synthesizes local verification steps).' },
      environment: OPT_ENV,
      scope: OPT_SCOPE,
    },
  },
  {
    name: 'verprax_get_scenario_result',
    description: 'Retrieve execution outcomes and redacted evidence refs for recent scenario runs.',
    readOnly: true,
    properties: { scenario_id: { type: 'string', description: 'Optional scenario ID filter.' }, scope: OPT_SCOPE, limit: OPT_LIMIT },
  },

  // G. Failure investigation
  {
    name: 'verprax_investigate_failure',
    description: 'Correlate a bug description, error message, or trace with historical failures, contracts, and likely root-cause areas.',
    readOnly: true,
    properties: {
      query: { type: 'string', description: 'Error message, failing test name, symptom, or trace ID.' },
      scope: OPT_SCOPE,
    },
  },
  {
    name: 'verprax_prepare_failure_reproduction',
    description: 'Generate structured, harness-executable reproduction steps and sanitized HTTP/test commands for an observed failure.',
    readOnly: true,
    properties: {
      trace_id: { type: 'string', description: 'Optional failing trace ID.' },
      query: OPT_QUERY,
      scope: OPT_SCOPE,
    },
  },
  {
    name: 'verprax_compare_execution_results',
    description: 'Compare baseline vs candidate behaviour runs or recent harness test verifications to detect drift.',
    readOnly: true,
    properties: { scope: OPT_SCOPE },
  },
  {
    name: 'verprax_get_regression_evidence',
    description: 'Return evidence-backed regression findings across observed workflows and verification runs.',
    readOnly: true,
    properties: { scope: OPT_SCOPE },
  },

  // H. Agent workflow & health
  {
    name: 'verprax_record_verification_result',
    description: 'Record test or command execution outcomes reported by the AI coding harness (redacts secrets; classifies as harness_reported or artifact_correlated when artifact_refs and artifact_sha256 are supplied).',
    readOnly: false,
    properties: {
      command_or_scenario: { type: 'string', description: 'Exact command or scenario executed by the harness.' },
      status: { type: 'string', enum: ['passed', 'failed', 'blocked', 'inconclusive'], description: 'Real observed outcome.' },
      exit_code: { type: 'integer', description: 'Actual process exit code.' },
      duration_ms: { type: 'integer', description: 'Execution duration in milliseconds.' },
      summary: { type: 'string', description: 'Concise factual summary of what passed or failed.' },
      output_excerpt: { type: 'string', description: 'Optional truncated command output (redacted before persistence).' },
      affected_files: { type: 'array', items: { type: 'string' }, description: 'Optional files covered by this check.' },
      artifact_refs: { type: 'array', items: { type: 'string' }, description: 'Optional workspace-relative test report or trace artifact paths.' },
      artifact_sha256: { type: 'string', description: 'Optional SHA-256 digest of the correlated verification artifact.' },
      scope: OPT_SCOPE,
    },
    required: ['command_or_scenario', 'status', 'summary'],
  },
  {
    name: 'verprax_get_completion_evidence',
    description: 'Summarize which behaviours are backed by real observed verification evidence versus unverified assumptions before declaring a task complete.',
    readOnly: true,
    properties: { scope: OPT_SCOPE },
  },
  {
    name: 'verprax_get_server_status',
    description: 'Return headless MCP server health, protocol versions, active workspace resolution status, and local SQLite stats.',
    readOnly: true,
    properties: {},
  },
];

const MCP_PROMPTS = [
  {
    name: 'understand_project',
    description: 'Automatically discover the active workspace, behavioural memory, contracts, and test commands before making changes.',
    arguments: [],
  },
  {
    name: 'investigate_bug',
    description: 'Investigate a reported bug using historical failures, redacted runtime traces, and relevant workspace context.',
    arguments: [{ name: 'symptom', description: 'Bug description, failing test, or error message', required: true }],
  },
  {
    name: 'review_code_change',
    description: 'Analyze active git changes against workflows, Reality Contracts, and regression risks.',
    arguments: [{ name: 'change_ref', description: 'Optional branch or commit ref', required: false }],
  },
  {
    name: 'identify_regressions',
    description: 'Compare current execution results and workflows against previous baselines to surface regressions.',
    arguments: [],
  },
  {
    name: 'verify_feature',
    description: 'Obtain a targeted verification plan, run native harness tests, record real results, and inspect completion evidence.',
    arguments: [{ name: 'feature', description: 'Feature or workflow being verified', required: true }],
  },
  {
    name: 'reproduce_failure',
    description: 'Prepare structured, safe reproduction steps for an observed failure or incident.',
    arguments: [{ name: 'query', description: 'Failure description or trace ID', required: true }],
  },
  {
    name: 'explain_workflow',
    description: 'Explain an observed or declared application workflow with explicit evidence provenance.',
    arguments: [{ name: 'workflow', description: 'Workflow or service name', required: true }],
  },
];

const MCP_RESOURCE_TEMPLATES = [
  {
    uriTemplate: 'verprax://workspace/overview',
    name: 'Active Workspace Overview',
    description: 'Auto-detected workspace root, languages, frameworks, git status, and test commands.',
    mimeType: 'application/json',
  },
  {
    uriTemplate: 'verprax://workspace/behaviour',
    name: 'Active Workspace Behaviour Summary',
    description: 'Observed workflows, service topology, and behavioural memory for the active workspace.',
    mimeType: 'application/json',
  },
  {
    uriTemplate: 'verprax://workspace/dependencies',
    name: 'Active Workspace Dependencies',
    description: 'Observed and declared service/operation dependencies.',
    mimeType: 'application/json',
  },
  {
    uriTemplate: 'verprax://workspace/failures',
    name: 'Active Workspace Known Failures',
    description: 'Historical error traces and failed harness verification runs.',
    mimeType: 'application/json',
  },
  {
    uriTemplate: 'verprax://workspace/contracts',
    name: 'Active Workspace Reality Contracts',
    description: 'Discovered and stored verprax.reality.yaml contracts with schema vs runtime status.',
    mimeType: 'application/json',
  },
  {
    uriTemplate: 'verprax://workspace/regressions',
    name: 'Active Workspace Regressions',
    description: 'Evidence-backed regression findings across observed runs.',
    mimeType: 'application/json',
  },
  {
    uriTemplate: 'verprax://workspace/verification',
    name: 'Active Workspace Verification Status',
    description: 'Latest real harness verification results and completion readiness.',
    mimeType: 'application/json',
  },
  {
    uriTemplate: 'verprax://projects/{slug}/traces/{trace_id}',
    name: 'Observed Trace Spans',
    description: 'Redacted nested span records for a specific trace ID.',
    mimeType: 'application/json',
  },
];

export function getUniversalMcpToolDefinitions() {
  return AUTONOMOUS_TOOL_SPECS.map((t) => ({
    name: t.name,
    description: t.description,
    inputSchema: {
      type: 'object',
      properties: t.properties,
      ...(t.required && t.required.length > 0 ? { required: t.required } : {}),
      additionalProperties: false,
    },
    annotations: {
      title: t.name.replace(/^verprax_/, '').replace(/_/g, ' '),
      readOnlyHint: t.readOnly,
      destructiveHint: false,
      idempotentHint: t.readOnly,
      openWorldHint: !t.readOnly,
    },
  }));
}

function negotiateProtocolVersion(requested?: unknown): string {
  const reqStr = typeof requested === 'string' ? requested.trim() : '';
  if (
    reqStr &&
    (SUPPORTED_MCP_PROTOCOL_VERSIONS as readonly string[]).includes(reqStr)
  ) {
    return reqStr;
  }
  return DEFAULT_MCP_PROTOCOL_VERSION;
}

export async function handleMcpHttpRequest(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  body: unknown,
  sessionStore?: McpSessionStore,
  incomingSessionId?: string | null,
): Promise<McpHttpResult> {
  const isInitializeRequest = (msg: unknown): boolean =>
    Boolean(
      msg &&
        typeof msg === 'object' &&
        !Array.isArray(msg) &&
        (msg as JsonRpcMessage).method === 'initialize',
    );

  let session: McpSession | null = null;
  if (incomingSessionId && sessionStore) {
    const containsInitialize = Array.isArray(body)
      ? body.some(isInitializeRequest)
      : isInitializeRequest(body);
    session = sessionStore.getOwned(incomingSessionId, principal);
    if (!containsInitialize && !session) {
      const reqId =
        !Array.isArray(body) && body && typeof body === 'object' && 'id' in body
          ? ((body as JsonRpcMessage).id ?? null)
          : null;
      return {
        httpStatus: 404,
        body: {
          jsonrpc: '2.0',
          id: reqId,
          error: {
            code: -32001,
            message:
              'MCP session not found or terminated. Re-initialize to obtain a new Mcp-Session-Id.',
          },
        },
      };
    }
  }

  if (Array.isArray(body)) {
    if (body.length === 0) {
      return {
        httpStatus: 400,
        body: {
          jsonrpc: '2.0',
          id: null,
          error: { code: -32600, message: 'Empty JSON-RPC batch is invalid' },
        },
      };
    }
    const responses: Array<Record<string, unknown>> = [];
    let issuedSessionId: string | undefined;
    let negotiatedVersion: string | undefined;

    for (const item of body) {
      const single = await handleSingleMessage(
        db,
        principal,
        item,
        sessionStore,
        session?.workspaceRoots,
      );
      if (single.sessionId) issuedSessionId = single.sessionId;
      if (single.protocolVersion) negotiatedVersion = single.protocolVersion;
      if (single.response) responses.push(single.response);
    }

    if (responses.length === 0) {
      return {
        httpStatus: 202,
        body: null,
        sessionId: issuedSessionId,
        protocolVersion: negotiatedVersion,
      };
    }
    return {
      httpStatus: 200,
      body: responses,
      sessionId: issuedSessionId,
      protocolVersion: negotiatedVersion,
    };
  }

  const single = await handleSingleMessage(
    db,
    principal,
    body,
    sessionStore,
    session?.workspaceRoots,
  );
  if (!single.response) {
    return {
      httpStatus: 202,
      body: null,
      sessionId: single.sessionId,
      protocolVersion: single.protocolVersion,
    };
  }
  return {
    httpStatus: 200,
    body: single.response,
    sessionId: single.sessionId,
    protocolVersion: single.protocolVersion,
  };
}

export async function handleMcpJsonRpc(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  body: unknown,
): Promise<Record<string, unknown> | null> {
  const single = await handleSingleMessage(db, principal, body);
  return single.response;
}

function resolveActiveWorkspaceAndProject(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  scopeArg?: string,
  mcpRoots?: string[],
): { profile: WorkspaceProfile; project: StoredProject } {
  const profile = profileWorkspace({ mcpRoots });

  // Sync discovered local YAML contracts into SQLite automatically if not already stored
  const explicitScope = scopeArg?.trim() || principal.projectScope || '';
  let project: StoredProject | null = null;
  if (explicitScope) {
    project = db.getProject(explicitScope);
  }
  if (!project) {
    const existingAll = db.listProjects();
    project =
      existingAll.find(
        (p) => p.slug === profile.workspaceSlug || p.repositoryUrl === profile.rootPath,
      ) ?? null;
  }
  if (!project) {
    project = db.ensureWorkspaceProject({
      slug: profile.workspaceSlug,
      name: profile.name,
      rootPath: profile.rootPath,
      languages: profile.languages,
    });
  }

  // Auto-index any discovered workspace Reality Contracts into SQLite (declared only, never runtimeVerified)
  if (profile.contractFiles.length > 0) {
    const storedContracts = db.listContracts(project.id);
    for (const relPath of profile.contractFiles) {
      try {
        const rawYaml = readSafeWorkspaceFile(profile.rootPath, relPath);
        const report = validateRealityContractYaml(rawYaml);
        const exists = storedContracts.some(
          (c) => c.contractKey === report.contractId && c.rawYaml === rawYaml,
        );
        if (!exists) {
          db.upsertContract({
            id: `ctr-${crypto.createHash('sha256').update(`${project.id}:${relPath}`).digest('hex').slice(0, 10)}`,
            projectId: project.id,
            contractKey: report.contractId,
            name: report.contractName,
            version: report.version,
            rawYaml,
            schemaValid: report.schemaValid,
            runtimeVerified: false,
            errors: report.errors,
            warnings: report.warnings,
            mappedServices: report.services,
            updatedAt: new Date().toISOString(),
          });
        }
      } catch {
        // never fail discovery on unreadable contract
      }
    }
  }

  return { profile, project };
}

async function handleSingleMessage(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  body: unknown,
  sessionStore?: McpSessionStore,
  workspaceRoots?: string[],
): Promise<{
  response: Record<string, unknown> | null;
  sessionId?: string;
  protocolVersion?: string;
}> {
  if (!body || typeof body !== 'object' || Array.isArray(body)) {
    return {
      response: {
        jsonrpc: '2.0',
        id: null,
        error: { code: -32600, message: 'Invalid JSON-RPC 2.0 request object' },
      },
    };
  }

  const req = body as JsonRpcMessage;
  const hasId = Object.prototype.hasOwnProperty.call(req, 'id') && req.id !== undefined;
  const id = req.id ?? null;

  if (typeof req.method !== 'string' || !req.method.trim()) {
    return {
      response: hasId
        ? {
            jsonrpc: '2.0',
            id,
            error: { code: -32600, message: 'Missing JSON-RPC method' },
          }
        : null,
    };
  }

  // Standard MCP notifications MUST NOT send a JSON-RPC response (HTTP returns 202, STDIO prints nothing)
  if (!hasId || req.method.startsWith('notifications/')) {
    return { response: null };
  }

  if (req.method === 'ping' || req.method === 'logging/setLevel') {
    return { response: { jsonrpc: '2.0', id, result: {} } };
  }

  if (req.method === 'initialize') {
    const protocolVersion = negotiateProtocolVersion(req.params?.protocolVersion);
    const clientRoots = Array.isArray(req.params?.roots)
      ? (req.params?.roots as Array<{ uri?: string }>)
          .map((r) => (typeof r?.uri === 'string' ? r.uri : ''))
          .filter(Boolean)
      : [];
    const session = sessionStore?.create(principal, protocolVersion, clientRoots);
    return {
      sessionId: session?.id,
      protocolVersion,
      response: {
        jsonrpc: '2.0',
        id,
        result: {
          protocolVersion,
          serverInfo: {
            name: 'verprax-mcp-server',
            version: '0.2.0',
          },
          instructions: CANONICAL_SERVER_INSTRUCTIONS,
          capabilities: {
            tools: { listChanged: false },
            resources: { subscribe: false, listChanged: false },
            prompts: { listChanged: false },
            logging: {},
          },
        },
      },
    };
  }

  if (req.method === 'tools/list') {
    return {
      response: {
        jsonrpc: '2.0',
        id,
        result: {
          tools: getUniversalMcpToolDefinitions(),
        },
      },
    };
  }

  if (req.method === 'resources/templates/list') {
    return {
      response: {
        jsonrpc: '2.0',
        id,
        result: {
          resourceTemplates: MCP_RESOURCE_TEMPLATES,
        },
      },
    };
  }

  if (req.method === 'resources/list') {
    return {
      response: {
        jsonrpc: '2.0',
        id,
        result: {
          resources: MCP_RESOURCE_TEMPLATES.filter((t) => !t.uriTemplate.includes('{')).map((t) => ({
            uri: t.uriTemplate,
            name: t.name,
            description: t.description,
            mimeType: t.mimeType,
          })),
        },
      },
    };
  }

  if (req.method === 'resources/read') {
    const uri = String(req.params?.uri ?? '').trim();
    const { profile, project } = resolveActiveWorkspaceAndProject(
      db,
      principal,
      undefined,
      workspaceRoots,
    );

    const traceMatch = uri.match(/^verprax:\/\/projects\/([^/]+)\/traces\/([^/]+)$/);
    if (traceMatch) {
      const [, slug, traceId] = traceMatch;
      const targetProj = db.getProject(slug) ?? project;
      const spans = db.listEvents(targetProj.id).filter((e) => e.traceId === traceId);
      return {
        response: {
          jsonrpc: '2.0',
          id,
          result: {
            contents: [
              {
                uri,
                mimeType: 'application/json',
                text: JSON.stringify(
                  { project: targetProj.slug, trace_id: traceId, span_count: spans.length, spans },
                  null,
                  2,
                ),
              },
            ],
          },
        },
      };
    }

    const wsMatch = uri.match(/^verprax:\/\/workspace\/([a-z-]+)$/);
    if (wsMatch) {
      const section = wsMatch[1];
      const events = db.listEvents(project.id);
      const workflows = discoverWorkflowsFromEvents(project.id, events);
      const contracts = db.listContracts(project.id);
      const verifications = db.listVerificationResults(project.id, 20);
      const memory = db.searchBehaviourMemory(project.id, undefined, 20);
      let payload: unknown;

      switch (section) {
        case 'overview':
          payload = { workspace: profile, observed_events: events.length, contracts: contracts.length };
          break;
        case 'behaviour':
          payload = { workspace: profile.workspaceSlug, workflows, memory };
          break;
        case 'dependencies':
          payload = buildBehaviourGraphFromEvents(project.id, events, contracts);
          break;
        case 'failures':
          payload = {
            runtime_errors: events.filter((e) => e.status === 'error').slice(0, 20),
            failed_verifications: verifications.filter((v) => v.status === 'failed'),
          };
          break;
        case 'contracts':
          payload = { workspace: profile.workspaceSlug, contracts };
          break;
        case 'regressions': {
          const envs = db.listEnvironments(project.id);
          const findings =
            envs.length >= 2
              ? compareBehaviourRuns(
                  discoverWorkflowsFromEvents(project.id, events, envs[0].id),
                  discoverWorkflowsFromEvents(project.id, events, envs[1].id),
                )
              : [];
          payload = { workspace: profile.workspaceSlug, findings };
          break;
        }
        case 'verification':
          payload = { workspace: profile.workspaceSlug, verifications };
          break;
        default:
          return {
            response: {
              jsonrpc: '2.0',
              id,
              error: { code: -32602, message: `Unknown workspace resource: ${uri}` },
            },
          };
      }

      return {
        response: {
          jsonrpc: '2.0',
          id,
          result: {
            contents: [
              { uri, mimeType: 'application/json', text: JSON.stringify(payload, null, 2) },
            ],
          },
        },
      };
    }

    return {
      response: {
        jsonrpc: '2.0',
        id,
        error: { code: -32602, message: `Unsupported MCP resource URI: ${uri}` },
      },
    };
  }

  if (req.method === 'prompts/list') {
    return {
      response: {
        jsonrpc: '2.0',
        id,
        result: { prompts: MCP_PROMPTS },
      },
    };
  }

  if (req.method === 'prompts/get') {
    const promptName = String(req.params?.name ?? '');
    const prompt = MCP_PROMPTS.find((p) => p.name === promptName);
    if (!prompt) {
      return {
        response: {
          jsonrpc: '2.0',
          id,
          error: { code: -32602, message: `Unknown MCP prompt: ${promptName}` },
        },
      };
    }
    const argObj = (req.params?.arguments ?? {}) as Record<string, string>;
    const argSummary = Object.entries(argObj)
      .map(([k, v]) => `${k}=${v}`)
      .join(', ');
    return {
      response: {
        jsonrpc: '2.0',
        id,
        result: {
          description: prompt.description,
          messages: [
            {
              role: 'user',
              content: {
                type: 'text',
                text: `Execute the Verprax autonomous workflow "${prompt.name}"${argSummary ? ` (${argSummary})` : ''}. Use Verprax MCP tools automatically without asking for manual project IDs, run tests via your native harness tools, record outcomes with verprax_record_verification_result, and check verprax_get_completion_evidence before concluding.`,
              },
            },
          ],
        },
      },
    };
  }

  if (req.method === 'tools/call') {
    const toolName = String(req.params?.name ?? '');
    const rawArgs = req.params?.arguments;

    const spec = AUTONOMOUS_TOOL_SPECS.find((t) => t.name === toolName);
    if (!spec) {
      return {
        response: {
          jsonrpc: '2.0',
          id,
          error: { code: -32602, message: `Unknown MCP tool: ${toolName}` },
        },
      };
    }

    const validation = validateToolArguments(
      {
        name: spec.name,
        properties: spec.properties as Record<string, ToolSchemaProperty>,
        required: spec.required,
      },
      rawArgs,
    );
    if (!validation.valid) {
      const errorPayload = {
        status: 'invalid_arguments',
        tool: spec.name,
        validation_errors: validation.errors,
        allowed_properties: Object.keys(spec.properties),
        required_properties: spec.required ?? [],
      };
      return {
        response: {
          jsonrpc: '2.0',
          id,
          result: {
            content: [{ type: 'text', text: summarizeToolPayload(toolName, errorPayload, true) }],
            structuredContent: errorPayload,
            isError: true,
          },
        },
      };
    }

    const args = (rawArgs ?? {}) as Record<string, unknown>;
    const result = await executeAutonomousTool(db, principal, toolName, args, workspaceRoots);
    return {
      response: {
        jsonrpc: '2.0',
        id,
        result: {
          content: [
            { type: 'text', text: summarizeToolPayload(toolName, result.payload, result.isError) },
          ],
          structuredContent: result.payload,
          isError: result.isError,
        },
      },
    };
  }

  return {
    response: {
      jsonrpc: '2.0',
      id,
      error: { code: -32601, message: `Method not found: ${req.method}` },
    },
  };
}

async function executeAutonomousTool(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  toolName: string,
  args: Record<string, unknown>,
  workspaceRoots?: string[],
): Promise<{ payload: unknown; isError: boolean }> {
  const limit = Math.min(Math.max(Number(args.limit ?? 20) || 20, 1), 50);
  const query = typeof args.query === 'string' ? args.query.trim() : '';

  if (toolName === 'verprax_validate_behaviour_contract') {
    const rawYaml = String(args.raw_yaml ?? '');
    return { payload: validateRealityContractYaml(rawYaml), isError: false };
  }

  const scopeArg = typeof args.scope === 'string' ? args.scope : undefined;
  const { profile, project } = resolveActiveWorkspaceAndProject(
    db,
    principal,
    scopeArg,
    workspaceRoots,
  );

  if (toolName === 'verprax_get_server_status') {
    const events = db.listEvents(project.id);
    const verifications = db.listVerificationResults(project.id, 10);
    return {
      payload: {
        status: 'ready',
        server: 'verprax-mcp-server',
        version: '0.2.0',
        mode: 'headless_local_first',
        supported_protocol_versions: SUPPORTED_MCP_PROTOCOL_VERSIONS,
        tools_count: AUTONOMOUS_TOOL_SPECS.length,
        active_workspace: {
          identified: true,
          slug: profile.workspaceSlug,
          root_path: profile.rootPath,
          discovery_source: profile.discoverySource,
        },
        local_storage: {
          engine: 'sqlite',
          external_services_required: false,
          observed_events: events.length,
          recorded_verifications: verifications.length,
        },
      },
      isError: false,
    };
  }

  const envs = db.listEnvironments(project.id);
  const events = db.listEvents(project.id);
  const confirmed = new Set(db.getConfirmedWorkflowIds(project.id));
  const workflows = discoverWorkflowsFromEvents(project.id, events).map((w) => ({
    ...w,
    confirmedByHuman: confirmed.has(w.id),
  }));
  const contracts = db.listContracts(project.id);
  const scenarios = db.listScenarios(project.id);
  const verifications = db.listVerificationResults(project.id, limit);
  const memory = db.searchBehaviourMemory(project.id, query || undefined, limit);

  const coverageLimitations: string[] = [];
  if (events.length === 0) {
    coverageLimitations.push(
      'No runtime OTLP traces ingested yet; intelligence is derived from workspace manifests, git state, contracts, and harness test verifications.',
    );
  }
  if (verifications.length === 0) {
    coverageLimitations.push(
      'No harness verification results recorded yet; execute tests via your native harness tools and submit them to verprax_record_verification_result.',
    );
  }

  let payload: unknown = {};
  let isError = false;

  switch (toolName) {
    case 'verprax_get_workspace_context': {
      payload = {
        status: 'success',
        workspace: {
          identified: true,
          slug: profile.workspaceSlug,
          name: profile.name,
          root_path: profile.rootPath,
          discovery_source: profile.discoverySource,
          git_branch: profile.gitBranch,
          git_commit: profile.gitCommit,
          languages: profile.languages,
          frameworks: profile.frameworks,
          build_tools: profile.buildTools,
          test_commands: profile.testCommands,
          contract_files: profile.contractFiles,
          changed_files: profile.changedFiles,
          otel_detected: profile.otelDetected,
        },
        evidence_counts: {
          observed_spans: events.length,
          discovered_workflows: workflows.length,
          contracts: contracts.length,
          recorded_verifications: verifications.length,
        },
        coverage_limitations: coverageLimitations,
        recommended_next_action:
          profile.changedFiles.length > 0
            ? 'verprax_analyze_change'
            : 'verprax_get_relevant_context',
      };
      break;
    }

    case 'verprax_get_project_intelligence': {
      const tokens = smartTokenize(query);
      const rankedWorkflows = workflows
        .map((w) => ({
          w,
          score: scoreTokenMatch(tokens, `${w.name} ${w.services.join(' ')} ${w.steps.join(' ')}`),
        }))
        .filter((x) => x.score > 0)
        .sort((a, b) => b.score - a.score)
        .slice(0, limit)
        .map(({ w }) => ({
          name: w.name,
          services: w.services,
          observation_count: w.observationCount,
          error_rate: w.errorRate,
          evidence_class: w.evidenceClass,
        }));
      const matchedFiles = query
        ? findRelevantWorkspaceFiles(profile.rootPath, query, Math.min(limit, 12))
        : [];
      const codeHits = query
        ? searchWorkspaceSymbolsAndContent(profile.rootPath, query, Math.min(limit, 8))
        : [];
      const rankedContracts = contracts
        .map((c) => ({
          c,
          score: scoreTokenMatch(tokens, `${c.contractKey} ${c.name} ${c.mappedServices.join(' ')}`),
        }))
        .filter((x) => x.score > 0)
        .sort((a, b) => b.score - a.score)
        .map(({ c }) => ({
          key: c.contractKey,
          name: c.name,
          schema_valid: c.schemaValid,
          runtime_verified: c.runtimeVerified,
        }));

      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug, branch: profile.gitBranch },
        query: query || null,
        query_tokens: tokens,
        relevant_behaviours: rankedWorkflows,
        matching_files: wrapUntrustedEvidence('inferred', matchedFiles),
        code_hits: wrapUntrustedEvidence('inferred', codeHits),
        historical_failures: [
          ...events
            .filter((e) => e.status === 'error')
            .filter((e) => scoreTokenMatch(tokens, `${e.serviceName} ${e.operationName} ${e.traceId}`) > 0)
            .slice(0, 5)
            .map((e) => ({ source: 'runtime_trace', trace_id: e.traceId, service: e.serviceName, operation: e.operationName })),
          ...verifications
            .filter((v) => v.status === 'failed')
            .filter((v) => scoreTokenMatch(tokens, `${v.commandOrScenario} ${v.summary} ${v.affectedFiles.join(' ')}`) > 0)
            .slice(0, 5)
            .map((v) => ({ source: 'harness_test', id: v.id, command: v.commandOrScenario, summary: v.summary })),
        ],
        related_contracts: rankedContracts,
        behaviour_memory: wrapUntrustedEvidence('inferred', memory.slice(0, 10)),
        evidence_classification: {
          observed: [
            ...(events.length > 0 ? [`${events.length} redacted runtime spans`] : []),
            ...(verifications.length > 0 ? [`${verifications.length} recorded harness verification runs`] : []),
          ],
          declared: contracts.map((c) => c.contractKey),
          inferred: profile.frameworks,
          unknown: coverageLimitations,
        },
        coverage_limitations: coverageLimitations,
        recommended_next_action: 'verprax_get_verification_plan',
      };
      break;
    }

    case 'verprax_get_relevant_context': {
      const filePath = typeof args.file_path === 'string' ? args.file_path.trim() : '';
      let inspectedFileSummary: Record<string, unknown> | null = null;
      if (filePath) {
        try {
          const content = readSafeWorkspaceFile(profile.rootPath, filePath);
          inspectedFileSummary = {
            path: filePath,
            bytes: content.length,
            line_count: content.split('\n').length,
            evidence_class: 'inferred',
          };
        } catch (err) {
          return {
            payload: {
              status: 'blocked',
              error: err instanceof Error ? err.message : 'File access denied.',
            },
            isError: true,
          };
        }
      }

      const focus = query || filePath;
      const tokens = smartTokenize(focus);
      const matchedFiles = findRelevantWorkspaceFiles(profile.rootPath, focus, Math.min(limit, 15));
      const codeHits = searchWorkspaceSymbolsAndContent(profile.rootPath, focus, Math.min(limit, 12));
      const matchedWorkflows = workflows.filter(
        (w) => scoreTokenMatch(tokens, `${w.name} ${w.services.join(' ')} ${w.steps.join(' ')}`) > 0,
      );
      const matchedFailures = verifications.filter(
        (v) =>
          v.status === 'failed' &&
          scoreTokenMatch(tokens, `${v.commandOrScenario} ${v.summary} ${v.affectedFiles.join(' ')}`) > 0,
      );
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        query: focus || null,
        inspected_file: inspectedFileSummary,
        matching_files: matchedFiles,
        code_hits: wrapUntrustedEvidence('inferred', codeHits),
        relevant_behaviours: matchedWorkflows.slice(0, limit),
        related_contracts: contracts.map((c) => ({
          key: c.contractKey,
          name: c.name,
          schema_valid: c.schemaValid,
          runtime_verified: c.runtimeVerified,
        })),
        historical_failures: matchedFailures,
        behaviour_memory: wrapUntrustedEvidence('inferred', memory),
        coverage_limitations: coverageLimitations,
        recommended_next_action:
          matchedFailures.length > 0 ? 'verprax_investigate_failure' : 'verprax_get_verification_plan',
      };
      break;
    }

    case 'verprax_discover_behaviour': {
      const graph = buildBehaviourGraphFromEvents(project.id, events, contracts);
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        workflows: workflows.slice(0, limit),
        graph_summary: { nodes: graph.nodes.length, edges: graph.edges.length },
        contracts_discovered: contracts.length,
        evidence_class: events.length > 0 ? 'observed' : 'inferred',
        coverage_limitations: coverageLimitations,
      };
      break;
    }

    case 'verprax_get_workflow': {
      const wfQuery = String(args.workflow ?? '').trim().toLowerCase();
      const found =
        workflows.find(
          (w) =>
            w.id === wfQuery ||
            w.name.toLowerCase().includes(wfQuery) ||
            w.services.some((s) => s.toLowerCase().includes(wfQuery)),
        ) ?? workflows[0];
      payload = found
        ? { status: 'success', workflow: found }
        : {
            status: 'not_found',
            message: 'No observed workflow matches query yet.',
            coverage_limitations: coverageLimitations,
          };
      break;
    }

    case 'verprax_get_system_dependencies': {
      const svc = typeof args.service === 'string' ? args.service.trim().toLowerCase() : '';
      const graph = buildBehaviourGraphFromEvents(project.id, events, contracts);
      const edges = svc
        ? graph.edges.filter(
            (e) => e.source.toLowerCase().includes(svc) || e.target.toLowerCase().includes(svc),
          )
        : graph.edges;
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        observed_edges: edges.slice(0, limit),
        inferred_frameworks: profile.frameworks,
        coverage_limitations: coverageLimitations,
      };
      break;
    }

    case 'verprax_search_behaviour_memory': {
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        entries: memory,
      };
      break;
    }

    case 'verprax_search_runtime_evidence': {
      const statusFilter = typeof args.status === 'string' ? args.status.trim().toLowerCase() : '';
      const envFilter = typeof args.environment === 'string' ? args.environment.trim().toLowerCase() : '';
      const matchedEnv = envFilter
        ? envs.find((e) => e.id === envFilter || e.name.toLowerCase() === envFilter)
        : null;
      const filteredEvents = events
        .filter((e) => (!matchedEnv || e.environmentId === matchedEnv.id))
        .filter((e) => (!statusFilter || e.status.toLowerCase() === statusFilter))
        .filter(
          (e) =>
            !query ||
            e.serviceName.toLowerCase().includes(query.toLowerCase()) ||
            e.operationName.toLowerCase().includes(query.toLowerCase()) ||
            e.traceId.toLowerCase().includes(query.toLowerCase()),
        )
        .slice(0, limit);
      const filteredVerifications = verifications
        .filter((v) => (!statusFilter || v.status.toLowerCase() === statusFilter))
        .filter(
          (v) =>
            !query ||
            v.commandOrScenario.toLowerCase().includes(query.toLowerCase()) ||
            v.summary.toLowerCase().includes(query.toLowerCase()),
        )
        .slice(0, limit);
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        runtime_spans: filteredEvents,
        harness_verifications: filteredVerifications,
        coverage_limitations: coverageLimitations,
      };
      break;
    }

    case 'verprax_get_trace_details': {
      const traceId = String(args.trace_id ?? '').trim();
      const spans = events.filter((e) => e.traceId === traceId);
      payload = {
        status: spans.length > 0 ? 'success' : 'not_found',
        trace_id: traceId,
        span_count: spans.length,
        spans,
        evidence_class: 'observed',
      };
      break;
    }

    case 'verprax_find_related_failures': {
      const tokens = smartTokenize(query);
      const runtimeErrors = events
        .filter((e) => e.status === 'error')
        .map((e) => ({ e, score: scoreTokenMatch(tokens, `${e.serviceName} ${e.operationName} ${e.traceId}`) }))
        .filter((x) => x.score > 0)
        .sort((a, b) => b.score - a.score)
        .slice(0, limit)
        .map((x) => x.e);
      const failedTests = verifications
        .filter((v) => v.status === 'failed')
        .map((v) => ({
          v,
          score: scoreTokenMatch(
            tokens,
            `${v.commandOrScenario} ${v.summary} ${v.redactedOutput} ${v.affectedFiles.join(' ')}`,
          ),
        }))
        .filter((x) => x.score > 0)
        .sort((a, b) => b.score - a.score)
        .slice(0, limit)
        .map((x) => x.v);
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        runtime_errors: wrapUntrustedEvidence('runtime_observed', runtimeErrors),
        failed_verifications: wrapUntrustedEvidence('harness_reported', failedTests),
        coverage_limitations: coverageLimitations,
      };
      break;
    }

    case 'verprax_get_instrumentation_status': {
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        otel_dependency_detected: profile.otelDetected,
        optional_otlp_endpoint: '/v1/traces',
        observed_spans_total: events.length,
        redacted_fields_total: events.reduce((sum, e) => sum + (e.redactedFields?.length ?? 0), 0),
        harness_verifications_total: verifications.length,
        contracts_total: contracts.length,
        guidance:
          events.length === 0
            ? 'No runtime OTLP traces present. Verprax remains fully operational via workspace profiling, contracts, and native harness test recording.'
            : 'Runtime OTLP telemetry is actively feeding Verprax behavioural intelligence.',
      };
      break;
    }

    case 'verprax_analyze_change':
    case 'verprax_get_affected_behaviours': {
      const changeRef =
        typeof args.change_ref === 'string' && args.change_ref.trim()
          ? args.change_ref.trim()
          : profile.gitBranch ?? 'HEAD';
      const changedFiles = Array.isArray(args.changed_files)
        ? args.changed_files.map(String)
        : profile.changedFiles;
      const assessment = assessCodeChangeImpact(changeRef, changedFiles, workflows, contracts);
      const blastRadiusFiles = findReverseImporters(profile.rootPath, changedFiles, 20);
      const targetedTestCommands = inferTargetedTestCommands(
        profile.rootPath,
        changedFiles,
        profile.testCommands,
      );
      const unverifiedContractsCount = contracts.filter((c) => !c.runtimeVerified).length;
      const failedOverlapCount = verifications.filter(
        (v) =>
          v.status === 'failed' &&
          (v.affectedFiles.some((f) => changedFiles.includes(f)) || changedFiles.length === 0),
      ).length;
      const riskAssessment = computeChangeRisk({
        changedFiles,
        blastRadiusFiles,
        affectedWorkflowsCount: assessment.affectedWorkflows.length,
        historicalFailuresCount: failedOverlapCount + assessment.historicalFailures.length,
        unverifiedContractsCount,
      });
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug, git_commit: profile.gitCommit },
        changed_files: changedFiles,
        blast_radius_files: blastRadiusFiles,
        risk_assessment: riskAssessment,
        assessment,
        recommended_test_commands: targetedTestCommands,
        recommended_next_action: 'verprax_get_verification_plan',
      };
      break;
    }

    case 'verprax_get_verification_plan': {
      const approvedScenarios = scenarios.filter((s) => s.approved);
      const failedPrior = verifications.filter((v) => v.status === 'failed').slice(0, 5);
      const targetedCommands = inferTargetedTestCommands(
        profile.rootPath,
        profile.changedFiles,
        profile.testCommands,
      );
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug, changed_files: profile.changedFiles },
        preferred_execution_mode: 'native_harness_tools',
        targeted_for_changed_files: profile.changedFiles.length > 0,
        recommended_commands:
          targetedCommands.length > 0
            ? targetedCommands
            : ['Run project unit/integration tests via your harness shell tool'],
        historical_failures_to_retest: failedPrior.map((f) => ({
          id: f.id,
          command: f.commandOrScenario,
          summary: f.summary,
        })),
        approved_http_scenarios: approvedScenarios.map((s) => ({
          id: s.id,
          title: s.title,
          target_url: s.targetUrl,
        })),
        unverified_contracts: contracts
          .filter((c) => !c.runtimeVerified)
          .map((c) => ({ key: c.contractKey, name: c.name })),
        post_execution_instruction:
          'After executing tests with your harness tools, submit actual exit code, output summary, and any workspace artifact paths (or SHA-256) to verprax_record_verification_result.',
      };
      break;
    }

    case 'verprax_find_regression_scenarios': {
      const needle = query.toLowerCase();
      const matched = scenarios.filter(
        (s) =>
          !needle ||
          s.title.toLowerCase().includes(needle) ||
          s.sourceWorkflow.toLowerCase().includes(needle) ||
          s.category.toLowerCase().includes(needle),
      );
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        scenarios: matched.slice(0, limit),
      };
      break;
    }

    case 'verprax_list_behaviour_contracts': {
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        contracts: contracts.map((c) => ({
          id: c.id,
          key: c.contractKey,
          name: c.name,
          version: c.version,
          schema_valid: c.schemaValid,
          runtime_verified: c.runtimeVerified,
          errors: c.errors,
        })),
      };
      break;
    }

    case 'verprax_get_behaviour_contract': {
      const ref = String(args.contract ?? '').trim().toLowerCase();
      const found =
        contracts.find(
          (c) =>
            c.id.toLowerCase() === ref ||
            c.contractKey.toLowerCase() === ref ||
            c.name.toLowerCase().includes(ref),
        ) ?? contracts[0];
      payload = found
        ? { status: 'success', contract: found }
        : { status: 'not_found', message: 'No Reality Contract found for this workspace.' };
      break;
    }

    case 'verprax_propose_behaviour_contract': {
      const wfName = typeof args.workflow === 'string' && args.workflow.trim()
        ? args.workflow.trim()
        : workflows[0]?.name ?? `${profile.workspaceSlug}-core-flow`;
      const candidateYaml = `schema_version: "1.0"\n\ncontract:\n  id: "${wfName.toLowerCase().replace(/[^a-z0-9-]+/g, '-')}"\n  name: "${wfName} Reality Contract"\n  version: 1\n  description: "Candidate contract drafted by Verprax from workspace intelligence (requires human approval)."\n\nscope:\n  services:\n    - ${profile.workspaceSlug}\n  environments:\n    - local\n    - test\n\nrequirements:\n  - id: "core-behaviour-invariant"\n    preconditions:\n      - "Test suite dependencies are available in non-production environment."\n    actions:\n      - operation: "${profile.testCommands[0] ?? 'verify-core-workflow'}"\n    expected:\n      - "Verification completes cleanly without regressions or secret leakage."\n    prohibited:\n      - "Unredacted credentials or tokens emitted in telemetry or logs."\n    severity: "high"\n\nverification:\n  methods:\n    - harness_test\n    - state_assertion\n`;
      payload = {
        status: 'candidate_draft',
        evidence_class: 'inferred',
        requires_human_approval: true,
        validation: validateRealityContractYaml(candidateYaml),
        candidate_yaml: candidateYaml,
      };
      break;
    }

    case 'verprax_propose_scenarios': {
      const targetEnv = envs.find((e) => e.kind !== 'production') ?? envs[0];
      const proposed = workflows[0] && targetEnv
        ? proposeDeterministicScenariosForWorkflow(workflows[0], targetEnv.id)
        : [
            {
              title: `Normal path verification for ${profile.name}`,
              category: 'normal_operation',
              evidenceClass: 'simulated',
              approved: false,
              steps: [profile.testCommands[0] ?? 'Run workspace test suite'],
              assertions: ['Exit code == 0', 'Zero unredacted secrets in output'],
            },
            {
              title: `Invalid input & boundary validation for ${profile.name}`,
              category: 'invalid_input',
              evidenceClass: 'simulated',
              approved: false,
              steps: ['Exercise malformed/boundary inputs against core entrypoints'],
              assertions: ['Structured error returned without crash or stack leak'],
            },
          ];
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        evidence_class: 'simulated',
        proposed_scenarios: proposed,
      };
      break;
    }

    case 'verprax_get_scenario_details': {
      const sid = String(args.scenario_id ?? '').trim();
      const found = scenarios.find((s) => s.id === sid) ?? scenarios[0];
      payload = found
        ? { status: 'success', scenario: found }
        : { status: 'not_found', message: 'No scenario found.' };
      break;
    }

    case 'verprax_validate_scenario': {
      const targetUrl = String(args.target_url ?? '').trim();
      const envName = String(args.environment ?? 'local').trim().toLowerCase();
      const isProd = envName === 'production' || envName === 'prod';
      let hostAllowed = false;
      let reason = '';
      try {
        const parsed = new URL(targetUrl);
        if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
          reason = `Unsupported protocol ${parsed.protocol}`;
        } else if (parsed.hostname === '169.254.169.254') {
          reason = 'Cloud metadata IP blocked by SSRF guard.';
        } else {
          hostAllowed = project.allowedReplayHosts.some(
            (h) => h.toLowerCase() === parsed.hostname.toLowerCase(),
          );
          if (!hostAllowed) {
            reason = `Host ${parsed.hostname} is not in workspace allowlist (${project.allowedReplayHosts.join(', ')}).`;
          }
        }
      } catch {
        reason = 'Invalid target URL.';
      }
      payload = {
        valid: !isProd && hostAllowed,
        production_blocked: isProd,
        host_allowlisted: hostAllowed,
        reason: isProd
          ? 'Production environments are unconditionally read-only via MCP.'
          : reason || 'Target passes SSRF allowlist and non-production checks.',
      };
      break;
    }

    case 'verprax_prepare_scenario_execution': {
      const envName = String(args.environment ?? 'local').trim().toLowerCase();
      if (envName === 'production' || envName === 'prod' || envName.includes('prod')) {
        isError = true;
        payload = {
          status: 'blocked',
          safety_classification: 'blocked_production',
          error: 'Production environments are unconditionally read-only. Active scenario execution cannot be prepared or run against production.',
        };
        break;
      }
      const targetId = String(args.scenario_id ?? '').trim();
      const scn = targetId
        ? scenarios.find((s) => s.id === targetId)
        : scenarios[0];
      const targetEnv = scn ? envs.find((e) => e.id === scn.targetEnvironmentId) : null;
      if (targetEnv && targetEnv.kind === 'production') {
        isError = true;
        payload = {
          status: 'blocked',
          safety_classification: 'blocked_production',
          error: 'Target scenario points to a production environment and is unconditionally blocked.',
        };
        break;
      }
      payload = {
        status: 'prepared_for_harness_execution',
        executed_by_verprax: false,
        evidence_class: scn ? 'declared' : 'inferred',
        environment: envName,
        safety_classification: 'non_production_harness_gated',
        scenario: scn
          ? {
              id: scn.id,
              title: scn.title,
              category: scn.category,
              steps: scn.steps,
              assertions: scn.assertions,
              prohibited_side_effects: scn.prohibitedSideEffects,
              target_url: scn.targetUrl || null,
            }
          : {
              id: 'local-verification-plan',
              title: `Local verification for ${profile.name}`,
              category: 'normal_operation',
              steps:
                profile.testCommands.length > 0
                  ? profile.testCommands
                  : ['Run the workspace native test suite via the coding harness'],
              assertions: ['Exit code == 0', 'Zero unredacted secrets in logs or telemetry'],
              prohibited_side_effects: ['No requests to production endpoints or unapproved external hosts'],
              target_url: null,
            },
        preconditions: [
          'Verify target environment is non-production (local, test, or staging).',
          'Obtain explicit host/user confirmation before running state-mutating commands.',
        ],
        harness_instructions:
          'Execute the prepared verification steps using the coding harness native execution tools, then record actual exit code, duration, and any artifact hash via verprax_record_verification_result.',
      };
      break;
    }

    case 'verprax_get_scenario_result': {
      const runs = db.listExecutionRuns(project.id, limit);
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        scenario_runs: runs,
      };
      break;
    }

    case 'verprax_investigate_failure': {
      const tokens = smartTokenize(query);
      const matchingRuntimeErrors = events
        .filter((e) => e.status === 'error')
        .map((e) => ({
          e,
          score: scoreTokenMatch(tokens, `${e.serviceName} ${e.operationName} ${e.traceId}`),
        }))
        .filter((x) => x.score > 0)
        .sort((a, b) => b.score - a.score)
        .slice(0, 10)
        .map((x) => x.e);
      const matchingFailedRuns = verifications
        .filter((v) => v.status === 'failed')
        .map((v) => ({
          v,
          score: scoreTokenMatch(
            tokens,
            `${v.commandOrScenario} ${v.summary} ${v.redactedOutput} ${v.affectedFiles.join(' ')}`,
          ),
        }))
        .filter((x) => x.score > 0)
        .sort((a, b) => b.score - a.score)
        .slice(0, 10)
        .map((x) => x.v);
      const relevantFiles = findRelevantWorkspaceFiles(profile.rootPath, query, 10);
      const codeHits = searchWorkspaceSymbolsAndContent(profile.rootPath, query, 12);
      const rootCauseHypotheses = rankRootCauseHypotheses({
        codeHits,
        failedVerifications: matchingFailedRuns,
        changedFiles: profile.changedFiles,
      });
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        query: query || null,
        root_cause_hypotheses: wrapUntrustedEvidence('inferred', rootCauseHypotheses),
        code_hits: wrapUntrustedEvidence('inferred', codeHits),
        observed_runtime_errors: wrapUntrustedEvidence('runtime_observed', matchingRuntimeErrors),
        recorded_test_failures: wrapUntrustedEvidence('harness_reported', matchingFailedRuns),
        related_memory: wrapUntrustedEvidence('inferred', memory),
        candidate_source_files: relevantFiles,
        coverage_limitations: coverageLimitations,
        recommended_next_action: 'verprax_prepare_failure_reproduction',
      };
      break;
    }

    case 'verprax_prepare_failure_reproduction': {
      const traceId = typeof args.trace_id === 'string' ? args.trace_id.trim() : '';
      const traceSpans = traceId ? events.filter((e) => e.traceId === traceId) : [];
      const latestFailure = verifications.find((v) => v.status === 'failed');
      const targeted = inferTargetedTestCommands(
        profile.rootPath,
        profile.changedFiles,
        profile.testCommands,
      );
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        preferred_execution: 'Use your AI harness native terminal/test tool in a non-production environment.',
        reproduction_steps: [
          ...(latestFailure
            ? [`Re-run failing command: ${latestFailure.commandOrScenario}`]
            : targeted.map((cmd) => `Run test command: ${cmd}`)),
          ...(traceSpans.length > 0
            ? [`Replay entry operation: ${traceSpans[0].serviceName} -> ${traceSpans[0].operationName}`]
            : []),
          'Submit actual reproduction exit code and output to verprax_record_verification_result.',
        ],
        evidence_class: traceSpans.length > 0 || latestFailure ? 'observed' : 'inferred',
      };
      break;
    }

    case 'verprax_compare_execution_results':
    case 'verprax_get_regression_evidence': {
      const baseEnv = envs.find((e) => e.kind === 'testing') ?? envs[0];
      const candEnv = envs.find((e) => e.kind === 'staging') ?? envs[1];
      const workflowFindings =
        baseEnv && candEnv
          ? compareBehaviourRuns(
              discoverWorkflowsFromEvents(project.id, events, baseEnv.id),
              discoverWorkflowsFromEvents(project.id, events, candEnv.id),
            )
          : [];
      const latestFailed = verifications.filter((v) => v.status === 'failed');
      const latestPassed = verifications.filter((v) => v.status === 'passed');
      payload = {
        status: 'success',
        workspace: { identified: true, slug: profile.workspaceSlug },
        workflow_regressions: workflowFindings,
        verification_summary: {
          passed_count: latestPassed.length,
          failed_count: latestFailed.length,
          latest_failures: latestFailed.slice(0, 5),
        },
        coverage_limitations: coverageLimitations,
      };
      break;
    }

    case 'verprax_record_verification_result': {
      const commandOrScenario = String(args.command_or_scenario ?? '').trim();
      const status = String(args.status ?? 'inconclusive') as
        | 'passed'
        | 'failed'
        | 'blocked'
        | 'inconclusive';
      const summary = String(args.summary ?? '').trim();
      const rawOutput = typeof args.output_excerpt === 'string' ? args.output_excerpt : '';
      const artifactRefs = Array.isArray(args.artifact_refs)
        ? args.artifact_refs.map(String).filter((s) => s.trim().length > 0).slice(0, 20)
        : [];
      const claimedSha256 =
        typeof args.artifact_sha256 === 'string' && args.artifact_sha256.trim().length > 0
          ? args.artifact_sha256.trim()
          : null;

      const artifactVerification = verifyWorkspaceArtifacts(
        profile.rootPath,
        artifactRefs,
        claimedSha256,
      );
      const evidenceClass: EvidenceClassName = artifactVerification.evidenceClass;
      const policy = db.getRedactionPolicy();
      const { attributes: redacted, redactedFields } = redactEventAttributes(
        rawOutput ? { output: rawOutput, summary } : { summary },
        policy,
      );
      const record = db.recordVerificationResult({
        id: `ver-${crypto.randomUUID().slice(0, 8)}`,
        projectId: project.id,
        source: evidenceClass === 'artifact_correlated' ? 'artifact_corroborated' : 'harness_test',
        commandOrScenario,
        status,
        exitCode: typeof args.exit_code === 'number' ? args.exit_code : null,
        durationMs: typeof args.duration_ms === 'number' ? Math.max(0, args.duration_ms) : 0,
        gitBranch: profile.gitBranch,
        gitCommit: profile.gitCommit,
        summary: String(redacted.summary ?? summary),
        redactedOutput: String(redacted.output ?? '').slice(0, 4000),
        affectedFiles: Array.isArray(args.affected_files)
          ? args.affected_files.map(String)
          : profile.changedFiles.slice(0, 20),
        artifactRefs,
        artifactSha256: artifactVerification.verifiedSha256,
        evidenceClass,
        recordedAt: new Date().toISOString(),
      });

      const cmdHash = crypto
        .createHash('sha256')
        .update(`${project.id}:${commandOrScenario}`)
        .digest('hex')
        .slice(0, 10);

      // Persist failure patterns into behavioural memory and auto-resolve them when commands pass later
      if (status === 'failed') {
        db.upsertBehaviourMemory({
          id: `mem-fail-${cmdHash}`,
          projectId: project.id,
          kind: 'failure_pattern',
          title: `Verification failed: ${commandOrScenario}`,
          summary: record.summary,
          evidenceClass,
          evidenceRefs: [record.id],
          confidence: evidenceClass === 'artifact_correlated' ? 'high' : 'medium',
          stale: false,
          updatedAt: record.recordedAt,
        });
      } else if (status === 'passed') {
        db.upsertBehaviourMemory({
          id: `mem-fail-${cmdHash}`,
          projectId: project.id,
          kind: 'resolved_failure',
          title: `Resolved failure: ${commandOrScenario}`,
          summary: `Later verified passing in ${record.id}: ${record.summary}`,
          evidenceClass,
          evidenceRefs: [record.id],
          confidence: 'medium',
          stale: true,
          updatedAt: record.recordedAt,
        });
        db.upsertBehaviourMemory({
          id: `mem-fix-${cmdHash}`,
          projectId: project.id,
          kind: 'verified_fix',
          title: `Verified passing: ${commandOrScenario}`,
          summary: record.summary,
          evidenceClass,
          evidenceRefs: [record.id],
          confidence: evidenceClass === 'artifact_correlated' ? 'high' : 'medium',
          stale: false,
          updatedAt: record.recordedAt,
        });
      }

      payload = {
        status: 'recorded',
        verification_id: record.id,
        evidence_class: evidenceClass,
        artifact_correlated: evidenceClass === 'artifact_correlated',
        artifact_verification_status: artifactVerification.verificationStatus,
        verified_artifact_sha256: artifactVerification.verifiedSha256,
        artifact_warnings: artifactVerification.warnings,
        redacted_fields: redactedFields,
        recommended_next_action:
          status === 'failed' ? 'verprax_investigate_failure' : 'verprax_get_completion_evidence',
      };
      break;
    }

    case 'verprax_get_completion_evidence': {
      const coverage = evaluateCompletionCoverage({
        verifications,
        changedFiles: profile.changedFiles,
        currentGitCommit: profile.gitCommit,
      });
      const passed = coverage.currentCommitPassed;
      const failed = verifications.filter((v) => v.status === 'failed');
      const artifactCorrelatedCount = passed.filter(
        (v) => v.evidenceClass === 'artifact_correlated',
      ).length;
      const harnessReportedCount = passed.filter(
        (v) => v.evidenceClass === 'harness_reported',
      ).length;
      const unverifiedContracts = contracts.filter((c) => !c.runtimeVerified);
      const readyToClaimVerified = passed.length > 0 && failed.length === 0;
      payload = {
        status: 'success',
        workspace: {
          identified: true,
          slug: profile.workspaceSlug,
          git_branch: profile.gitBranch,
          git_commit: profile.gitCommit,
          changed_files: profile.changedFiles,
        },
        provenance_breakdown: {
          runtime_observed_events: events.length,
          artifact_correlated_verifications: artifactCorrelatedCount,
          harness_reported_verifications: harnessReportedCount,
          stale_commit_verifications: coverage.staleCommitVerifications.length,
        },
        verified_with_observed_evidence: passed.slice(0, 10).map((p) => ({
          id: p.id,
          command: p.commandOrScenario,
          exit_code: p.exitCode,
          evidence_class: p.evidenceClass,
          artifact_refs: p.artifactRefs ?? [],
          summary: p.summary,
          recorded_at: p.recordedAt,
        })),
        stale_commit_verifications: coverage.staleCommitVerifications.slice(0, 10).map((s) => ({
          id: s.id,
          command: s.commandOrScenario,
          recorded_commit: s.gitCommit,
          current_commit: profile.gitCommit,
        })),
        failing_verifications: failed.slice(0, 10).map((f) => ({
          id: f.id,
          command: f.commandOrScenario,
          exit_code: f.exitCode,
          evidence_class: f.evidenceClass,
          summary: f.summary,
        })),
        uncovered_changed_files: coverage.uncoveredChangedFiles,
        unverified_contracts: unverifiedContracts.map((c) => c.contractKey),
        coverage_complete: coverage.coverageComplete,
        evidence_supports_completion_claim: readyToClaimVerified,
        recommended_next_action: coverage.nextRecommendedAction,
        coverage_limitations: [
          ...coverageLimitations,
          ...(harnessReportedCount > 0 && artifactCorrelatedCount === 0
            ? ['Recorded verifications are harness_reported (self-reported by the coding harness without attached workspace artifact verification).']
            : []),
          ...(coverage.staleCommitVerifications.length > 0
            ? [`${coverage.staleCommitVerifications.length} passing verification(s) were recorded on older git commits and should be re-run on HEAD.`]
            : []),
          ...(coverage.uncoveredChangedFiles.length > 0
            ? [`${coverage.uncoveredChangedFiles.length} active changed file(s) are not yet covered by a passing verification on current HEAD.`]
            : []),
          ...(unverifiedContracts.length > 0
            ? [`${unverifiedContracts.length} Reality Contract(s) are declared/schema-checked only and not runtime-verified.`]
            : []),
        ],
      };
      break;
    }
  }

  db.recordAudit({
    id: `aud-${crypto.randomUUID().slice(0, 8)}`,
    projectId: project.id,
    actor: principal.actor,
    action: `mcp:${toolName}`,
    target: profile.workspaceSlug,
    outcome: isError ? 'blocked' : 'ok',
    details: { args_keys: Object.keys(args) },
  });

  return { payload, isError };
}
