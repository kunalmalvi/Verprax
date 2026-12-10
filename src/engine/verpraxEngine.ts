import type {
  BehaviourEdge,
  BehaviourFinding,
  BehaviourGraph,
  BehaviourNode,
  CanonicalEvent,
  ChangeAssessment,
  DiscoveredWorkflow,
  EnvironmentRecord,
  RealityContractRecord,
  RedactionPolicy,
  ScenarioCategory,
  ScenarioRecord,
} from './types';

export const DEFAULT_REDACTION_POLICY: RedactionPolicy = {
  blockedKeys: [
    'password',
    'passwd',
    'secret',
    'authorization',
    'cookie',
    'set-cookie',
    'api_key',
    'apikey',
    'access_token',
    'refresh_token',
    'private_key',
    'ssn',
    'credit_card',
  ],
  redactEmails: true,
  redactBearerTokens: true,
};

export interface RedactionResult {
  attributes: Record<string, string | number | boolean>;
  redactedFields: string[];
}

const BEARER_RE = /Bearer\s+[A-Za-z0-9\-._~+/]+=*/gi;
const JWT_RE = /eyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}/g;
const EMAIL_RE = /[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}/g;
const API_KEY_RE = /\b(?:sk|pk|ghp|AIza)[A-Za-z0-9_-]{10,}\b/g;

export function redactEventAttributes(
  raw: Record<string, string | number | boolean>,
  policy: RedactionPolicy = DEFAULT_REDACTION_POLICY,
): RedactionResult {
  const attributes: Record<string, string | number | boolean> = {};
  const redactedFields: string[] = [];

  for (const [key, value] of Object.entries(raw)) {
    const lower = key.toLowerCase();
    const keyBlocked = policy.blockedKeys.some((blocked) =>
      lower.includes(blocked.toLowerCase()),
    );

    if (keyBlocked) {
      attributes[key] = `[REDACTED:${lower}]`;
      redactedFields.push(key);
      continue;
    }

    if (typeof value === 'string') {
      let cleaned = value;
      let changed = false;

      if (policy.redactBearerTokens && BEARER_RE.test(cleaned)) {
        cleaned = cleaned.replace(BEARER_RE, '[REDACTED:bearer_token]');
        changed = true;
      }
      BEARER_RE.lastIndex = 0;

      if (JWT_RE.test(cleaned)) {
        cleaned = cleaned.replace(JWT_RE, '[REDACTED:jwt]');
        changed = true;
      }
      JWT_RE.lastIndex = 0;

      if (API_KEY_RE.test(cleaned)) {
        cleaned = cleaned.replace(API_KEY_RE, '[REDACTED:api_key]');
        changed = true;
      }
      API_KEY_RE.lastIndex = 0;

      if (policy.redactEmails && EMAIL_RE.test(cleaned)) {
        cleaned = cleaned.replace(EMAIL_RE, '[REDACTED:email]');
        changed = true;
      }
      EMAIL_RE.lastIndex = 0;

      if (changed) {
        redactedFields.push(key);
      }
      attributes[key] = cleaned;
    } else {
      attributes[key] = value;
    }
  }

  return { attributes, redactedFields };
}

export interface IngestionSummary {
  accepted: CanonicalEvent[];
  deduplicatedCount: number;
  redactedFieldCount: number;
  errors: string[];
}

export function ingestTelemetryBatch(
  existingEvents: CanonicalEvent[],
  incoming: CanonicalEvent[],
  policy: RedactionPolicy = DEFAULT_REDACTION_POLICY,
): IngestionSummary {
  const seen = new Set(
    existingEvents.map(
      (e) => `${e.projectId}:${e.environmentId}:${e.traceId}:${e.spanId}:${e.operationName}`,
    ),
  );

  const accepted: CanonicalEvent[] = [];
  let deduplicatedCount = 0;
  let redactedFieldCount = 0;
  const errors: string[] = [];

  for (const ev of incoming) {
    if (!ev.serviceName.trim() || !ev.operationName.trim()) {
      errors.push(`Event ${ev.eventId || 'unknown'} missing serviceName or operationName`);
      continue;
    }
    if (!ev.traceId.trim() || !ev.spanId.trim()) {
      errors.push(`Event ${ev.eventId || 'unknown'} missing traceId or spanId`);
      continue;
    }

    const dedupKey = `${ev.projectId}:${ev.environmentId}:${ev.traceId}:${ev.spanId}:${ev.operationName}`;
    if (seen.has(dedupKey)) {
      deduplicatedCount += 1;
      continue;
    }
    seen.add(dedupKey);

    const { attributes, redactedFields } = redactEventAttributes(ev.attributes, policy);
    redactedFieldCount += redactedFields.length;

    accepted.push({
      ...ev,
      evidenceClass: 'observed',
      attributes,
      redactedFields,
    });
  }

  return { accepted, deduplicatedCount, redactedFieldCount, errors };
}

