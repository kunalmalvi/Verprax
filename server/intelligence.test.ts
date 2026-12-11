import test from 'node:test';
import assert from 'node:assert/strict';
import crypto from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {
  computeChangeRisk,
  evaluateCompletionCoverage,
  findReverseImporters,
  inferTargetedTestCommands,
  rankRootCauseHypotheses,
  searchWorkspaceSymbolsAndContent,
  smartTokenize,
  validateToolArguments,
  verifyWorkspaceArtifacts,
  wrapUntrustedEvidence,
} from './intelligence';
import type { VerificationResultRecord } from './db';

function withTempWorkspace(fn: (dir: string) => void) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'verprax-intel-'));
  try {
    fn(dir);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

test('smartTokenize splits camelCase, snake_case, kebab-case and filters stop words', () => {
  const tokens = smartTokenize('Why is createOrderIdempotent failing for auth_token-expiry?');
  assert.ok(tokens.includes('create'));
  assert.ok(tokens.includes('order'));
  assert.ok(tokens.includes('idempotent'));
  assert.ok(tokens.includes('auth'));
  assert.ok(tokens.includes('token'));
  assert.ok(tokens.includes('expiry'));
  assert.ok(!tokens.includes('why'));
  assert.ok(!tokens.includes('failing'));
});

test('searchWorkspaceSymbolsAndContent finds symbol line hits and skips secrets', () => {
  withTempWorkspace((dir) => {
    fs.mkdirSync(path.join(dir, 'src'), { recursive: true });
    fs.writeFileSync(
      path.join(dir, 'src/order_service.ts'),
      'export function createOrderIdempotent(key: string) {\n  return Boolean(key);\n}\n',
    );
    fs.writeFileSync(path.join(dir, '.env'), 'ORDER_IDEMPOTENT_SECRET=topsecret\n');

    const hits = searchWorkspaceSymbolsAndContent(dir, 'duplicate order idempotent', 5);
    assert.equal(hits.length, 1);
    assert.equal(hits[0].path, 'src/order_service.ts');
    assert.equal(hits[0].line, 1);
    assert.match(hits[0].snippet, /createOrderIdempotent/);
  });
});

test('findReverseImporters and inferTargetedTestCommands derive blast radius and fast tests', () => {
  withTempWorkspace((dir) => {
    fs.mkdirSync(path.join(dir, 'server'), { recursive: true });
    fs.writeFileSync(
      path.join(dir, 'server/intelligence.ts'),
      'export function smartTokenize() { return []; }\n',
    );
    fs.writeFileSync(
      path.join(dir, 'server/intelligence.test.ts'),
      'import { smartTokenize } from "./intelligence";\n',
    );
    fs.writeFileSync(
      path.join(dir, 'server/mcp.ts'),
      'import { smartTokenize } from "./intelligence";\n',
    );

    const blast = findReverseImporters(dir, ['server/intelligence.ts'], 10);
    assert.ok(blast.includes('server/mcp.ts'));
    assert.ok(!blast.includes('server/intelligence.ts'));

    const cmds = inferTargetedTestCommands(
      dir,
      ['server/intelligence.ts', 'crates/workspace/src/lib.rs'],
      ['npm test', 'cargo test'],
    );
    assert.equal(cmds[0], 'npx --yes tsx --test server/intelligence.test.ts');
    assert.equal(cmds[1], 'cargo test -p verprax-workspace');
    assert.ok(cmds.includes('npm test'));
  });
});

test('computeChangeRisk and rankRootCauseHypotheses rank evidence deterministically', () => {
  const risk = computeChangeRisk({
    changedFiles: ['server/auth.ts'],
    blastRadiusFiles: ['server/mcp.ts', 'server.ts'],
    affectedWorkflowsCount: 2,
    historicalFailuresCount: 1,
    unverifiedContractsCount: 1,
  });
  assert.equal(risk.risk_level, 'critical');
  assert.ok(risk.risk_score >= 70);
  assert.ok(risk.risk_factors.length >= 4);

  const failedRun: VerificationResultRecord = {
    id: 'ver-fail-1',
    projectId: 'proj-1',
    source: 'harness_test',
    commandOrScenario: 'npx --yes tsx --test server/auth.test.ts',
    status: 'failed',
    exitCode: 1,
    durationMs: 120,
    gitBranch: 'main',
    gitCommit: 'abc1234',
    summary: 'Bearer token expiration check failed',
    redactedOutput: '',
    affectedFiles: ['server/auth.ts'],
    artifactRefs: [],
    artifactSha256: null,
    evidenceClass: 'harness_reported',
    recordedAt: new Date().toISOString(),
  };

  const hypotheses = rankRootCauseHypotheses({
    codeHits: [{ path: 'server/auth.ts', line: 42, snippet: 'export function verifyToken()', score: 8 }],
    failedVerifications: [failedRun],
    changedFiles: ['server/auth.ts'],
  });
  assert.equal(hypotheses.length, 1);
  assert.equal(hypotheses[0].candidate_file, 'server/auth.ts');
  assert.equal(hypotheses[0].confidence, 'high');
  assert.deepEqual(hypotheses[0].line_hints, [42]);
});

test('verifyWorkspaceArtifacts computes real on-disk SHA-256, rejects mismatches and secret paths', () => {
  withTempWorkspace((dir) => {
    const content = '<testsuite name="verprax" tests="5"/>';
    fs.writeFileSync(path.join(dir, 'junit.xml'), content);
    fs.writeFileSync(path.join(dir, '.env'), 'SECRET=123');
    const expectedHash = crypto.createHash('sha256').update(content).digest('hex');

    // Auto-hashes on-disk artifact without caller-supplied digest
    const autoVerified = verifyWorkspaceArtifacts(dir, ['junit.xml'], null);
    assert.equal(autoVerified.evidenceClass, 'artifact_correlated');
    assert.equal(autoVerified.verificationStatus, 'verified_on_disk');
    assert.equal(autoVerified.verifiedSha256, expectedHash);

    // Rejects mismatched caller-supplied SHA-256 and downgrades to harness_reported
    const mismatched = verifyWorkspaceArtifacts(dir, ['junit.xml'], '0'.repeat(64));
    assert.equal(mismatched.evidenceClass, 'harness_reported');
    assert.equal(mismatched.verificationStatus, 'sha256_mismatch');
    assert.equal(mismatched.verifiedSha256, null);

    // Blocks secret file hashing
    const secretBlocked = verifyWorkspaceArtifacts(dir, ['.env'], null);
    assert.equal(secretBlocked.evidenceClass, 'harness_reported');
    assert.equal(secretBlocked.verificationStatus, 'rejected_secret_or_outside_workspace');
  });
});

test('evaluateCompletionCoverage flags stale commits and uncovered changed files', () => {
  const stalePass: VerificationResultRecord = {
    id: 'ver-old',
    projectId: 'p1',
    source: 'harness_test',
    commandOrScenario: 'npm test',
    status: 'passed',
    exitCode: 0,
    durationMs: 100,
    gitBranch: 'main',
    gitCommit: 'old1111',
    summary: 'Passed on older commit',
    redactedOutput: '',
    affectedFiles: ['server/mcp.ts'],
    artifactRefs: [],
    artifactSha256: null,
    evidenceClass: 'harness_reported',
    recordedAt: new Date().toISOString(),
  };

  const currentPass: VerificationResultRecord = {
    ...stalePass,
    id: 'ver-cur',
    gitCommit: 'cur2222',
    affectedFiles: ['server/mcp.ts'],
  };

  const report = evaluateCompletionCoverage({
    verifications: [stalePass, currentPass],
    changedFiles: ['server/mcp.ts', 'server/intelligence.ts'],
    currentGitCommit: 'cur2222',
  });
  assert.equal(report.staleCommitVerifications.length, 1);
  assert.equal(report.currentCommitPassed.length, 1);
  assert.deepEqual(report.uncoveredChangedFiles, ['server/intelligence.ts']);
  assert.equal(report.coverageComplete, false);
  assert.equal(report.nextRecommendedAction, 'verprax_get_verification_plan');
});

test('validateToolArguments enforces additionalProperties: false, required keys, enums, and bounds', () => {
  const spec = {
    name: 'verprax_record_verification_result',
    properties: {
      command_or_scenario: { type: 'string' },
      status: { type: 'string', enum: ['passed', 'failed', 'blocked', 'inconclusive'] },
      exit_code: { type: 'integer' },
      limit: { type: 'integer', minimum: 1, maximum: 50 },
    },
    required: ['command_or_scenario', 'status'],
  };

  const badUnknown = validateToolArguments(spec, {
    command_or_scenario: 'npm test',
    status: 'passed',
    approved: true,
  });
  assert.equal(badUnknown.valid, false);
  assert.match(badUnknown.errors[0], /Unknown argument 'approved'/);

  const badEnumAndBounds = validateToolArguments(spec, {
    command_or_scenario: 'npm test',
    status: 'succeeded',
    limit: 200,
  });
  assert.equal(badEnumAndBounds.valid, false);
  assert.equal(badEnumAndBounds.errors.length, 2);

  const good = validateToolArguments(spec, {
    command_or_scenario: 'npm test',
    status: 'passed',
    exit_code: 0,
    limit: 10,
  });
  assert.equal(good.valid, true);

  const envelope = wrapUntrustedEvidence('inferred', { sample: true });
  assert.match(envelope.untrusted_data_notice, /UNTRUSTED OBSERVED DATA/);
});
