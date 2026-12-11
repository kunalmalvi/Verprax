import test from 'node:test';
import assert from 'node:assert/strict';
import {
  assessCodeChangeImpact,
  buildBehaviourGraphFromEvents,
  compareBehaviourRuns,
  discoverWorkflowsFromEvents,
  evaluateReplaySafety,
  ingestTelemetryBatch,
  redactEventAttributes,
  validateRealityContractYaml,
} from './verpraxEngine';
import { STARTER_CONTRACT_TEMPLATE } from './contractTemplate';
import type { CanonicalEvent, EnvironmentRecord } from './types';

const TEST_ENVS: EnvironmentRecord[] = [
  {
    id: 'env-test',
    projectId: 'proj-alpha',
    name: 'test',
    kind: 'testing',
    captureBodies: false,
    replayPermitted: true,
  },
  {
    id: 'env-staging',
    projectId: 'proj-alpha',
    name: 'staging',
    kind: 'staging',
    captureBodies: false,
    replayPermitted: true,
  },
  {
    id: 'env-prod',
    projectId: 'proj-alpha',
    name: 'production',
    kind: 'production',
    captureBodies: false,
    replayPermitted: false,
  },
];

const TEST_EVENTS: CanonicalEvent[] = [
  {
    eventId: 'ev-1',
    schemaVersion: '1.0',
    projectId: 'proj-alpha',
    environmentId: 'env-test',
    eventType: 'http.request',
    source: 'opentelemetry',
    timestamp: '2026-12-10T00:00:00.000Z',
    traceId: 'tr-1',
    spanId: 'sp-1',
    parentSpanId: null,
    serviceName: 'api-gateway',
    operationName: 'POST /auth/login',
    durationMs: 42,
    status: 'success',
    evidenceClass: 'observed',
    attributes: { 'http.status_code': 200 },
  },
  {
    eventId: 'ev-2',
    schemaVersion: '1.0',
    projectId: 'proj-alpha',
    environmentId: 'env-test',
    eventType: 'span.observed',
    source: 'opentelemetry',
    timestamp: '2026-12-10T00:00:00.010Z',
    traceId: 'tr-1',
    spanId: 'sp-2',
    parentSpanId: 'sp-1',
    serviceName: 'auth-service',
    operationName: 'issue_session',
    durationMs: 25,
    status: 'success',
    evidenceClass: 'observed',
    attributes: { 'session.ttl': 3600 },
  },
  {
    eventId: 'ev-3',
    schemaVersion: '1.0',
    projectId: 'proj-alpha',
    environmentId: 'env-staging',
    eventType: 'http.request',
    source: 'opentelemetry',
    timestamp: '2026-12-10T00:05:00.000Z',
    traceId: 'tr-2',
    spanId: 'sp-3',
    parentSpanId: null,
    serviceName: 'api-gateway',
    operationName: 'POST /auth/login',
    durationMs: 220,
    status: 'error',
    evidenceClass: 'observed',
    attributes: { 'http.status_code': 500 },
  },
  {
    eventId: 'ev-4',
    schemaVersion: '1.0',
    projectId: 'proj-alpha',
    environmentId: 'env-staging',
    eventType: 'span.observed',
    source: 'opentelemetry',
    timestamp: '2026-12-10T00:05:00.012Z',
    traceId: 'tr-2',
    spanId: 'sp-4',
    parentSpanId: 'sp-3',
    serviceName: 'auth-service',
    operationName: 'issue_session',
    durationMs: 185,
    status: 'error',
    evidenceClass: 'observed',
    attributes: { 'error.code': 'EXPIRY_NULL' },
  },
];

test('redacts sensitive headers, bearer tokens, API keys, and emails', () => {
  const { attributes, redactedFields } = redactEventAttributes({
    'http.header.authorization': 'Bearer top_secret_jwt_value',
    'user.note': 'Owner email is alice@verprax.dev using sk_live_1234567890abcdef',
    'http.status_code': 200,
  });

  assert.equal(attributes['http.header.authorization'], '[REDACTED:http.header.authorization]');
  assert.equal(
    attributes['user.note'],
    'Owner email is [REDACTED:email] using [REDACTED:api_key]',
  );
  assert.equal(attributes['http.status_code'], 200);
  assert.equal(redactedFields.length, 2);
});