export function discoverWorkflowsFromEvents(
  projectId: string,
  events: CanonicalEvent[],
  environmentId?: string,
  confirmedIds: Set<string> = new Set(),
): DiscoveredWorkflow[] {
  const filtered = events.filter(
    (e) =>
      e.projectId === projectId &&
      (!environmentId || e.environmentId === environmentId),
  );

  const byTrace = new Map<string, CanonicalEvent[]>();
  for (const ev of filtered) {
    const list = byTrace.get(ev.traceId) ?? [];
    list.push(ev);
    byTrace.set(ev.traceId, list);
  }

  interface GroupBucket {
    environmentId: string;
    steps: string[];
    services: Set<string>;
    durations: number[];
    errorCount: number;
    traceIds: string[];
    versionTag?: string;
  }

  const buckets = new Map<string, GroupBucket>();

  for (const [traceId, spans] of byTrace.entries()) {
    const ordered = [...spans].sort((a, b) => a.timestamp.localeCompare(b.timestamp));
    const steps = ordered.map((s) => `${s.serviceName}:${s.operationName}`);
    const key = `${ordered[0].environmentId}::${steps.join(' -> ')}`;

    const bucket = buckets.get(key) ?? {
      environmentId: ordered[0].environmentId,
      steps,
      services: new Set<string>(),
      durations: [],
      errorCount: 0,
      traceIds: [],
      versionTag: ordered[0].versionTag,
    };

    for (const s of ordered) {
      bucket.services.add(s.serviceName);
    }
    const maxDur = Math.max(...ordered.map((s) => s.durationMs), 0);
    bucket.durations.push(maxDur);
    if (ordered.some((s) => s.status !== 'success')) {
      bucket.errorCount += 1;
    }
    bucket.traceIds.push(traceId);
    buckets.set(key, bucket);
  }

  const result: DiscoveredWorkflow[] = [];
  for (const [key, b] of buckets.entries()) {
    const sortedDur = [...b.durations].sort((a, c) => a - c);
    const p95Idx = Math.max(0, Math.ceil(sortedDur.length * 0.95) - 1);
    const p95DurationMs = sortedDur[p95Idx] ?? 0;
    const entryStep = b.steps[0] ?? 'unknown';
    const id = `wf-${simpleHash(key)}`;

    result.push({
      id,
      projectId,
      environmentId: b.environmentId,
      name: formatWorkflowName(entryStep),
      steps: b.steps,
      services: [...b.services],
      evidenceClass: 'observed',
      confirmedByHuman: confirmedIds.has(id),
      observationCount: b.traceIds.length,
      errorRate: b.traceIds.length > 0 ? b.errorCount / b.traceIds.length : 0,
      p95DurationMs,
      sampleTraceIds: b.traceIds.slice(0, 10),
      versionTag: b.versionTag,
    });
  }

  return result.sort((a, b) => b.observationCount - a.observationCount);
}

function formatWorkflowName(entryStep: string): string {
  const [, op] = entryStep.split(':');
  if (!op) return `Workflow · ${entryStep}`;
  return op;
}

function simpleHash(input: string): string {
  let hash = 2166136261;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return (hash >>> 0).toString(16).padStart(8, '0');
}

