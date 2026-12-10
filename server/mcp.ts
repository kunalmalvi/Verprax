import crypto from 'node:crypto';
import type { AuthenticatedPrincipal } from './auth';
import type { VerpraxDatabase } from './db';
import { executeRealHttpScenario } from './executor';
import {
  assessCodeChangeImpact,
  buildBehaviourGraphFromEvents,
  compareBehaviourRuns,
  discoverWorkflowsFromEvents,
  MCP_TOOL_CATALOG,
  proposeDeterministicScenariosForWorkflow,
  validateRealityContractYaml,
} from '../src/engine/verpraxEngine';

interface JsonRpcRequest {
  jsonrpc: '2.0';
  id?: string | number | null;
  method: string;
  params?: Record<string, unknown>;
}

const MCP_PROMPTS = [
  {
    name: 'understand_project_before_edit',
    description: 'Inspect observed workflows, contracts, and failure history before modifying code.',
    arguments: [{ name: 'project_id', required: true }],
  },
  {
    name: 'investigate_observed_failure',
    description: 'Correlate error traces, dependency edges, and historical incidents for a failure.',
    arguments: [{ name: 'project_id', required: true }, { name: 'trace_id', required: true }],
  },
  {
    name: 'assess_proposed_change',
    description: 'Assess services impacted by a commit or branch against contracts and regressions.',
    arguments: [{ name: 'project_id', required: true }, { name: 'change_ref', required: true }],
  },
  {
    name: 'author_reality_contract',
    description: 'Draft and validate a verprax.reality.yaml behaviour contract from observed workflows.',
    arguments: [{ name: 'project_id', required: true }],
  },
];