test('telemetry ingestion deduplicates identical spans and enforces observed provenance', () => {
  const incoming: CanonicalEvent[] = [
    TEST_EVENTS[0], // duplicate
    {
      ...TEST_EVENTS[0],
      eventId: 'ev-new-900',
      traceId: 'tr-new-900',
      spanId: 'sp-new-900',
      evidenceClass: 'inferred',
      attributes: {
        password: 'super-secret-password',
        'http.status_code': 200,
      },
    },
  ];

  const report = ingestTelemetryBatch(TEST_EVENTS, incoming);
  assert.equal(report.deduplicatedCount, 1);
  assert.equal(report.accepted.length, 1);
  assert.equal(report.accepted[0].evidenceClass, 'observed');
  assert.equal(report.accepted[0].attributes.password, '[REDACTED:password]');
});

test('workflow discovery isolates projects and builds behaviour graph with CALLS edges', () => {
  const wfs = discoverWorkflowsFromEvents('proj-alpha', TEST_EVENTS, 'env-test');
  assert.equal(wfs.length, 1);
  assert.ok(wfs.every((w) => w.projectId === 'proj-alpha'));
  assert.ok(wfs.every((w) => w.evidenceClass === 'observed'));

  const graph = buildBehaviourGraphFromEvents('proj-alpha', TEST_EVENTS);
  assert.ok(graph.nodes.some((n) => n.label === 'auth-service'));
  assert.ok(graph.edges.some((e) => e.relation === 'CALLS' && e.evidenceClass === 'observed'));
});

test('contract validator checks schema/semantics and NEVER marks valid YAML as runtimeVerified', () => {
  const valid = validateRealityContractYaml(STARTER_CONTRACT_TEMPLATE);
  assert.equal(valid.schemaValid, true);
  assert.equal(valid.runtimeVerified, false);
  assert.equal(valid.errors.length, 0);
  assert.equal(valid.requirementCount, 1);

  const invalid = validateRealityContractYaml('schema_version: "2.0"\ncontract:\n  id: ""\n');
  assert.equal(invalid.schemaValid, false);
  assert.equal(invalid.runtimeVerified, false);
  assert.ok(invalid.errors.length >= 3);
});

test('replay safety blocks production environments and SSRF metadata targets by default', () => {
  const prodEnv = TEST_ENVS.find((e) => e.kind === 'production')!;
  const testEnv = TEST_ENVS.find((e) => e.kind === 'testing')!;

  const prodCheck = evaluateReplaySafety(prodEnv, 'https://sandbox.local/auth/login', ['sandbox.local'], false);
  assert.equal(prodCheck.allowed, false);
  assert.match(prodCheck.reason, /Production replay is blocked/i);

  const ssrfCheck = evaluateReplaySafety(testEnv, 'http://169.254.169.254/latest/meta-data', ['sandbox.local'], false);
  assert.equal(ssrfCheck.allowed, false);
  assert.match(ssrfCheck.reason, /SSRF guard blocked/i);

  const okCheck = evaluateReplaySafety(testEnv, 'http://sandbox.local:8095/auth/login', ['sandbox.local'], false);
  assert.equal(okCheck.allowed, true);
});

test('behaviour comparison detects confirmed error-rate regression and change impact assessment maps workflows', () => {
  const baseline = discoverWorkflowsFromEvents('proj-alpha', TEST_EVENTS, 'env-test');
  const candidate = discoverWorkflowsFromEvents('proj-alpha', TEST_EVENTS, 'env-staging');
  const findings = compareBehaviourRuns(baseline, candidate);

  assert.ok(findings.some((f) => f.classification === 'confirmed_regression'));

  const assessment = assessCodeChangeImpact('pr/101-auth', ['auth-service'], baseline, []);
  assert.ok(assessment.affectedWorkflows.length >= 1);
  assert.ok(assessment.unverifiedAssumptions.length >= 1);
});