export function buildBehaviourGraphFromEvents(
  projectId: string,
  events: CanonicalEvent[],
  contracts: RealityContractRecord[] = [],
): BehaviourGraph {
  const projectEvents = events.filter((e) => e.projectId === projectId);
  const spanMap = new Map<string, CanonicalEvent>();
  for (const ev of projectEvents) {
    spanMap.set(ev.spanId, ev);
  }

  const nodeMap = new Map<string, BehaviourNode>();
  const edgeMap = new Map<string, BehaviourEdge>();

  const serviceList: string[] = [];
  const opByService = new Map<string, string[]>();

  for (const ev of projectEvents) {
    const svcId = `svc:${ev.serviceName}`;
    if (!nodeMap.has(svcId)) {
      serviceList.push(ev.serviceName);
      nodeMap.set(svcId, {
        id: svcId,
        label: ev.serviceName,
        kind: 'service',
        evidenceClass: ev.evidenceClass,
        service: ev.serviceName,
        traceRefs: [ev.traceId],
        x: 0,
        y: 0,
      });
    } else {
      const node = nodeMap.get(svcId)!;
      if (!node.traceRefs.includes(ev.traceId) && node.traceRefs.length < 8) {
        node.traceRefs.push(ev.traceId);
      }
    }

    const opId = `op:${ev.serviceName}:${ev.operationName}`;
    if (!nodeMap.has(opId)) {
      const list = opByService.get(ev.serviceName) ?? [];
      list.push(opId);
      opByService.set(ev.serviceName, list);
      nodeMap.set(opId, {
        id: opId,
        label: ev.operationName,
        kind: 'operation',
        evidenceClass: ev.evidenceClass,
        service: ev.serviceName,
        traceRefs: [ev.traceId],
        x: 0,
        y: 0,
      });
    } else {
      const node = nodeMap.get(opId)!;
      if (!node.traceRefs.includes(ev.traceId) && node.traceRefs.length < 8) {
        node.traceRefs.push(ev.traceId);
      }
    }

    const partKey = `${opId}->${svcId}:PART_OF`;
    const existingPart = edgeMap.get(partKey);
    if (existingPart) {
      existingPart.observationCount += 1;
    } else {
      edgeMap.set(partKey, {
        id: partKey,
        source: opId,
        target: svcId,
        relation: 'PART_OF',
        evidenceClass: 'observed',
        observationCount: 1,
        traceRefs: [ev.traceId],
      });
    }
  }

  for (const ev of projectEvents) {
    if (ev.parentSpanId && spanMap.has(ev.parentSpanId)) {
      const parent = spanMap.get(ev.parentSpanId)!;
      const src = `op:${parent.serviceName}:${parent.operationName}`;
      const dst = `op:${ev.serviceName}:${ev.operationName}`;
      if (src !== dst) {
        const relation = ev.eventType.startsWith('db.') ? 'WRITES' : 'CALLS';
        const key = `${src}->${dst}:${relation}`;
        const existing = edgeMap.get(key);
        if (existing) {
          existing.observationCount += 1;
          if (!existing.traceRefs.includes(ev.traceId) && existing.traceRefs.length < 8) {
            existing.traceRefs.push(ev.traceId);
          }
        } else {
          edgeMap.set(key, {
            id: key,
            source: src,
            target: dst,
            relation,
            evidenceClass: 'observed',
            observationCount: 1,
            traceRefs: [ev.traceId],
          });
        }
      }
    }
  }

  // Add declared contract nodes and VERIFIED_BY / inferred links
  for (const contract of contracts.filter((c) => c.projectId === projectId)) {
    const cId = `contract:${contract.contractKey}`;
    nodeMap.set(cId, {
      id: cId,
      label: contract.name,
      kind: 'contract',
      evidenceClass: contract.runtimeVerified ? 'observed' : 'declared',
      traceRefs: [],
      x: 0,
      y: 0,
    });
    for (const svc of contract.mappedServices) {
      const svcId = `svc:${svc}`;
      if (nodeMap.has(svcId)) {
        const edgeKey = `${svcId}->${cId}:VERIFIED_BY`;
        edgeMap.set(edgeKey, {
          id: edgeKey,
          source: svcId,
          target: cId,
          relation: 'VERIFIED_BY',
          evidenceClass: contract.runtimeVerified ? 'observed' : 'inferred',
          observationCount: 1,
          traceRefs: [],
        });
      }
    }
  }

  // Deterministic layered layout coordinates (services left-center, operations middle-right, contracts far right)
  serviceList.forEach((svc, idx) => {
    const svcNode = nodeMap.get(`svc:${svc}`);
    if (svcNode) {
      svcNode.x = 140;
      svcNode.y = 110 + idx * 165;
    }
    const ops = opByService.get(svc) ?? [];
    ops.forEach((opId, opIdx) => {
      const opNode = nodeMap.get(opId);
      if (opNode) {
        opNode.x = 450 + (opIdx % 2) * 240;
        opNode.y = 85 + idx * 165 + Math.floor(opIdx / 2) * 76 + (opIdx % 2) * 32;
      }
    });
  });

  const contractNodes = [...nodeMap.values()].filter((n) => n.kind === 'contract');
  contractNodes.forEach((cn, idx) => {
    cn.x = 920;
    cn.y = 140 + idx * 150;
  });

  return {
    projectId,
    nodes: [...nodeMap.values()],
    edges: [...edgeMap.values()],
  };
}