export async function handleMcpJsonRpc(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  body: unknown,
): Promise<Record<string, unknown>> {
  if (!body || typeof body !== 'object') {
    return {
      jsonrpc: '2.0',
      id: null,
      error: { code: -32600, message: 'Invalid JSON-RPC 2.0 request body' },
    };
  }

  const req = body as JsonRpcRequest;
  const id = req.id ?? null;

  if (req.method === 'initialize') {
    return {
      jsonrpc: '2.0',
      id,
      result: {
        protocolVersion: '2025-03-26',
        serverInfo: { name: 'verprax-mcp-server', version: '0.1.0' },
        capabilities: {
          tools: { listChanged: false },
          resources: { subscribe: false, listChanged: false },
          prompts: { listChanged: false },
        },
        instructions:
          'Verprax Runtime Behaviour Intelligence MCP Server. Query real persisted runtime evidence, contracts, and comparisons before modifying code.',
      },
    };
  }

  if (req.method === 'tools/list') {
    return {
      jsonrpc: '2.0',
      id,
      result: {
        tools: MCP_TOOL_CATALOG.map((t) => ({
          name: t.name,
          description: t.description,
          inputSchema: {
            type: 'object',
            properties: {
              project_id: { type: 'string', description: 'Project ID or slug' },
              environment: { type: 'string', description: 'Optional environment name or ID' },
              trace_id: { type: 'string' },
              scenario_id: { type: 'string' },
              change_ref: { type: 'string' },
              changed_services: { type: 'array', items: { type: 'string' } },
              raw_yaml: { type: 'string' },
              limit: { type: 'integer', minimum: 1, maximum: 50 },
            },
          },
        })),
      },
    };
  }

  if (req.method === 'resources/list') {
    const projects = db.listProjects();
    const resources = projects.flatMap((p) => [
      { uri: `verprax://projects/${p.slug}/overview`, name: `${p.name} Overview`, mimeType: 'application/json' },
      { uri: `verprax://projects/${p.slug}/graph`, name: `${p.name} Behaviour Graph`, mimeType: 'application/json' },
      { uri: `verprax://projects/${p.slug}/contracts`, name: `${p.name} Reality Contracts`, mimeType: 'application/json' },
    ]);
    return { jsonrpc: '2.0', id, result: { resources } };
  }

  if (req.method === 'resources/read') {
    const uri = String(req.params?.uri ?? '');
    const match = uri.match(/^verprax:\/\/projects\/([^/]+)\/(overview|graph|contracts)$/);
    if (!match) {
      return { jsonrpc: '2.0', id, error: { code: -32602, message: `Unknown resource URI: ${uri}` } };
    }
    const [, slug, section] = match;
    const project = db.getProjectBySlug(slug);
    if (!project) {
      return { jsonrpc: '2.0', id, error: { code: -32004, message: `Project '${slug}' not found` } };
    }
    if (principal.projectScope && principal.projectScope !== project.id) {
      return { jsonrpc: '2.0', id, error: { code: -32003, message: 'Token not authorized for this project' } };
    }
    const events = db.listEvents(project.id);
    const contracts = db.listContracts(project.id);
    const data =
      section === 'overview'
        ? { project, environments: db.listEnvironments(project.id), eventsCount: events.length }
        : section === 'graph'
          ? buildBehaviourGraphFromEvents(project.id, events, contracts)
          : contracts;

    return {
      jsonrpc: '2.0',
      id,
      result: {
        contents: [{ uri, mimeType: 'application/json', text: JSON.stringify(data, null, 2) }],
      },
    };
  }

  if (req.method === 'prompts/list') {
    return { jsonrpc: '2.0', id, result: { prompts: MCP_PROMPTS } };
  }

  if (req.method === 'prompts/get') {
    const name = String(req.params?.name ?? '');
    const prompt = MCP_PROMPTS.find((p) => p.name === name);
    if (!prompt) {
      return { jsonrpc: '2.0', id, error: { code: -32602, message: `Unknown prompt: ${name}` } };
    }
    return {
      jsonrpc: '2.0',
      id,
      result: {
        description: prompt.description,
        messages: [
          {
            role: 'user',
            content: {
              type: 'text',
              text: `Use Verprax MCP tools (verprax_project_overview, verprax_get_system_map, verprax_list_contracts, verprax_assess_change) to ground your engineering work in real runtime evidence. Never assume uninstrumented behaviour is verified.`,
            },
          },
        ],
      },
    };
  }

  if (req.method === 'tools/call') {
    const toolName = String(req.params?.name ?? '');
    const args = (req.params?.arguments ?? {}) as Record<string, unknown>;
    const result = await invokeMcpTool(db, principal, toolName, args);
    return {
      jsonrpc: '2.0',
      id,
      result: {
        content: [{ type: 'text', text: JSON.stringify(result.payload, null, 2) }],
        structuredContent: result.payload,
        isError: result.isError,
      },
    };
  }

  return {
    jsonrpc: '2.0',
    id,
    error: { code: -32601, message: `Method not found: ${req.method}` },
  };
}

