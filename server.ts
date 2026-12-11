import crypto from 'node:crypto';
import path from 'node:path';
import express from 'express';
import { createServer as createViteServer } from 'vite';
import {
  createAuthMiddleware,
  generateApiToken,
  hashPassword,
  isEnvPasscodeConfigured,
  issueSessionToken,
  verifyAdminCredential,
  type AuthedRequest,
} from './server/auth';
import { VerpraxDatabase, type StoredScenario } from './server/db';
import { executeRealHttpReplay, executeRealHttpScenario } from './server/executor';
import {
  DEFAULT_MCP_PROTOCOL_VERSION,
  handleMcpHttpRequest,
  McpSessionStore,
  SUPPORTED_MCP_PROTOCOL_VERSIONS,
} from './server/mcp';
import { parseAndRedactTelemetryPayload } from './server/otlp';
import type { EnvironmentKind, RedactionPolicy, ScenarioCategory } from './src/engine/types';
import {
  assessCodeChangeImpact,
  buildBehaviourGraphFromEvents,
  compareBehaviourRuns,
  discoverWorkflowsFromEvents,
  proposeDeterministicScenariosForWorkflow,
  validateRealityContractYaml,
} from './src/engine/verpraxEngine';

export function createApp(dbPath?: string) {
  const db = new VerpraxDatabase(dbPath);
  const app = express();
  app.use(express.json({ limit: '4mb' }));

  const requireAuth = createAuthMiddleware(db);

  // Public health endpoint (also usable as a real allowlisted target for self-verification tests)
  app.get('/api/v1/health', (_req, res) => {
    res.json({
      service: 'Verprax',
      status: 'ok',
      storage: 'sqlite',
      otlp_endpoint: '/v1/traces',
      mcp_endpoint: '/mcp',
      timestamp: new Date().toISOString(),
    });
  });

  // Auth status & one-time first-run workspace claim
  app.get('/api/v1/auth/status', (_req, res) => {
    const envConfigured = isEnvPasscodeConfigured();
    const admin = db.getAdminAuth();
    res.json({
      initialized: envConfigured || Boolean(admin),
      mode: envConfigured ? 'env_passcode' : admin ? 'claimed_password' : 'unclaimed_first_run',
      adminEmail: admin?.admin_email ?? null,
    });
  });

  app.post('/api/v1/auth/claim', (req, res) => {
    if (isEnvPasscodeConfigured() || db.getAdminAuth()) {
      res.status(409).json({ error: 'already_claimed', message: 'Workspace admin is already configured.' });
      return;
    }
    const email = String(req.body?.email ?? '').trim();
    const password = String(req.body?.password ?? '');
    if (!email || !email.includes('@')) {
      res.status(400).json({ error: 'invalid_email', message: 'A valid admin email is required.' });
      return;
    }
    if (password.length < 8) {
      res.status(400).json({ error: 'weak_password', message: 'Admin password must be at least 8 characters.' });
      return;
    }
    const ok = db.claimAdminAuth(email, hashPassword(password));
    if (!ok) {
      res.status(409).json({ error: 'already_claimed', message: 'Workspace admin was already claimed.' });
      return;
    }
    const token = issueSessionToken(email);
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: null,
      actor: email,
      action: 'auth:claim_workspace',
      target: 'workspace',
      outcome: 'ok',
      details: {},
    });
    res.status(201).json({ token, actor: email });
  });

  app.post('/api/v1/auth/login', (req, res) => {
    const password = String(req.body?.password ?? '');
    const check = verifyAdminCredential(db, password);
    if (!check.ok) {
      res.status(401).json({ error: 'invalid_credentials', message: 'Invalid workspace credentials.' });
      return;
    }
    const token = issueSessionToken(check.actor);
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: null,
      actor: check.actor,
      action: 'auth:login',
      target: 'workspace',
      outcome: 'ok',
      details: {},
    });
    res.json({ token, actor: check.actor });
  });

  // API Tokens (for real OTLP exporters & MCP coding agents)
  app.get('/api/v1/tokens', requireAuth, (_req, res) => {
    res.json({ tokens: db.listApiTokens() });
  });

  app.post('/api/v1/tokens', requireAuth, (req: AuthedRequest, res) => {
    const name = String(req.body?.name ?? '').trim();
    if (!name) {
      res.status(400).json({ error: 'validation', message: 'Token name is required.' });
      return;
    }
    const projectId = req.body?.projectId ? String(req.body.projectId) : null;
    const scopes = Array.isArray(req.body?.scopes)
      ? req.body.scopes.map(String)
      : ['ingest', 'mcp', 'read'];
    const { rawToken, prefix, tokenHash } = generateApiToken();
    const record = db.createApiToken({
      id: `tok-${crypto.randomUUID().slice(0, 8)}`,
      name,
      prefix,
      tokenHash,
      scopes,
      projectId,
    });
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId,
      actor: req.principal!.actor,
      action: 'token:create',
      target: record.name,
      outcome: 'ok',
      details: { scopes },
    });
    res.status(201).json({ token: record, rawToken });
  });

  app.delete('/api/v1/tokens/:id', requireAuth, (req: AuthedRequest, res) => {
    const revoked = db.revokeApiToken(String(req.params.id));
    if (!revoked) {
      res.status(404).json({ error: 'not_found', message: 'Token not found or already revoked.' });
      return;
    }
    res.json({ revoked: true });
  });

  // Projects & Environments
  app.get('/api/v1/projects', requireAuth, (_req, res) => {
    res.json({
      projects: db.listProjects(),
      environments: db.listEnvironments(),
    });
  });

  app.post('/api/v1/projects', requireAuth, (req: AuthedRequest, res) => {
    const name = String(req.body?.name ?? '').trim();
    const rawSlug = String(req.body?.slug ?? '').trim();
    const slug = (rawSlug || name.toLowerCase().replace(/[^a-z0-9]+/g, '-')).replace(/^-|-$/g, '');
    if (!name || !slug) {
      res.status(400).json({ error: 'validation', message: 'Project name and slug are required.' });
      return;
    }
    if (db.getProjectBySlug(slug)) {
      res.status(409).json({ error: 'conflict', message: `Project slug '${slug}' already exists.` });
      return;
    }
    const languages = Array.isArray(req.body?.languages)
      ? req.body.languages.map(String).filter(Boolean)
      : ['Rust'];
    const retentionDays = Math.min(Math.max(Number(req.body?.retentionDays ?? 90) || 90, 7), 3650);
    const allowedReplayHosts = Array.isArray(req.body?.allowedReplayHosts)
      ? req.body.allowedReplayHosts.map((h: unknown) => String(h).trim().toLowerCase()).filter(Boolean)
      : [];

    const project = db.createProject({
      id: `proj-${crypto.randomUUID().slice(0, 8)}`,
      slug,
      name,
      repositoryUrl: String(req.body?.repositoryUrl ?? '').trim() || 'unlinked',
      languages,
      retentionDays,
      allowedReplayHosts,
    });

    const defaultEnvs = [
      db.createEnvironment({ id: `env-${crypto.randomUUID().slice(0, 8)}`, projectId: project.id, name: 'test', kind: 'testing' }),
      db.createEnvironment({ id: `env-${crypto.randomUUID().slice(0, 8)}`, projectId: project.id, name: 'staging', kind: 'staging' }),
      db.createEnvironment({ id: `env-${crypto.randomUUID().slice(0, 8)}`, projectId: project.id, name: 'production', kind: 'production' }),
    ];

    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: project.id,
      actor: req.principal!.actor,
      action: 'project:create',
      target: project.slug,
      outcome: 'ok',
      details: {},
    });

    res.status(201).json({ project, environments: defaultEnvs });
  });

  app.patch('/api/v1/projects/:id/allowlist', requireAuth, (req, res) => {
    const hosts = Array.isArray(req.body?.allowedReplayHosts)
      ? req.body.allowedReplayHosts.map(String)
      : [];
    const updated = db.updateProjectAllowedHosts(String(req.params.id), hosts);
    if (!updated) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    res.json({ project: updated });
  });

  app.delete('/api/v1/projects/:id', requireAuth, (req: AuthedRequest, res) => {
    const ok = db.deleteProject(String(req.params.id));
    if (!ok) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: null,
      actor: req.principal!.actor,
      action: 'project:delete',
      target: String(req.params.id),
      outcome: 'ok',
      details: {},
    });
    res.json({ deleted: true });
  });

  app.post('/api/v1/projects/:id/environments', requireAuth, (req, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const name = String(req.body?.name ?? '').trim();
    const kind = String(req.body?.kind ?? 'testing') as EnvironmentKind;
    const validKinds = new Set(['local', 'development', 'testing', 'staging', 'production', 'custom']);
    if (!name || !validKinds.has(kind)) {
      res.status(400).json({ error: 'validation', message: 'Valid environment name and kind required.' });
      return;
    }
    try {
      const env = db.createEnvironment({
        id: `env-${crypto.randomUUID().slice(0, 8)}`,
        projectId: project.id,
        name,
        kind,
      });
      res.status(201).json({ environment: env });
    } catch {
      res.status(409).json({ error: 'conflict', message: `Environment '${name}' already exists in project.` });
    }
  });

  app.get('/api/v1/projects/:id/export', requireAuth, (req, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    res.json({
      exportedAt: new Date().toISOString(),
      project,
      environments: db.listEnvironments(project.id),
      events: db.listEvents(project.id, 5000),
      contracts: db.listContracts(project.id),
      scenarios: db.listScenarios(project.id),
      runs: db.listExecutionRuns(project.id, 500),
    });
  });

  // Real Project Workspace Snapshot
  app.get('/api/v1/projects/:id/workspace', requireAuth, (req, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const environments = db.listEnvironments(project.id);
    const events = db.listEvents(project.id);
    const contracts = db.listContracts(project.id);
    const scenarios = db.listScenarios(project.id);
    const runs = db.listExecutionRuns(project.id);
    const confirmedIds = db.getConfirmedWorkflowIds(project.id);
    const workflows = discoverWorkflowsFromEvents(project.id, events, undefined, new Set(confirmedIds));
    const graph = buildBehaviourGraphFromEvents(project.id, events, contracts);
    const testEnv = environments.find((e) => e.kind === 'testing');
    const stagingEnv = environments.find((e) => e.kind === 'staging');
    const findings =
      testEnv && stagingEnv
        ? compareBehaviourRuns(
            discoverWorkflowsFromEvents(project.id, events, testEnv.id),
            discoverWorkflowsFromEvents(project.id, events, stagingEnv.id),
          )
        : [];

    res.json({
      project,
      environments,
      events,
      workflows,
      graph,
      contracts,
      scenarios,
      runs,
      findings,
      redactionPolicy: db.getRedactionPolicy(),
    });
  });

  // Real OpenTelemetry OTLP/HTTP JSON Receiver (standard /v1/traces + project-scoped /ingest/otlp)
  app.post('/v1/traces', requireAuth, (req: AuthedRequest, res) => {
    const projectHeader = String(req.headers['x-verprax-project'] ?? req.query.project ?? '').trim();
    const envHeader = String(req.headers['x-verprax-environment'] ?? req.query.environment ?? 'test').trim();
    const project = projectHeader
      ? db.getProject(projectHeader) ?? db.getProjectBySlug(projectHeader)
      : req.principal?.projectScope
        ? db.getProject(req.principal.projectScope)
        : null;

    if (!project) {
      res.status(400).json({
        error: 'missing_project',
        message: 'Specify X-Verprax-Project header (slug or ID) or use a project-scoped API token.',
      });
      return;
    }

    const envs = db.listEnvironments(project.id);
    const env = envs.find((e) => e.id === envHeader || e.name === envHeader) ?? envs[0];
    if (!env) {
      res.status(400).json({ error: 'missing_environment', message: 'No matching environment found in project.' });
      return;
    }

    const parsed = parseAndRedactTelemetryPayload(project.id, env.id, req.body, db.getRedactionPolicy());
    const stored = db.insertEvents(parsed.events);
    res.status(200).json({
      project: project.slug,
      environment: env.name,
      accepted: stored.inserted,
      deduplicated: stored.deduplicated,
      redactedFields: parsed.redactedFieldCount,
      errors: parsed.errors,
    });
  });

  app.post('/api/v1/projects/:id/ingest/otlp', requireAuth, (req, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const envs = db.listEnvironments(project.id);
    const envRef = String(req.body?.environmentId ?? req.body?.environment_id ?? '').trim();
    const env = envs.find((e) => e.id === envRef || e.name === envRef) ?? envs[0];
    if (!env) {
      res.status(400).json({ error: 'missing_environment', message: 'Target environment not found.' });
      return;
    }

    const parsed = parseAndRedactTelemetryPayload(project.id, env.id, req.body, db.getRedactionPolicy());
    if (parsed.events.length === 0 && parsed.errors.length > 0) {
      res.status(400).json({ error: 'invalid_telemetry', errors: parsed.errors });
      return;
    }

    const stored = db.insertEvents(parsed.events);
    res.status(201).json({
      accepted: stored.inserted,
      deduplicated: stored.deduplicated,
      redactedFields: parsed.redactedFieldCount,
      errors: parsed.errors,
    });
  });

  // Workflows confirmation
  app.post('/api/v1/projects/:id/workflows/:wfId/confirm', requireAuth, (req, res) => {
    const confirmed = db.toggleConfirmedWorkflow(String(req.params.id), String(req.params.wfId));
    res.json({ confirmed });
  });

  // Reality Contracts
  app.post('/api/v1/projects/:id/contracts', requireAuth, (req, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const rawYaml = String(req.body?.rawYaml ?? '');
    const report = validateRealityContractYaml(rawYaml);
    const contractId = String(req.body?.id ?? '').trim() || `ctr-${crypto.randomUUID().slice(0, 8)}`;
    const saved = db.upsertContract({
      id: contractId,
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
    res.status(201).json({ contract: saved, validation: report });
  });

  // Scenarios (Create, Propose, Approve, REAL HTTP Execute)
  app.post('/api/v1/projects/:id/scenarios', requireAuth, (req, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const title = String(req.body?.title ?? '').trim();
    const targetUrl = String(req.body?.targetUrl ?? '').trim();
    const targetEnvironmentId = String(req.body?.targetEnvironmentId ?? '').trim();
    if (!title || !targetUrl || !targetEnvironmentId) {
      res.status(400).json({ error: 'validation', message: 'title, targetUrl, and targetEnvironmentId are required.' });
      return;
    }

    const scn: StoredScenario = {
      id: `scn-${crypto.randomUUID().slice(0, 8)}`,
      projectId: project.id,
      title,
      category: String(req.body?.category ?? 'normal_operation') as ScenarioCategory,
      sourceWorkflow: String(req.body?.sourceWorkflow ?? 'Manual Definition'),
      targetEnvironmentId,
      riskLevel: (req.body?.riskLevel === 'high' || req.body?.riskLevel === 'low' ? req.body.riskLevel : 'medium'),
      approved: false,
      evidenceClass: 'declared',
      steps: [`${String(req.body?.httpMethod ?? 'GET').toUpperCase()} ${targetUrl}`],
      assertions: [
        `HTTP status == ${Number(req.body?.expectedStatus ?? 200)}`,
        `Latency <= ${Number(req.body?.maxLatencyMs ?? 2000)}ms`,
        ...(req.body?.expectedBodySubstring ? [`Body contains "${String(req.body.expectedBodySubstring)}"`] : []),
      ],
      prohibitedSideEffects: req.body?.prohibitedBodySubstring
        ? [`Body must not contain "${String(req.body.prohibitedBodySubstring)}"`]
        : ['No unredacted secrets in response'],
      httpMethod: String(req.body?.httpMethod ?? 'GET').toUpperCase(),
      targetUrl,
      requestHeaders: typeof req.body?.requestHeaders === 'object' && req.body.requestHeaders ? req.body.requestHeaders : {},
      requestBody: String(req.body?.requestBody ?? ''),
      expectedStatus: Number(req.body?.expectedStatus ?? 200) || 200,
      maxLatencyMs: Math.max(50, Number(req.body?.maxLatencyMs ?? 2000) || 2000),
      expectedBodySubstring: String(req.body?.expectedBodySubstring ?? ''),
      prohibitedBodySubstring: String(req.body?.prohibitedBodySubstring ?? ''),
    };

    const saved = db.insertScenario(scn);
    res.status(201).json({ scenario: saved });
  });

  app.post('/api/v1/projects/:id/scenarios/propose', requireAuth, (req, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const targetEnv = db.listEnvironments(project.id).find((e) => e.kind !== 'production');
    if (!targetEnv) {
      res.status(400).json({ error: 'no_sandbox', message: 'No non-production environment exists for scenario proposals.' });
      return;
    }
    const workflowId = String(req.body?.workflowId ?? '');
    const targetBaseUrl = String(req.body?.baseUrl ?? '').trim();
    const workflows = discoverWorkflowsFromEvents(project.id, db.listEvents(project.id));
    const wf = workflows.find((w) => w.id === workflowId);
    if (!wf) {
      res.status(404).json({ error: 'not_found', message: 'Workflow not found.' });
      return;
    }
    const baseProposals = proposeDeterministicScenariosForWorkflow(wf, targetEnv.id);
    const created: StoredScenario[] = [];
    for (const p of baseProposals) {
      const saved = db.insertScenario({
        ...p,
        id: `scn-${crypto.randomUUID().slice(0, 8)}`,
        httpMethod: 'GET',
        targetUrl: targetBaseUrl || 'http://127.0.0.1:3000/api/v1/health',
        requestHeaders: {},
        requestBody: '',
        expectedStatus: 200,
        maxLatencyMs: Math.max(wf.p95DurationMs * 2, 1000),
        expectedBodySubstring: '',
        prohibitedBodySubstring: '',
      });
      created.push(saved);
    }
    res.status(201).json({ scenarios: created });
  });

  app.post('/api/v1/projects/:id/scenarios/:scenarioId/approve', requireAuth, (req: AuthedRequest, res) => {
    const ok = db.approveScenario(String(req.params.id), String(req.params.scenarioId));
    if (!ok) {
      res.status(404).json({ error: 'not_found', message: 'Scenario not found.' });
      return;
    }
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: String(req.params.id),
      actor: req.principal!.actor,
      action: 'scenario:approve',
      target: String(req.params.scenarioId),
      outcome: 'ok',
      details: {},
    });
    res.json({ approved: true });
  });

  app.post('/api/v1/projects/:id/scenarios/:scenarioId/run', requireAuth, async (req: AuthedRequest, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const scenario = db.getScenario(project.id, String(req.params.scenarioId));
    if (!scenario) {
      res.status(404).json({ error: 'not_found', message: 'Scenario not found.' });
      return;
    }
    const env = db.listEnvironments(project.id).find((e) => e.id === scenario.targetEnvironmentId);
    if (!env) {
      res.status(400).json({ error: 'missing_env', message: 'Target environment not found.' });
      return;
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

    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: project.id,
      actor: req.principal!.actor,
      action: 'scenario:execute',
      target: scenario.title,
      outcome: outcome.run.status,
      details: { url: scenario.targetUrl, httpStatus: outcome.httpStatus ?? null },
    });

    res.json(outcome);
  });

  // REAL HTTP Reality Replay
  app.post('/api/v1/projects/:id/replay', requireAuth, async (req: AuthedRequest, res) => {
    const project = db.getProject(String(req.params.id));
    if (!project) {
      res.status(404).json({ error: 'not_found', message: 'Project not found.' });
      return;
    }
    const targetEnvId = String(req.body?.targetEnvironmentId ?? '');
    const env = db.listEnvironments(project.id).find((e) => e.id === targetEnvId);
    if (!env) {
      res.status(400).json({ error: 'missing_env', message: 'Replay target environment not found.' });
      return;
    }

    const outcome = await executeRealHttpReplay({
      projectId: project.id,
      sourceTraceId: String(req.body?.sourceTraceId ?? 'manual-replay'),
      method: String(req.body?.method ?? 'GET'),
      targetUrl: String(req.body?.targetUrl ?? ''),
      environment: env,
      allowedReplayHosts: project.allowedReplayHosts,
      redactionPolicy: db.getRedactionPolicy(),
    });

    db.insertExecutionRun(outcome.run);
    if (outcome.observedEvents.length > 0) {
      db.insertEvents(outcome.observedEvents);
    }
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: project.id,
      actor: req.principal!.actor,
      action: 'replay:execute',
      target: String(req.body?.sourceTraceId ?? ''),
      outcome: outcome.run.status,
      details: { env: env.name, targetUrl: String(req.body?.targetUrl ?? '') },
    });

    res.json(outcome);
  });

  // Behaviour Comparison & Change Impact API
  app.post('/api/v1/projects/:id/compare', requireAuth, (req, res) => {
    const projectId = String(req.params.id);
    const baselineEnvId = String(req.body?.baselineEnvId ?? '');
    const candidateEnvId = String(req.body?.candidateEnvId ?? '');
    const events = db.listEvents(projectId);
    const base = discoverWorkflowsFromEvents(projectId, events, baselineEnvId);
    const cand = discoverWorkflowsFromEvents(projectId, events, candidateEnvId);
    res.json({ findings: compareBehaviourRuns(base, cand) });
  });

  app.post('/api/v1/projects/:id/assess-change', requireAuth, (req, res) => {
    const projectId = String(req.params.id);
    const changeRef = String(req.body?.changeRef ?? 'HEAD');
    const changedServices = Array.isArray(req.body?.changedServices)
      ? req.body.changedServices.map(String)
      : [];
    const workflows = discoverWorkflowsFromEvents(projectId, db.listEvents(projectId));
    const contracts = db.listContracts(projectId);
    res.json({ assessment: assessCodeChangeImpact(changeRef, changedServices, workflows, contracts) });
  });

  // Redaction Policy & Audit Logs
  app.put('/api/v1/policies/redaction', requireAuth, (req: AuthedRequest, res) => {
    const raw = req.body as Partial<RedactionPolicy>;
    const next: RedactionPolicy = {
      blockedKeys: Array.isArray(raw.blockedKeys)
        ? Array.from(new Set(raw.blockedKeys.map((k) => String(k).trim().toLowerCase()).filter(Boolean)))
        : db.getRedactionPolicy().blockedKeys,
      redactEmails: Boolean(raw.redactEmails ?? true),
      redactBearerTokens: Boolean(raw.redactBearerTokens ?? true),
    };
    db.saveRedactionPolicy(next);
    db.recordAudit({
      id: `aud-${crypto.randomUUID().slice(0, 8)}`,
      projectId: null,
      actor: req.principal!.actor,
      action: 'policy:update_redaction',
      target: 'workspace',
      outcome: 'ok',
      details: { blockedKeysCount: next.blockedKeys.length },
    });
    res.json({ redactionPolicy: next });
  });

  app.get('/api/v1/audit', requireAuth, (_req, res) => {
    res.json({ auditLogs: db.listAuditLogs(200) });
  });

  // Public MCP discovery manifest (no secrets)
  app.get('/.well-known/mcp.json', (req, res) => {
    const proto = String(req.headers['x-forwarded-proto'] ?? req.protocol ?? 'http').split(',')[0].trim();
    const host = String(req.headers['x-forwarded-host'] ?? req.headers.host ?? '127.0.0.1:3000').split(',')[0].trim();
    res.json({
      name: 'verprax-mcp-server',
      version: '0.2.0',
      mode: 'headless_local_first',
      primaryTransport: 'stdio',
      serverInstructionsSupported: true,
      zeroLoginLocalStdio: true,
      description: 'Universal Autonomous Runtime Behaviour Intelligence MCP Server for AI coding harnesses.',
      protocolVersions: SUPPORTED_MCP_PROTOCOL_VERSIONS,
      transports: {
        stdio: {
          command: 'verprax',
          args: ['serve', '--transport', 'stdio'],
          nodeDevCommand: 'npm',
          nodeDevArgs: ['run', '--silent', 'mcp:stdio'],
        },
        streamableHttp: {
          endpoint: `${proto}://${host}/mcp`,
          methods: ['POST', 'GET', 'DELETE'],
          auth: { type: 'bearer_optional_local', header: 'Authorization' },
        },
      },
      otlpTracesEndpoint: `${proto}://${host}/v1/traces`,
    });
  });

  // Safe Origin helper for MCP Streamable HTTP (same-origin + localhost developer harnesses; never wildcard *)
  const mcpSessions = new McpSessionStore();

  const resolveMcpAuth: express.RequestHandler = (req: AuthedRequest, res, next) => {
    const authHeader = String(req.headers.authorization ?? '').trim();
    if (authHeader) {
      requireAuth(req, res, next);
      return;
    }
    const authConfigured = isEnvPasscodeConfigured() || Boolean(db.getAdminAuth());
    if (authConfigured) {
      res.setHeader('WWW-Authenticate', 'Bearer realm="Verprax MCP"');
      res.status(401).json({
        error: 'unauthorized',
        message: 'Provide Authorization: Bearer <token> for claimed/remote MCP endpoints.',
      });
      return;
    }
    // Zero-touch local-first headless MCP mode when no admin passcode is configured
    req.principal = {
      kind: 'session',
      actor: 'local-harness',
      scopes: ['mcp', 'read'],
      projectScope: null,
    };
    next();
  };

  const applySafeMcpCors = (req: express.Request, res: express.Response): boolean => {
    const origin = req.headers.origin;
    if (!origin) return true;
    try {
      const parsed = new URL(origin);
      const reqHost = String(req.headers['x-forwarded-host'] ?? req.headers.host ?? '')
        .split(',')[0]
        .trim()
        .toLowerCase();
      const originHost = parsed.host.toLowerCase();
      const isLocalDev =
        parsed.hostname === 'localhost' ||
        parsed.hostname === '127.0.0.1' ||
        parsed.hostname === '[::1]';
      const isSameHost = Boolean(reqHost) && originHost === reqHost;
      if (!isSameHost && !isLocalDev) {
        return false;
      }
      res.setHeader('Access-Control-Allow-Origin', origin);
      res.setHeader('Vary', 'Origin');
      res.setHeader('Access-Control-Allow-Methods', 'POST, GET, DELETE, OPTIONS');
      res.setHeader(
        'Access-Control-Allow-Headers',
        'Content-Type, Authorization, Accept, Mcp-Session-Id, MCP-Protocol-Version',
      );
      res.setHeader('Access-Control-Expose-Headers', 'Mcp-Session-Id, MCP-Protocol-Version');
      return true;
    } catch {
      return false;
    }
  };

  app.options('/mcp', (req, res) => {
    if (!applySafeMcpCors(req, res)) {
      res.status(403).json({ error: 'forbidden_origin' });
      return;
    }
    res.status(204).end();
  });

  // Universal MCP Streamable HTTP Endpoint (Spec 2025-06-18 / 2025-03-26 / 2024-11-05)
  app.post('/mcp', (req, res, next) => {
    if (!applySafeMcpCors(req, res)) {
      res.status(403).json({ error: 'forbidden_origin', message: 'Cross-origin request denied.' });
      return;
    }
    next();
  }, resolveMcpAuth, async (req: AuthedRequest, res) => {
    const incomingSessionId = req.headers['mcp-session-id']
      ? String(req.headers['mcp-session-id']).trim()
      : null;

    const outcome = await handleMcpHttpRequest(
      db,
      req.principal!,
      req.body,
      mcpSessions,
      incomingSessionId,
    );

    if (outcome.sessionId) {
      res.setHeader('Mcp-Session-Id', outcome.sessionId);
    } else if (incomingSessionId) {
      res.setHeader('Mcp-Session-Id', incomingSessionId);
    }
    res.setHeader(
      'MCP-Protocol-Version',
      outcome.protocolVersion ??
        String(req.headers['mcp-protocol-version'] ?? DEFAULT_MCP_PROTOCOL_VERSION),
    );

    if (outcome.httpStatus === 202 || outcome.body === null) {
      res.status(202).end();
      return;
    }

    res.status(outcome.httpStatus).json(outcome.body);
  });

  // Streamable HTTP SSE stream probe (used by VS Code, Claude Code, MCP SDK clients)
  app.get('/mcp', (req, res, next) => {
    if (!applySafeMcpCors(req, res)) {
      res.status(403).json({ error: 'forbidden_origin' });
      return;
    }
    next();
  }, resolveMcpAuth, (req: AuthedRequest, res) => {
    const accept = String(req.headers.accept ?? '');
    if (!accept.includes('text/event-stream')) {
      res.setHeader('Allow', 'POST, GET, DELETE, OPTIONS');
      res.status(405).json({
        error: 'method_not_allowed',
        message: 'Use POST /mcp for JSON-RPC 2.0 requests or GET /mcp with Accept: text/event-stream.',
      });
      return;
    }

    const incomingSessionId = req.headers['mcp-session-id']
      ? String(req.headers['mcp-session-id']).trim()
      : null;
    if (incomingSessionId && !mcpSessions.getOwned(incomingSessionId, req.principal!)) {
      res.status(404).json({ error: 'session_not_found', message: 'MCP session not found.' });
      return;
    }

    res.setHeader('Content-Type', 'text/event-stream');
    res.setHeader('Cache-Control', 'no-cache, no-transform');
    res.setHeader('Connection', 'keep-alive');
    res.setHeader('MCP-Protocol-Version', DEFAULT_MCP_PROTOCOL_VERSION);
    if (incomingSessionId) {
      res.setHeader('Mcp-Session-Id', incomingSessionId);
    }
    res.flushHeaders?.();
    res.write(': verprax-mcp-stream-ready\n\n');

    const heartbeat = setInterval(() => {
      if (!res.writableEnded) {
        res.write(': keepalive\n\n');
      }
    }, 25000);

    req.on('close', () => {
      clearInterval(heartbeat);
      if (!res.writableEnded) res.end();
    });
  });

  // Streamable HTTP Session Teardown
  app.delete('/mcp', (req, res, next) => {
    if (!applySafeMcpCors(req, res)) {
      res.status(403).json({ error: 'forbidden_origin' });
      return;
    }
    next();
  }, resolveMcpAuth, (req: AuthedRequest, res) => {
    const incomingSessionId = req.headers['mcp-session-id']
      ? String(req.headers['mcp-session-id']).trim()
      : null;
    if (incomingSessionId) {
      mcpSessions.deleteOwned(incomingSessionId, req.principal!);
    }
    res.status(204).end();
  });

  return { app, db };
}

async function startServer() {
  const { app } = createApp();
  const isProd = process.env.NODE_ENV === 'production';

  if (isProd) {
    const distDir = path.resolve(process.cwd(), 'dist');
    app.use(express.static(distDir));
    app.get('/{*splat}', (_req, res) => {
      res.sendFile(path.join(distDir, 'index.html'));
    });
  } else {
    const vite = await createViteServer({
      server: { middlewareMode: true },
      appType: 'spa',
    });
    app.use(vite.middlewares);
  }

  const port = Number(process.env.PORT ?? 3000);
  app.listen(port, '0.0.0.0', () => {
    console.log(`Verprax Platform listening on http://0.0.0.0:${port}`);
  });
}

const isDirectRun =
  process.argv[1] &&
  (process.argv[1].endsWith('server.ts') || process.argv[1].endsWith('server.js'));

if (isDirectRun) {
  startServer().catch((err) => {
    console.error('Failed to start Verprax server:', err);
    process.exit(1);
  });
}