export interface ContractValidationOutput {
  schemaValid: boolean;
  runtimeVerified: false;
  errors: string[];
  warnings: string[];
  contractId: string;
  contractName: string;
  version: number;
  services: string[];
  environments: string[];
  requirementCount: number;
}

/**
 * Deterministic parser & semantic validator for verprax.reality.yaml contracts.
 * Never marks a contract runtimeVerified merely because its YAML is valid.
 */
export function validateRealityContractYaml(rawYaml: string): ContractValidationOutput {
  const errors: string[] = [];
  const warnings: string[] = [];
  const lines = rawYaml.split(/\r?\n/);

  const schemaVersion = extractScalar(lines, 'schema_version');
  const contractId = extractIndentedScalar(lines, 'contract', 'id');
  const contractName = extractIndentedScalar(lines, 'contract', 'name');
  const versionRaw = extractIndentedScalar(lines, 'contract', 'version');
  const version = Number.parseInt(versionRaw || '0', 10);

  const services = extractListUnder(lines, 'services');
  const environments = extractListUnder(lines, 'environments');
  const methods = extractListUnder(lines, 'methods');

  if (!rawYaml.trim()) {
    errors.push('Contract YAML cannot be empty.');
  }
  if (schemaVersion !== '1.0') {
    errors.push(
      `Unsupported or missing schema_version (${schemaVersion || 'missing'}); expected "1.0".`,
    );
  }
  if (!contractId) {
    errors.push('contract.id is required.');
  }
  if (!contractName) {
    errors.push('contract.name is required.');
  }
  if (!Number.isFinite(version) || version < 1) {
    errors.push('contract.version must be an integer >= 1.');
  }
  if (services.length === 0) {
    errors.push('scope.services must declare at least one service.');
  }
  if (environments.length === 0) {
    errors.push('scope.environments must declare at least one environment.');
  }
  if (environments.some((e) => e.toLowerCase() === 'production')) {
    warnings.push(
      'Scope lists "production": active execution remains blocked by default unless explicitly overridden.',
    );
  }
  if (methods.length === 0) {
    errors.push('verification.methods must list at least one verification method (e.g. api, browser, state_assertion).');
  }

  // Requirement checks
  const reqMatches = [...rawYaml.matchAll(/^\s*-\s+id:\s*"?([^"\n]+)"?/gm)].map((m) =>
    m[1].trim(),
  );
  if (reqMatches.length === 0) {
    errors.push('requirements must include at least one requirement block with an id.');
  }
  const uniqueIds = new Set<string>();
  for (const id of reqMatches) {
    if (uniqueIds.has(id)) {
      errors.push(`Duplicate requirement id "${id}".`);
    }
    uniqueIds.add(id);
  }
  if (reqMatches.length > 0 && !/expected:/m.test(rawYaml)) {
    errors.push('Requirements must define expected outcomes.');
  }
  if (reqMatches.length > 0 && !/operation:/m.test(rawYaml)) {
    errors.push('Requirements must define at least one action operation.');
  }

  const severities = [...rawYaml.matchAll(/^\s*severity:\s*"?([^"\n]+)"?/gm)].map((m) =>
    m[1].trim().toLowerCase(),
  );
  const allowedSeverities = new Set(['critical', 'high', 'medium', 'low']);
  for (const sev of severities) {
    if (!allowedSeverities.has(sev)) {
      errors.push(`Invalid requirement severity "${sev}"; expected critical, high, medium, or low.`);
    }
  }

  return {
    schemaValid: errors.length === 0,
    runtimeVerified: false,
    errors,
    warnings,
    contractId: contractId || 'unnamed-contract',
    contractName: contractName || 'Untitled Contract',
    version: Number.isFinite(version) && version >= 1 ? version : 1,
    services,
    environments,
    requirementCount: reqMatches.length,
  };
}