async function invokeMcpTool(
  db: VerpraxDatabase,
  principal: AuthenticatedPrincipal,
  toolName: string,
  args: Record<string, unknown>,
): Promise<{ payload: unknown; isError: boolean }> {
  const known = MCP_TOOL_CATALOG.find((t) => t.name === toolName);
  if (!known) {
    return { isError: true, payload: { error: 'unknown_tool', message: `Unknown MCP tool '${toolName}'.` } };
  }

  if (toolName === 'verprax_validate_contract') {
    const rawYaml = String(args.raw_yaml ?? '');
    return { isError: false, payload: validateRealityContractYaml(rawYaml) };
  }

  const projectRef = String(args.project_id ?? args.project ?? '').trim();
  const project = projectRef
    ? db.getProject(projectRef) ?? db.getProjectBySlug(projectRef)
    : db.listProjects()[0] ?? null;

  if (!project) {
    return {
      isError: true,
      payload: {
        error: 'project_not_found',
        message: 'No registered project matched project_id. Register a project first.',
      },
    };
  }

  if (principal.projectScope && principal.projectScope !== project.id) {
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: project.id,
      actor: principal.actor,
      action: `mcp:${toolName}`,
      target: project.slug,
      outcome: 'denied_project_isolation',
      details: {},
    });
    return {
      isError: true,
      payload: { error: 'forbidden', message: 'API token is scoped to a different project.' },
    };
  }

  const envs = db.listEnvironments(project.id);
  const events = db.listEvents(project.id);
  const contracts = db.listContracts(project.id);
  const scenarios = db.listScenarios(project.id);
  const confirmed = new Set(db.getConfirmedWorkflowIds(project.id));
  const workflows = discoverWorkflowsFromEvents(project.id, events, undefined, confirmed);
  const limit = Math.min(Math.max(Number(args.limit ?? 20) || 20, 1), 50);

  let payload: unknown;
  let isError = false;

  switch (toolName) {
    case 'verprax_project_overview':
      payload = {
        project,
        environments: envs,
        observed_spans: events.length,
        observed_traces: new Set(events.map((e) => e.traceId)).size,
        discovered_workflows: workflows.length,
        contracts: contracts.length,
        runtime_verified_contracts: contracts.filter((c) => c.runtimeVerified).length,
      };
      break;
    case 'verprax_search_behaviour': {
      const q = String(args.query ?? '').toLowerCase();
      payload = {
        project: project.slug,
        workflows: workflows
          .filter((w) => !q || w.name.toLowerCase().includes(q) || w.services.some((s) => s.toLowerCase().includes(q)))
          .slice(0, limit),
      };
      break;
    }
    case 'verprax_get_system_map':
      payload = buildBehaviourGraphFromEvents(project.id, events, contracts);
      break;
    case 'verprax_get_dependencies': {
      const graph = buildBehaviourGraphFromEvents(project.id, events, contracts);
      payload = {
        project: project.slug,
        edges: graph.edges.filter((e) => e.relation === 'CALLS' || e.relation === 'WRITES'),
      };
      break;
    }
    case 'verprax_search_traces': {
      const envFilter = String(args.environment ?? '').trim();
      const matchedEnv = envFilter
        ? envs.find((e) => e.id === envFilter || e.name === envFilter)
        : undefined;
      payload = {
        project: project.slug,
        environment: matchedEnv?.name ?? 'all',
        bounded_limit: limit,
        events: events
          .filter((e) => !matchedEnv || e.environmentId === matchedEnv.id)
          .slice(0, limit),
      };
      break;
    }
    case 'verprax_get_trace': {
      const traceId = String(args.trace_id ?? '');
      payload = {
        project: project.slug,
        trace_id: traceId,
        spans: events.filter((e) => e.traceId === traceId),
      };
      break;
    }
    case 'verprax_get_failure_history':
      payload = {
        project: project.slug,
        failures: events.filter((e) => e.status !== 'success').slice(0, limit),
      };
      break;
    case 'verprax_get_workflow':
      payload = { project: project.slug, workflows: workflows.slice(0, limit) };
      break;
    case 'verprax_list_contracts':
    case 'verprax_get_contract':
      payload = { project: project.slug, contracts };
      break;
    case 'verprax_list_scenarios':
    case 'verprax_get_scenario':
      payload = { project: project.slug, scenarios: scenarios.slice(0, limit) };
      break;
    case 'verprax_propose_scenarios': {
      const targetEnv = envs.find((e) => e.kind !== 'production') ?? envs[0];
      const proposals = targetEnv
        ? workflows.slice(0, 3).flatMap((w) => proposeDeterministicScenariosForWorkflow(w, targetEnv.id))
        : [];
      payload = { project: project.slug, proposed_unapproved: proposals };
      break;
    }
    case 'verprax_run_scenario': {
      const scenarioId = String(args.scenario_id ?? '');
      const scenario = scenarioId
        ? db.getScenario(project.id, scenarioId)
        : scenarios.find((s) => s.approved) ?? null;
      if (!scenario) {
        isError = true;
        payload = { error: 'scenario_not_found', message: 'No approved scenario found to execute.' };
        break;
      }
      const env = envs.find((e) => e.id === scenario.targetEnvironmentId);
      if (!env) {
        isError = true;
        payload = { error: 'environment_not_found', message: 'Scenario target environment missing.' };
        break;
      }
      const outcome = await executeRealHttpScenario({
        scenario,
        environment: env,
        allowedReplayHosts: project.allowedReplayHosts,
        redactionPolicy: db.getRedactionPolicy(),
      });
      db.insertExecutionRun(outcome.run);
      db.updateScenarioRunStatus(project.id, scenario.id, outcome.run.status);
      if (outcome.observedEvents.length > 0) {
        db.insertEvents(outcome.observedEvents);
      }
      if (outcome.run.status === 'passed') {
        db.markMatchingContractsVerified(project.id, true);
      }
      isError = outcome.run.status !== 'passed';
      payload = outcome.run;
      break;
    }
    case 'verprax_get_execution_result':
      payload = { project: project.slug, runs: db.listExecutionRuns(project.id, limit) };
      break;
    case 'verprax_assess_change': {
      const changeRef = String(args.change_ref ?? 'HEAD');
      const changedServices = Array.isArray(args.changed_services)
        ? args.changed_services.map(String)
        : Array.from(new Set(events.map((e) => e.serviceName)));
      payload = assessCodeChangeImpact(changeRef, changedServices, workflows, contracts);
      break;
    }
    case 'verprax_compare_behaviour':
    case 'verprax_get_regressions': {
      const baseEnv = envs.find((e) => e.kind === 'testing') ?? envs[0];
      const candEnv = envs.find((e) => e.kind === 'staging') ?? envs[1];
      const findings =
        baseEnv && candEnv
          ? compareBehaviourRuns(
              discoverWorkflowsFromEvents(project.id, events, baseEnv.id),
              discoverWorkflowsFromEvents(project.id, events, candEnv.id),
            )
          : [];
      payload = {
        project: project.slug,
        baseline_env: baseEnv?.name ?? null,
        candidate_env: candEnv?.name ?? null,
        findings,
      };
      break;
    }
    case 'verprax_get_verification_plan':
      payload = {
        project: project.slug,
        approved_scenarios_ready: scenarios.filter((s) => s.approved).map((s) => ({ id: s.id, title: s.title, url: s.targetUrl })),
        unverified_contracts: contracts.filter((c) => !c.runtimeVerified).map((c) => c.contractKey),
      };
      break;
    case 'verprax_get_instrumentation_status':
      payload = {
        project: project.slug,
        otlp_http_endpoint: '/v1/traces',
        canonical_ingest_endpoint: `/api/v1/projects/${project.id}/ingest/otlp`,
        total_events: events.length,
        redacted_fields_total: events.reduce((sum, e) => sum + (e.redactedFields?.length ?? 0), 0),
        services_observed: Array.from(new Set(events.map((e) => e.serviceName))),
      };
      break;
    case 'verprax_get_coverage':
      payload = {
        project: project.slug,
        contracts_total: contracts.length,
        contracts_runtime_verified: contracts.filter((c) => c.runtimeVerified).length,
        workflows_total: workflows.length,
        workflows_confirmed: workflows.filter((w) => w.confirmedByHuman).length,
      };
      break;
    case 'verprax_get_configuration':
      payload = {
        project: project.slug,
        allowed_replay_hosts: project.allowedReplayHosts,
        redaction_policy: db.getRedactionPolicy(),
      };
      break;
  }

  db.insertExecutionRun({
    id: `run-mcp-${crypto.randomUUID().slice(0, 8)}`,
    projectId: project.id,
    environmentId: envs[0]?.id ?? 'mcp',
    environmentName: 'mcp-streamable-http',
    runKind: 'mcp_tool',
    title: `MCP ${toolName}`,
    status: isError ? 'blocked' : 'passed',
    timestamp: new Date().toISOString(),
    durationMs: 1,
    summary: `Actor ${principal.actor} invoked ${toolName} on ${project.slug}.`,
    evidenceRefs: [],
  });

  db.recordAudit({
    id: `aud-${crypto.randomUUID().slice(0, 8)}`,
    projectId: project.id,
    actor: principal.actor,
    action: `mcp:${toolName}`,
    target: project.slug,
    outcome: isError ? 'error' : 'ok',
    details: { args_keys: Object.keys(args) },
  });

  return { payload, isError };
}