function extractScalar(lines: string[], key: string): string {
  const re = new RegExp(`^${key}:\\s*"?([^"#\\n]+)"?`);
  for (const line of lines) {
    const match = line.match(re);
    if (match) return match[1].trim();
  }
  return '';
}

function extractIndentedScalar(lines: string[], parent: string, key: string): string {
  let inParent = false;
  for (const line of lines) {
    if (new RegExp(`^${parent}:\\s*$`).test(line)) {
      inParent = true;
      continue;
    }
    if (inParent && /^\S/.test(line) && line.trim().length > 0 && !line.trim().startsWith('#')) {
      inParent = false;
    }
    if (inParent) {
      const m = line.match(new RegExp(`^\\s+${key}:\\s*"?([^"#\\n]+)"?`));
      if (m) return m[1].trim();
    }
  }
  return '';
}

function extractListUnder(lines: string[], key: string): string[] {
  const items: string[] = [];
  let collecting = false;
  let parentIndent = 0;

  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.startsWith('#')) continue;
    const indent = line.search(/\S/);

    if (new RegExp(`^${key}:\\s*$`).test(trimmed)) {
      collecting = true;
      parentIndent = indent;
      continue;
    }

    if (collecting) {
      if (indent <= parentIndent) {
        collecting = false;
        continue;
      }
      const itemMatch = trimmed.match(/^-\s+"?([^"#]+)"?$/);
      if (itemMatch) {
        items.push(itemMatch[1].trim());
      }
    }
  }
  return items;
}

export interface ReplaySafetyCheck {
  allowed: boolean;
  reason: string;
  missingInputs: string[];
  approximateNotice: string;
}

export function evaluateReplaySafety(
  env: EnvironmentRecord | undefined,
  targetUrl: string,
  allowedSandboxHosts: string[],
  explicitSyntheticOverride: boolean,
): ReplaySafetyCheck {
  if (!env) {
    return {
      allowed: false,
      reason: 'Target environment not found.',
      missingInputs: [],
      approximateNotice: '',
    };
  }

  if (env.kind === 'production' && !explicitSyntheticOverride) {
    return {
      allowed: false,
      reason:
        'Production replay is blocked by default. Re-target an isolated test sandbox with synthetic credentials to reproduce safely.',
      missingInputs: [
        'Original Authorization header was redacted at ingestion.',
        'Production database row state is isolated and not copied.',
      ],
      approximateNotice:
        'Approximate reproduction only: redacted credentials and external state must be substituted with synthetic test fixtures.',
    };
  }

  // SSRF URL guard
  let parsed: URL;
  try {
    parsed = new URL(targetUrl);
  } catch {
    return {
      allowed: false,
      reason: `Invalid replay target URL "${targetUrl}".`,
      missingInputs: [],
      approximateNotice: '',
    };
  }

  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return {
      allowed: false,
      reason: `Blocked unsafe protocol "${parsed.protocol}"; only http and https are permitted.`,
      missingInputs: [],
      approximateNotice: '',
    };
  }

  const host = parsed.hostname.toLowerCase();
  const isAllowlisted = allowedSandboxHosts.some((h) => h.toLowerCase() === host);
  if (!isAllowlisted) {
    if (
      host === '169.254.169.254' ||
      host === 'localhost' ||
      host === '127.0.0.1' ||
      host.startsWith('10.') ||
      host.startsWith('192.168.') ||
      /^172\.(1[6-9]|2\d|3[0-1])\./.test(host)
    ) {
      return {
        allowed: false,
        reason: `SSRF guard blocked host "${host}" (loopback, private network, or metadata IP not on sandbox allowlist).`,
        missingInputs: [],
        approximateNotice: '',
      };
    }
    return {
      allowed: false,
      reason: `Host "${host}" is not in the project's approved sandbox replay allowlist (${allowedSandboxHosts.join(', ')}).`,
      missingInputs: [],
      approximateNotice: '',
    };
  }

  return {
    allowed: true,
    reason: `Approved isolated replay against ${parsed.origin} using synthetic test account.`,
    missingInputs: [
      'Original session token redacted — substituted synthetic test token.',
      'Downstream payment gateway simulated via deterministic test stub.',
    ],
    approximateNotice:
      'Approximate sandbox replay (not an exact production transaction replay). Verify nondeterministic external state manually.',
  };
}

export function proposeDeterministicScenariosForWorkflow(
  workflow: DiscoveredWorkflow,
  targetEnvironmentId: string,
): ScenarioRecord[] {
  const templates: Array<{
    category: ScenarioCategory;
    suffix: string;
    riskLevel: 'low' | 'medium' | 'high';
    assertions: string[];
    prohibited: string[];
  }> = [
    {
      category: 'normal_operation',
      suffix: 'Baseline nominal execution',
      riskLevel: 'low',
      assertions: [
        'All spans complete with status=success',
        `Latency stays <= ${Math.max(workflow.p95DurationMs, 200)}ms`,
      ],
      prohibited: ['Unredacted secrets in telemetry attributes'],
    },
    {
      category: 'duplicate_operation',
      suffix: 'Duplicate idempotency replay',
      riskLevel: 'medium',
      assertions: ['Repeated invocation returns idempotent result without duplicate state write'],
      prohibited: ['Duplicate database transaction or double side effect'],
    },
    {
      category: 'authentication_failure',
      suffix: 'Expired / missing session enforcement',
      riskLevel: 'high',
      assertions: ['Expired or missing session is rejected with HTTP 401'],
      prohibited: ['Unauthenticated access granted to protected operation'],
    },
    {
      category: 'timeout',
      suffix: 'Downstream dependency timeout recovery',
      riskLevel: 'high',
      assertions: ['Timeout propagates cleanly within configured deadline and rolls back partial state'],
      prohibited: ['Orphaned partial transaction or hanging worker'],
    },
  ];

  return templates.map((t, idx) => ({
    id: `scn-${simpleHash(`${workflow.id}:${t.category}:${idx}`)}`,
    projectId: workflow.projectId,
    title: `${workflow.name} — ${t.suffix}`,
    category: t.category,
    sourceWorkflow: workflow.name,
    targetEnvironmentId,
    riskLevel: t.riskLevel,
    approved: false,
    evidenceClass: 'declared',
    steps: [...workflow.steps],
    assertions: t.assertions,
    prohibitedSideEffects: t.prohibited,
  }));
}

export function compareBehaviourRuns(
  baselineWorkflows: DiscoveredWorkflow[],
  candidateWorkflows: DiscoveredWorkflow[],
): BehaviourFinding[] {
  const baseMap = new Map(baselineWorkflows.map((w) => [w.name, w]));
  const candMap = new Map(candidateWorkflows.map((w) => [w.name, w]));
  const findings: BehaviourFinding[] = [];

  for (const [name, baseWf] of baseMap.entries()) {
    const candWf = candMap.get(name);
    if (!candWf) {
      findings.push({
        id: `fnd-missing-${simpleHash(name)}`,
        classification: 'potential_regression',
        summary: `Workflow "${name}" observed in baseline was absent in candidate traces.`,
        workflowName: name,
        baselineValue: `${baseWf.observationCount} traces`,
        candidateValue: '0 traces',
        evidenceTraceIds: baseWf.sampleTraceIds.slice(0, 4),
        confidenceNotes: 'Could reflect sampling omission or removed route; verify scenario coverage.',
      });
      continue;
    }

    if (candWf.errorRate > baseWf.errorRate + 0.05) {
      findings.push({
        id: `fnd-error-${simpleHash(name)}`,
        classification: 'confirmed_regression',
        summary: `Error rate jumped from ${(baseWf.errorRate * 100).toFixed(1)}% to ${(candWf.errorRate * 100).toFixed(1)}% on "${name}".`,
        workflowName: name,
        baselineValue: `${(baseWf.errorRate * 100).toFixed(1)}% errors`,
        candidateValue: `${(candWf.errorRate * 100).toFixed(1)}% errors`,
        evidenceTraceIds: [...candWf.sampleTraceIds.slice(0, 3), ...baseWf.sampleTraceIds.slice(0, 2)],
        confidenceNotes: 'Direct observed error delta exceeds deterministic 5% regression threshold.',
      });
    }

    if (candWf.steps.join(' -> ') !== baseWf.steps.join(' -> ')) {
      findings.push({
        id: `fnd-steps-${simpleHash(name)}`,
        classification: 'potential_regression',
        summary: `Execution step sequence changed on "${name}".`,
        workflowName: name,
        baselineValue: baseWf.steps.join(' -> '),
        candidateValue: candWf.steps.join(' -> '),
        evidenceTraceIds: candWf.sampleTraceIds.slice(0, 4),
        confidenceNotes: 'Inspect whether a required dependency check or expiry validation span was skipped.',
      });
    }

    if (candWf.p95DurationMs > baseWf.p95DurationMs * 1.8 && candWf.p95DurationMs > 120) {
      findings.push({
        id: `fnd-latency-${simpleHash(name)}`,
        classification: 'potential_regression',
        summary: `p95 duration increased from ${baseWf.p95DurationMs}ms to ${candWf.p95DurationMs}ms on "${name}".`,
        workflowName: name,
        baselineValue: `${baseWf.p95DurationMs}ms p95`,
        candidateValue: `${candWf.p95DurationMs}ms p95`,
        evidenceTraceIds: candWf.sampleTraceIds.slice(0, 4),
        confidenceNotes: 'Latency deltas can be affected by test runner load; validate in isolated sandbox.',
      });
    }
  }

  if (findings.length === 0 && baselineWorkflows.length > 0 && candidateWorkflows.length > 0) {
    findings.push({
      id: 'fnd-nominal',
      classification: 'expected_difference',
      summary: 'No behavioural regressions detected across compared workflows.',
      workflowName: 'All compared workflows',
      baselineValue: `${baselineWorkflows.length} workflows`,
      candidateValue: `${candidateWorkflows.length} workflows`,
      evidenceTraceIds: candidateWorkflows[0]?.sampleTraceIds.slice(0, 2) ?? [],
      confidenceNotes: 'Bounded to instrumented services present in both samples.',
    });
  }

  return findings;
}

export function assessCodeChangeImpact(
  changeRef: string,
  changedServices: string[],
  workflows: DiscoveredWorkflow[],
  contracts: RealityContractRecord[],
): ChangeAssessment {
  const lowered = new Set(changedServices.map((s) => s.trim().toLowerCase()).filter(Boolean));
  const affectedWorkflows = workflows.filter((w) =>
    w.services.some((svc) => lowered.has(svc.toLowerCase())),
  );
  const relatedContracts = contracts.filter((c) =>
    c.mappedServices.some((svc) => lowered.has(svc.toLowerCase())),
  );
  const historicalFailures = affectedWorkflows
    .filter((w) => w.errorRate > 0)
    .map((w) => `${w.name} (${(w.errorRate * 100).toFixed(1)}% observed error rate across ${w.observationCount} runs)`);

  return {
    changeRef: changeRef.trim() || 'HEAD',
    affectedServices: changedServices,
    affectedWorkflows: affectedWorkflows.map((w) => w.name),
    relatedContracts: relatedContracts.map((c) => `${c.contractKey} (v${c.version})`),
    historicalFailures,
    suggestedScenarios: affectedWorkflows.map(
      (w) => `Execute approved baseline + auth/timeout scenarios for "${w.name}"`,
    ),
    unverifiedAssumptions: [
      'Uninstrumented cron jobs, CLI migrations, or third-party webhooks are outside observed trace coverage.',
      'Contract YAML validity alone does not confirm runtime compliance until scenarios run against the modified build.',
    ],
    disclaimer:
      'Impact assessment is grounded strictly in currently observed telemetry and registered contracts; it does not claim exhaustive visibility.',
  };
}

export const MCP_TOOL_CATALOG = [
  { name: 'verprax_project_overview', group: 'Project Intelligence', readOnly: true, description: 'Project summary, environments, and evidence provenance stats.' },
  { name: 'verprax_search_behaviour', group: 'Project Intelligence', readOnly: true, description: 'Search discovered workflows and behavioural memory by service or keyword.' },
  { name: 'verprax_get_system_map', group: 'Project Intelligence', readOnly: true, description: 'Return typed behaviour graph nodes and provenance-tagged edges.' },
  { name: 'verprax_get_dependencies', group: 'Project Intelligence', readOnly: true, description: 'List observed upstream/downstream service dependencies.' },
  { name: 'verprax_search_traces', group: 'Runtime Evidence', readOnly: true, description: 'Bounded trace search (max 50) with strict environment isolation & redaction.' },
  { name: 'verprax_get_trace', group: 'Runtime Evidence', readOnly: true, description: 'Fetch full nested span timeline for a single trace_id.' },
  { name: 'verprax_get_failure_history', group: 'Runtime Evidence', readOnly: true, description: 'Retrieve observed error traces and historical incidents.' },
  { name: 'verprax_get_workflow', group: 'Runtime Evidence', readOnly: true, description: 'Inspect a specific discovered workflow and its sample traces.' },
  { name: 'verprax_list_contracts', group: 'Behaviour Contracts', readOnly: true, description: 'List Reality Contracts and their schema vs runtime verification status.' },
  { name: 'verprax_get_contract', group: 'Behaviour Contracts', readOnly: true, description: 'Retrieve full YAML and requirements for a specific contract.' },
  { name: 'verprax_validate_contract', group: 'Behaviour Contracts', readOnly: true, description: 'Parse and validate a verprax.reality.yaml document.' },
  { name: 'verprax_list_scenarios', group: 'Scenarios', readOnly: true, description: 'List deterministic and proposed scenarios with approval status.' },
  { name: 'verprax_propose_scenarios', group: 'Scenarios', readOnly: true, description: 'Propose deterministic verification scenarios (starts unapproved).' },
  { name: 'verprax_get_scenario', group: 'Scenarios', readOnly: true, description: 'Inspect steps, assertions, and prohibited side effects of a scenario.' },
  { name: 'verprax_run_scenario', group: 'Scenarios', readOnly: false, description: 'Run an approved scenario in a non-production environment (audited).' },
  { name: 'verprax_get_execution_result', group: 'Scenarios', readOnly: true, description: 'Retrieve execution artifacts and assertion verdicts for a run.' },
  { name: 'verprax_assess_change', group: 'Change Intelligence', readOnly: true, description: 'Assess commit/branch risk against workflows, contracts, and failures.' },
  { name: 'verprax_compare_behaviour', group: 'Change Intelligence', readOnly: true, description: 'Compare baseline vs candidate behaviour with trace evidence.' },
  { name: 'verprax_get_regressions', group: 'Change Intelligence', readOnly: true, description: 'List confirmed and potential regressions with confidence notes.' },
  { name: 'verprax_get_verification_plan', group: 'Change Intelligence', readOnly: true, description: 'Generate ordered verification checklist prior to merge.' },
  { name: 'verprax_get_instrumentation_status', group: 'Operations', readOnly: true, description: 'Inspect OTLP collector health, redaction stats, and active services.' },
  { name: 'verprax_get_coverage', group: 'Operations', readOnly: true, description: 'Compute contract & workflow verification coverage percentages.' },
  { name: 'verprax_get_configuration', group: 'Operations', readOnly: true, description: 'Read centralized brand config and non-secret project policies.' },
] as const;
