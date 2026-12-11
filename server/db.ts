import fs from 'node:fs';
import path from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import type {
  CanonicalEvent,
  EnvironmentKind,
  EnvironmentRecord,
  ExecutionRun,
  Project,
  RealityContractRecord,
  RedactionPolicy,
  ScenarioCategory,
  ScenarioRecord,
} from '../src/engine/types';
import { DEFAULT_REDACTION_POLICY } from '../src/engine/verpraxEngine';

export interface StoredProject extends Project {
  allowedReplayHosts: string[];
}

export interface StoredScenario extends ScenarioRecord {
  httpMethod: string;
  targetUrl: string;
  requestHeaders: Record<string, string>;
  requestBody: string;
  expectedStatus: number;
  maxLatencyMs: number;
  expectedBodySubstring: string;
  prohibitedBodySubstring: string;
}

export interface AuditEntry {
  id: string;
  projectId: string | null;
  actor: string;
  action: string;
  target: string;
  outcome: string;
  details: Record<string, unknown>;
  createdAt: string;
}

export interface ApiTokenRecord {
  id: string;
  name: string;
  prefix: string;
  scopes: string[];
  projectId: string | null;
  createdAt: string;
  revokedAt: string | null;
}

export type EvidenceClassName =
  | 'runtime_observed'
  | 'artifact_correlated'
  | 'harness_reported'
  | 'declared'
  | 'simulated'
  | 'inferred'
  | 'unknown';

export interface VerificationResultRecord {
  id: string;
  projectId: string;
  source: 'harness_test' | 'artifact_corroborated' | 'scenario_adapter' | 'contract_check';
  commandOrScenario: string;
  status: 'passed' | 'failed' | 'blocked' | 'inconclusive';
  exitCode: number | null;
  durationMs: number;
  gitBranch: string | null;
  gitCommit: string | null;
  summary: string;
  redactedOutput: string;
  affectedFiles: string[];
  artifactRefs?: string[];
  artifactSha256?: string | null;
  evidenceClass: EvidenceClassName;
  recordedAt: string;
}

export interface BehaviourMemoryRecord {
  id: string;
  projectId: string;
  kind:
    | 'workflow'
    | 'failure_pattern'
    | 'resolved_failure'
    | 'verified_fix'
    | 'edge_case'
    | 'regression'
    | 'dependency';
  title: string;
  summary: string;
  evidenceClass: EvidenceClassName;
  evidenceRefs: string[];
  confidence: 'high' | 'medium' | 'low';
  stale: boolean;
  updatedAt: string;
}

export class VerpraxDatabase {
  public readonly db: DatabaseSync;

  constructor(dbPath?: string) {
    const resolvedPath =
      dbPath ??
      process.env.VERPRAX_DB_PATH ??
      path.resolve(process.cwd(), 'data', 'verprax.db');

    if (resolvedPath !== ':memory:') {
      fs.mkdirSync(path.dirname(resolvedPath), { recursive: true });
    }

    this.db = new DatabaseSync(resolvedPath);
    this.db.exec('PRAGMA journal_mode = WAL;');
    this.db.exec('PRAGMA foreign_keys = ON;');
    this.migrate();
  }

  private migrate(): void {
    this.db.exec(`
      CREATE TABLE IF NOT EXISTS auth_state (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        admin_email TEXT NOT NULL,
        password_hash TEXT NOT NULL,
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS api_tokens (
        id TEXT PRIMARY KEY,
        name TEXT NOT NULL,
        prefix TEXT NOT NULL,
        token_hash TEXT NOT NULL UNIQUE,
        scopes_json TEXT NOT NULL,
        project_id TEXT,
        created_at TEXT NOT NULL,
        revoked_at TEXT
      );

      CREATE TABLE IF NOT EXISTS projects (
        id TEXT PRIMARY KEY,
        slug TEXT NOT NULL UNIQUE,
        name TEXT NOT NULL,
        repository_url TEXT NOT NULL,
        languages_json TEXT NOT NULL,
        retention_days INTEGER NOT NULL DEFAULT 90,
        allowed_replay_hosts_json TEXT NOT NULL DEFAULT '[]',
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS environments (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        name TEXT NOT NULL,
        kind TEXT NOT NULL CHECK (kind IN ('local','development','testing','staging','production','custom')),
        capture_bodies INTEGER NOT NULL DEFAULT 0,
        replay_permitted INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL,
        UNIQUE (project_id, name)
      );

      CREATE TABLE IF NOT EXISTS telemetry_events (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        event_id TEXT NOT NULL,
        dedup_key TEXT NOT NULL UNIQUE,
        schema_version TEXT NOT NULL DEFAULT '1.0',
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        environment_id TEXT NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
        event_type TEXT NOT NULL,
        source TEXT NOT NULL,
        timestamp TEXT NOT NULL,
        trace_id TEXT NOT NULL,
        span_id TEXT NOT NULL,
        parent_span_id TEXT,
        service_name TEXT NOT NULL,
        operation_name TEXT NOT NULL,
        duration_ms INTEGER NOT NULL DEFAULT 0,
        status TEXT NOT NULL,
        evidence_class TEXT NOT NULL,
        attributes_json TEXT NOT NULL,
        redacted_fields_json TEXT NOT NULL DEFAULT '[]',
        version_tag TEXT
      );

      CREATE INDEX IF NOT EXISTS idx_events_proj_env ON telemetry_events(project_id, environment_id, timestamp DESC);
      CREATE INDEX IF NOT EXISTS idx_events_trace ON telemetry_events(project_id, trace_id);

      CREATE TABLE IF NOT EXISTS confirmed_workflows (
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        workflow_id TEXT NOT NULL,
        confirmed_at TEXT NOT NULL,
        PRIMARY KEY (project_id, workflow_id)
      );

      CREATE TABLE IF NOT EXISTS contracts (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        contract_key TEXT NOT NULL,
        name TEXT NOT NULL,
        version INTEGER NOT NULL DEFAULT 1,
        raw_yaml TEXT NOT NULL,
        schema_valid INTEGER NOT NULL DEFAULT 0,
        runtime_verified INTEGER NOT NULL DEFAULT 0,
        errors_json TEXT NOT NULL DEFAULT '[]',
        warnings_json TEXT NOT NULL DEFAULT '[]',
        mapped_services_json TEXT NOT NULL DEFAULT '[]',
        updated_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS scenarios (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        title TEXT NOT NULL,
        category TEXT NOT NULL,
        source_workflow TEXT NOT NULL,
        target_environment_id TEXT NOT NULL REFERENCES environments(id) ON DELETE CASCADE,
        risk_level TEXT NOT NULL DEFAULT 'medium',
        approved INTEGER NOT NULL DEFAULT 0,
        evidence_class TEXT NOT NULL DEFAULT 'declared',
        steps_json TEXT NOT NULL,
        assertions_json TEXT NOT NULL,
        prohibited_json TEXT NOT NULL,
        http_method TEXT NOT NULL DEFAULT 'GET',
        target_url TEXT NOT NULL DEFAULT '',
        request_headers_json TEXT NOT NULL DEFAULT '{}',
        request_body TEXT NOT NULL DEFAULT '',
        expected_status INTEGER NOT NULL DEFAULT 200,
        max_latency_ms INTEGER NOT NULL DEFAULT 2000,
        expected_body_substring TEXT NOT NULL DEFAULT '',
        prohibited_body_substring TEXT NOT NULL DEFAULT '',
        last_run_status TEXT,
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS execution_runs (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        environment_id TEXT NOT NULL,
        environment_name TEXT NOT NULL,
        run_kind TEXT NOT NULL,
        title TEXT NOT NULL,
        status TEXT NOT NULL,
        timestamp TEXT NOT NULL,
        duration_ms INTEGER NOT NULL,
        summary TEXT NOT NULL,
        evidence_refs_json TEXT NOT NULL DEFAULT '[]',
        missing_inputs_json TEXT NOT NULL DEFAULT '[]',
        approximate_notice TEXT
      );

      CREATE TABLE IF NOT EXISTS redaction_policy (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        policy_json TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS audit_logs (
        id TEXT PRIMARY KEY,
        project_id TEXT,
        actor TEXT NOT NULL,
        action TEXT NOT NULL,
        target TEXT NOT NULL,
        outcome TEXT NOT NULL,
        details_json TEXT NOT NULL DEFAULT '{}',
        created_at TEXT NOT NULL
      );

      CREATE TABLE IF NOT EXISTS verification_results (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        source TEXT NOT NULL,
        command_or_scenario TEXT NOT NULL,
        status TEXT NOT NULL,
        exit_code INTEGER,
        duration_ms INTEGER NOT NULL DEFAULT 0,
        git_branch TEXT,
        git_commit TEXT,
        summary TEXT NOT NULL,
        redacted_output TEXT NOT NULL DEFAULT '',
        affected_files_json TEXT NOT NULL DEFAULT '[]',
        artifact_refs_json TEXT NOT NULL DEFAULT '[]',
        artifact_sha256 TEXT,
        evidence_class TEXT NOT NULL DEFAULT 'harness_reported',
        recorded_at TEXT NOT NULL
      );
      CREATE INDEX IF NOT EXISTS idx_verifications_proj ON verification_results(project_id, recorded_at DESC);

      CREATE TABLE IF NOT EXISTS behaviour_memory (
        id TEXT PRIMARY KEY,
        project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        kind TEXT NOT NULL,
        title TEXT NOT NULL,
        summary TEXT NOT NULL,
        evidence_class TEXT NOT NULL DEFAULT 'harness_reported',
        evidence_refs_json TEXT NOT NULL DEFAULT '[]',
        confidence TEXT NOT NULL DEFAULT 'medium',
        stale INTEGER NOT NULL DEFAULT 0,
        updated_at TEXT NOT NULL
      );
      CREATE INDEX IF NOT EXISTS idx_memory_proj ON behaviour_memory(project_id, updated_at DESC);
    `);

    for (const stmt of [
      "ALTER TABLE verification_results ADD COLUMN artifact_refs_json TEXT NOT NULL DEFAULT '[]'",
      'ALTER TABLE verification_results ADD COLUMN artifact_sha256 TEXT',
    ]) {
      try {
        this.db.exec(stmt);
      } catch {
        // column already exists
      }
    }

    const existingPolicy = this.db
      .prepare('SELECT policy_json FROM redaction_policy WHERE id = 1')
      .get() as { policy_json: string } | undefined;

    if (!existingPolicy) {
      this.db
        .prepare('INSERT INTO redaction_policy (id, policy_json) VALUES (1, ?)')
        .run(JSON.stringify(DEFAULT_REDACTION_POLICY));
    }
  }

  public getAdminAuth(): { admin_email: string; password_hash: string; created_at: string } | null {
    const row = this.db
      .prepare('SELECT admin_email, password_hash, created_at FROM auth_state WHERE id = 1')
      .get() as { admin_email: string; password_hash: string; created_at: string } | undefined;
    return row ?? null;
  }

  public claimAdminAuth(email: string, passwordHash: string): boolean {
    const existing = this.getAdminAuth();
    if (existing) return false;
    this.db
      .prepare('INSERT INTO auth_state (id, admin_email, password_hash, created_at) VALUES (1, ?, ?, ?)')
      .run(email, passwordHash, new Date().toISOString());
    return true;
  }

  public createApiToken(record: {
    id: string;
    name: string;
    prefix: string;
    tokenHash: string;
    scopes: string[];
    projectId: string | null;
  }): ApiTokenRecord {
    const createdAt = new Date().toISOString();
    this.db
      .prepare(
        `INSERT INTO api_tokens (id, name, prefix, token_hash, scopes_json, project_id, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        record.id,
        record.name,
        record.prefix,
        record.tokenHash,
        JSON.stringify(record.scopes),
        record.projectId,
        createdAt,
      );
    return {
      id: record.id,
      name: record.name,
      prefix: record.prefix,
      scopes: record.scopes,
      projectId: record.projectId,
      createdAt,
      revokedAt: null,
    };
  }

  public listApiTokens(): ApiTokenRecord[] {
    const rows = this.db
      .prepare(
        'SELECT id, name, prefix, scopes_json, project_id, created_at, revoked_at FROM api_tokens ORDER BY created_at DESC',
      )
      .all() as Array<Record<string, unknown>>;
    return rows.map((r) => ({
      id: String(r.id),
      name: String(r.name),
      prefix: String(r.prefix),
      scopes: JSON.parse(String(r.scopes_json)) as string[],
      projectId: r.project_id ? String(r.project_id) : null,
      createdAt: String(r.created_at),
      revokedAt: r.revoked_at ? String(r.revoked_at) : null,
    }));
  }

  public verifyApiTokenHash(tokenHash: string): ApiTokenRecord | null {
    const row = this.db
      .prepare(
        'SELECT id, name, prefix, scopes_json, project_id, created_at, revoked_at FROM api_tokens WHERE token_hash = ? AND revoked_at IS NULL',
      )
      .get(tokenHash) as Record<string, unknown> | undefined;
    if (!row) return null;
    return {
      id: String(row.id),
      name: String(row.name),
      prefix: String(row.prefix),
      scopes: JSON.parse(String(row.scopes_json)) as string[],
      projectId: row.project_id ? String(row.project_id) : null,
      createdAt: String(row.created_at),
      revokedAt: null,
    };
  }

  public revokeApiToken(id: string): boolean {
    const res = this.db
      .prepare('UPDATE api_tokens SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL')
      .run(new Date().toISOString(), id);
    return Number(res.changes) > 0;
  }

  public listProjects(): StoredProject[] {
    const rows = this.db
      .prepare('SELECT * FROM projects ORDER BY created_at DESC')
      .all() as Array<Record<string, unknown>>;
    return rows.map(mapProjectRow);
  }

  public getProject(id: string): StoredProject | null {
    const row = this.db.prepare('SELECT * FROM projects WHERE id = ?').get(id) as
      | Record<string, unknown>
      | undefined;
    return row ? mapProjectRow(row) : null;
  }

  public getProjectBySlug(slug: string): StoredProject | null {
    const row = this.db.prepare('SELECT * FROM projects WHERE slug = ?').get(slug) as
      | Record<string, unknown>
      | undefined;
    return row ? mapProjectRow(row) : null;
  }

  public createProject(input: {
    id: string;
    slug: string;
    name: string;
    repositoryUrl: string;
    languages: string[];
    retentionDays: number;
    allowedReplayHosts: string[];
  }): StoredProject {
    const createdAt = new Date().toISOString();
    this.db
      .prepare(
        `INSERT INTO projects (id, slug, name, repository_url, languages_json, retention_days, allowed_replay_hosts_json, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        input.id,
        input.slug,
        input.name,
        input.repositoryUrl,
        JSON.stringify(input.languages),
        input.retentionDays,
        JSON.stringify(input.allowedReplayHosts),
        createdAt,
      );
    return { ...input, createdAt };
  }

  public updateProjectAllowedHosts(projectId: string, hosts: string[]): StoredProject | null {
    const clean = Array.from(new Set(hosts.map((h) => h.trim().toLowerCase()).filter(Boolean)));
    this.db
      .prepare('UPDATE projects SET allowed_replay_hosts_json = ? WHERE id = ?')
      .run(JSON.stringify(clean), projectId);
    return this.getProject(projectId);
  }

  public deleteProject(id: string): boolean {
    const res = this.db.prepare('DELETE FROM projects WHERE id = ?').run(id);
    return Number(res.changes) > 0;
  }

  public listEnvironments(projectId?: string): EnvironmentRecord[] {
    const rows = (
      projectId
        ? this.db
            .prepare('SELECT * FROM environments WHERE project_id = ? ORDER BY created_at ASC')
            .all(projectId)
        : this.db.prepare('SELECT * FROM environments ORDER BY created_at ASC').all()
    ) as Array<Record<string, unknown>>;

    return rows.map((r) => ({
      id: String(r.id),
      projectId: String(r.project_id),
      name: String(r.name),
      kind: String(r.kind) as EnvironmentKind,
      captureBodies: Boolean(r.capture_bodies),
      replayPermitted: Boolean(r.replay_permitted),
    }));
  }

  public createEnvironment(input: {
    id: string;
    projectId: string;
    name: string;
    kind: EnvironmentKind;
  }): EnvironmentRecord {
    const replayPermitted = input.kind !== 'production';
    this.db
      .prepare(
        `INSERT INTO environments (id, project_id, name, kind, capture_bodies, replay_permitted, created_at)
         VALUES (?, ?, ?, ?, 0, ?, ?)`,
      )
      .run(
        input.id,
        input.projectId,
        input.name,
        input.kind,
        replayPermitted ? 1 : 0,
        new Date().toISOString(),
      );
    return {
      id: input.id,
      projectId: input.projectId,
      name: input.name,
      kind: input.kind,
      captureBodies: false,
      replayPermitted,
    };
  }

  public insertEvents(events: CanonicalEvent[]): { inserted: number; deduplicated: number } {
    const stmt = this.db.prepare(`
      INSERT OR IGNORE INTO telemetry_events (
        event_id, dedup_key, schema_version, project_id, environment_id,
        event_type, source, timestamp, trace_id, span_id, parent_span_id,
        service_name, operation_name, duration_ms, status, evidence_class,
        attributes_json, redacted_fields_json, version_tag
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
    `);

    let inserted = 0;
    let deduplicated = 0;

    for (const ev of events) {
      const dedupKey = `${ev.projectId}:${ev.environmentId}:${ev.traceId}:${ev.spanId}:${ev.operationName}`;
      const res = stmt.run(
        ev.eventId,
        dedupKey,
        ev.schemaVersion,
        ev.projectId,
        ev.environmentId,
        ev.eventType,
        ev.source,
        ev.timestamp,
        ev.traceId,
        ev.spanId,
        ev.parentSpanId,
        ev.serviceName,
        ev.operationName,
        ev.durationMs,
        ev.status,
        ev.evidenceClass,
        JSON.stringify(ev.attributes),
        JSON.stringify(ev.redactedFields ?? []),
        ev.versionTag ?? null,
      );
      if (Number(res.changes) > 0) inserted += 1;
      else deduplicated += 1;
    }

    return { inserted, deduplicated };
  }

  public listEvents(projectId: string, limit = 500): CanonicalEvent[] {
    const rows = this.db
      .prepare(
        'SELECT * FROM telemetry_events WHERE project_id = ? ORDER BY timestamp DESC LIMIT ?',
      )
      .all(projectId, limit) as Array<Record<string, unknown>>;

    return rows.map((r) => ({
      eventId: String(r.event_id),
      schemaVersion: String(r.schema_version),
      projectId: String(r.project_id),
      environmentId: String(r.environment_id),
      eventType: String(r.event_type),
      source: String(r.source),
      timestamp: String(r.timestamp),
      traceId: String(r.trace_id),
      spanId: String(r.span_id),
      parentSpanId: r.parent_span_id ? String(r.parent_span_id) : null,
      serviceName: String(r.service_name),
      operationName: String(r.operation_name),
      durationMs: Number(r.duration_ms),
      status: String(r.status) as CanonicalEvent['status'],
      evidenceClass: String(r.evidence_class) as CanonicalEvent['evidenceClass'],
      attributes: JSON.parse(String(r.attributes_json)) as Record<string, string | number | boolean>,
      redactedFields: JSON.parse(String(r.redacted_fields_json)) as string[],
      versionTag: r.version_tag ? String(r.version_tag) : undefined,
    }));
  }

  public getConfirmedWorkflowIds(projectId: string): string[] {
    const rows = this.db
      .prepare('SELECT workflow_id FROM confirmed_workflows WHERE project_id = ?')
      .all(projectId) as Array<{ workflow_id: string }>;
    return rows.map((r) => r.workflow_id);
  }

  public toggleConfirmedWorkflow(projectId: string, workflowId: string): boolean {
    const exists = this.db
      .prepare('SELECT 1 FROM confirmed_workflows WHERE project_id = ? AND workflow_id = ?')
      .get(projectId, workflowId);
    if (exists) {
      this.db
        .prepare('DELETE FROM confirmed_workflows WHERE project_id = ? AND workflow_id = ?')
        .run(projectId, workflowId);
      return false;
    }
    this.db
      .prepare('INSERT INTO confirmed_workflows (project_id, workflow_id, confirmed_at) VALUES (?, ?, ?)')
      .run(projectId, workflowId, new Date().toISOString());
    return true;
  }

  public listContracts(projectId: string): RealityContractRecord[] {
    const rows = this.db
      .prepare('SELECT * FROM contracts WHERE project_id = ? ORDER BY updated_at DESC')
      .all(projectId) as Array<Record<string, unknown>>;
    return rows.map((r) => ({
      id: String(r.id),
      projectId: String(r.project_id),
      contractKey: String(r.contract_key),
      name: String(r.name),
      version: Number(r.version),
      rawYaml: String(r.raw_yaml),
      schemaValid: Boolean(r.schema_valid),
      runtimeVerified: Boolean(r.runtime_verified),
      errors: JSON.parse(String(r.errors_json)) as string[],
      warnings: JSON.parse(String(r.warnings_json)) as string[],
      mappedServices: JSON.parse(String(r.mapped_services_json)) as string[],
      updatedAt: String(r.updated_at),
    }));
  }

  public upsertContract(contract: RealityContractRecord): RealityContractRecord {
    const existing = this.db
      .prepare('SELECT version FROM contracts WHERE id = ? AND project_id = ?')
      .get(contract.id, contract.projectId) as { version: number } | undefined;

    const nextVersion = existing ? existing.version + 1 : contract.version;
    const updatedAt = new Date().toISOString();

    if (existing) {
      this.db
        .prepare(
          `UPDATE contracts SET contract_key=?, name=?, version=?, raw_yaml=?, schema_valid=?,
           runtime_verified=?, errors_json=?, warnings_json=?, mapped_services_json=?, updated_at=?
           WHERE id=? AND project_id=?`,
        )
        .run(
          contract.contractKey,
          contract.name,
          nextVersion,
          contract.rawYaml,
          contract.schemaValid ? 1 : 0,
          0, // Editing a contract always resets runtimeVerified until real scenarios pass
          JSON.stringify(contract.errors),
          JSON.stringify(contract.warnings),
          JSON.stringify(contract.mappedServices),
          updatedAt,
          contract.id,
          contract.projectId,
        );
    } else {
      this.db
        .prepare(
          `INSERT INTO contracts (id, project_id, contract_key, name, version, raw_yaml, schema_valid,
           runtime_verified, errors_json, warnings_json, mapped_services_json, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, 0, ?, ?, ?, ?)`,
        )
        .run(
          contract.id,
          contract.projectId,
          contract.contractKey,
          contract.name,
          nextVersion,
          contract.rawYaml,
          contract.schemaValid ? 1 : 0,
          JSON.stringify(contract.errors),
          JSON.stringify(contract.warnings),
          JSON.stringify(contract.mappedServices),
          updatedAt,
        );
    }

    return {
      ...contract,
      version: nextVersion,
      runtimeVerified: false,
      updatedAt,
    };
  }

  public markMatchingContractsVerified(projectId: string, verified: boolean): void {
    this.db
      .prepare('UPDATE contracts SET runtime_verified = ? WHERE project_id = ? AND schema_valid = 1')
      .run(verified ? 1 : 0, projectId);
  }

  public listScenarios(projectId: string): StoredScenario[] {
    const rows = this.db
      .prepare('SELECT * FROM scenarios WHERE project_id = ? ORDER BY created_at DESC')
      .all(projectId) as Array<Record<string, unknown>>;
    return rows.map(mapScenarioRow);
  }

  public getScenario(projectId: string, scenarioId: string): StoredScenario | null {
    const row = this.db
      .prepare('SELECT * FROM scenarios WHERE id = ? AND project_id = ?')
      .get(scenarioId, projectId) as Record<string, unknown> | undefined;
    return row ? mapScenarioRow(row) : null;
  }

  public insertScenario(scn: StoredScenario): StoredScenario {
    this.db
      .prepare(
        `INSERT INTO scenarios (
          id, project_id, title, category, source_workflow, target_environment_id,
          risk_level, approved, evidence_class, steps_json, assertions_json, prohibited_json,
          http_method, target_url, request_headers_json, request_body, expected_status,
          max_latency_ms, expected_body_substring, prohibited_body_substring, last_run_status, created_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        scn.id,
        scn.projectId,
        scn.title,
        scn.category,
        scn.sourceWorkflow,
        scn.targetEnvironmentId,
        scn.riskLevel,
        scn.approved ? 1 : 0,
        scn.evidenceClass,
        JSON.stringify(scn.steps),
        JSON.stringify(scn.assertions),
        JSON.stringify(scn.prohibitedSideEffects),
        scn.httpMethod,
        scn.targetUrl,
        JSON.stringify(scn.requestHeaders),
        scn.requestBody,
        scn.expectedStatus,
        scn.maxLatencyMs,
        scn.expectedBodySubstring,
        scn.prohibitedBodySubstring,
        scn.lastRunStatus ?? null,
        new Date().toISOString(),
      );
    return scn;
  }

  public approveScenario(projectId: string, scenarioId: string): boolean {
    const res = this.db
      .prepare('UPDATE scenarios SET approved = 1 WHERE id = ? AND project_id = ?')
      .run(scenarioId, projectId);
    return Number(res.changes) > 0;
  }

  public updateScenarioRunStatus(
    projectId: string,
    scenarioId: string,
    status: 'passed' | 'failed' | 'blocked',
  ): void {
    this.db
      .prepare('UPDATE scenarios SET last_run_status = ? WHERE id = ? AND project_id = ?')
      .run(status, scenarioId, projectId);
  }

  public insertExecutionRun(run: ExecutionRun): ExecutionRun {
    this.db
      .prepare(
        `INSERT INTO execution_runs (
          id, project_id, environment_id, environment_name, run_kind, title, status,
          timestamp, duration_ms, summary, evidence_refs_json, missing_inputs_json, approximate_notice
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        run.id,
        run.projectId,
        run.environmentId,
        run.environmentName,
        run.runKind,
        run.title,
        run.status,
        run.timestamp,
        run.durationMs,
        run.summary,
        JSON.stringify(run.evidenceRefs),
        JSON.stringify(run.missingInputs ?? []),
        run.approximateNotice ?? null,
      );
    return run;
  }

  public listExecutionRuns(projectId: string, limit = 100): ExecutionRun[] {
    const rows = this.db
      .prepare('SELECT * FROM execution_runs WHERE project_id = ? ORDER BY timestamp DESC LIMIT ?')
      .all(projectId, limit) as Array<Record<string, unknown>>;
    return rows.map((r) => ({
      id: String(r.id),
      projectId: String(r.project_id),
      environmentId: String(r.environment_id),
      environmentName: String(r.environment_name),
      runKind: String(r.run_kind) as ExecutionRun['runKind'],
      title: String(r.title),
      status: String(r.status) as ExecutionRun['status'],
      timestamp: String(r.timestamp),
      durationMs: Number(r.duration_ms),
      summary: String(r.summary),
      evidenceRefs: JSON.parse(String(r.evidence_refs_json)) as string[],
      missingInputs: JSON.parse(String(r.missing_inputs_json)) as string[],
      approximateNotice: r.approximate_notice ? String(r.approximate_notice) : undefined,
    }));
  }

  public getRedactionPolicy(): RedactionPolicy {
    const row = this.db
      .prepare('SELECT policy_json FROM redaction_policy WHERE id = 1')
      .get() as { policy_json: string } | undefined;
    return row ? (JSON.parse(row.policy_json) as RedactionPolicy) : DEFAULT_REDACTION_POLICY;
  }

  public saveRedactionPolicy(policy: RedactionPolicy): RedactionPolicy {
    this.db
      .prepare('UPDATE redaction_policy SET policy_json = ? WHERE id = 1')
      .run(JSON.stringify(policy));
    return policy;
  }

  public recordAudit(entry: Omit<AuditEntry, 'createdAt'>): void {
    this.db
      .prepare(
        `INSERT INTO audit_logs (id, project_id, actor, action, target, outcome, details_json, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        entry.id,
        entry.projectId,
        entry.actor,
        entry.action,
        entry.target,
        entry.outcome,
        JSON.stringify(entry.details),
        new Date().toISOString(),
      );
  }

  public listAuditLogs(limit = 100): AuditEntry[] {
    const rows = this.db
      .prepare('SELECT * FROM audit_logs ORDER BY created_at DESC LIMIT ?')
      .all(limit) as Array<Record<string, unknown>>;
    return rows.map((r) => ({
      id: String(r.id),
      projectId: r.project_id ? String(r.project_id) : null,
      actor: String(r.actor),
      action: String(r.action),
      target: String(r.target),
      outcome: String(r.outcome),
      details: JSON.parse(String(r.details_json)) as Record<string, unknown>,
      createdAt: String(r.created_at),
    }));
  }

  public ensureWorkspaceProject(input: {
    slug: string;
    name: string;
    rootPath: string;
    languages: string[];
  }): StoredProject {
    const existing = this.getProject(input.slug);
    if (existing) return existing;
    const created = this.createProject({
      id: `ws-${input.slug}`,
      slug: input.slug,
      name: input.name,
      repositoryUrl: input.rootPath,
      languages: input.languages.length > 0 ? input.languages : ['Unknown'],
      retentionDays: 30,
      allowedReplayHosts: ['localhost', '127.0.0.1'],
    });
    return created;
  }

  public recordVerificationResult(record: VerificationResultRecord): VerificationResultRecord {
    this.db
      .prepare(
        `INSERT INTO verification_results (
          id, project_id, source, command_or_scenario, status, exit_code,
          duration_ms, git_branch, git_commit, summary, redacted_output,
          affected_files_json, artifact_refs_json, artifact_sha256, evidence_class, recorded_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      )
      .run(
        record.id,
        record.projectId,
        record.source,
        record.commandOrScenario,
        record.status,
        record.exitCode,
        record.durationMs,
        record.gitBranch,
        record.gitCommit,
        record.summary,
        record.redactedOutput,
        JSON.stringify(record.affectedFiles),
        JSON.stringify(record.artifactRefs ?? []),
        record.artifactSha256 ?? null,
        record.evidenceClass,
        record.recordedAt,
      );
    return record;
  }

  public listVerificationResults(projectId: string, limit = 30): VerificationResultRecord[] {
    const rows = this.db
      .prepare(
        'SELECT * FROM verification_results WHERE project_id = ? ORDER BY recorded_at DESC LIMIT ?',
      )
      .all(projectId, limit) as Array<Record<string, unknown>>;
    return rows.map((r) => ({
      id: String(r.id),
      projectId: String(r.project_id),
      source: String(r.source) as VerificationResultRecord['source'],
      commandOrScenario: String(r.command_or_scenario),
      status: String(r.status) as VerificationResultRecord['status'],
      exitCode: r.exit_code === null || r.exit_code === undefined ? null : Number(r.exit_code),
      durationMs: Number(r.duration_ms),
      gitBranch: r.git_branch ? String(r.git_branch) : null,
      gitCommit: r.git_commit ? String(r.git_commit) : null,
      summary: String(r.summary),
      redactedOutput: String(r.redacted_output ?? ''),
      affectedFiles: JSON.parse(String(r.affected_files_json ?? '[]')) as string[],
      artifactRefs: JSON.parse(String(r.artifact_refs_json ?? '[]')) as string[],
      artifactSha256: r.artifact_sha256 ? String(r.artifact_sha256) : null,
      evidenceClass: (String(r.evidence_class || 'harness_reported') === 'observed'
        ? 'harness_reported'
        : String(r.evidence_class || 'harness_reported')) as VerificationResultRecord['evidenceClass'],
      recordedAt: String(r.recorded_at),
    }));
  }

  public upsertBehaviourMemory(record: BehaviourMemoryRecord): BehaviourMemoryRecord {
    this.db
      .prepare(
        `INSERT INTO behaviour_memory (
          id, project_id, kind, title, summary, evidence_class,
          evidence_refs_json, confidence, stale, updated_at
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(id) DO UPDATE SET
          kind = excluded.kind,
          title = excluded.title,
          summary = excluded.summary,
          evidence_class = excluded.evidence_class,
          evidence_refs_json = excluded.evidence_refs_json,
          confidence = excluded.confidence,
          stale = excluded.stale,
          updated_at = excluded.updated_at`,
      )
      .run(
        record.id,
        record.projectId,
        record.kind,
        record.title,
        record.summary,
        record.evidenceClass,
        JSON.stringify(record.evidenceRefs),
        record.confidence,
        record.stale ? 1 : 0,
        record.updatedAt,
      );
    return record;
  }

  public searchBehaviourMemory(
    projectId: string,
    query?: string,
    limit = 20,
  ): BehaviourMemoryRecord[] {
    const rows = this.db
      .prepare(
        'SELECT * FROM behaviour_memory WHERE project_id = ? ORDER BY updated_at DESC LIMIT ?',
      )
      .all(projectId, Math.max(limit * 2, 50)) as Array<Record<string, unknown>>;
    const all = rows.map((r) => ({
      id: String(r.id),
      projectId: String(r.project_id),
      kind: String(r.kind) as BehaviourMemoryRecord['kind'],
      title: String(r.title),
      summary: String(r.summary),
      evidenceClass: String(r.evidence_class) as BehaviourMemoryRecord['evidenceClass'],
      evidenceRefs: JSON.parse(String(r.evidence_refs_json ?? '[]')) as string[],
      confidence: String(r.confidence) as BehaviourMemoryRecord['confidence'],
      stale: Boolean(r.stale),
      updatedAt: String(r.updated_at),
    }));
    if (!query || !query.trim()) return all.slice(0, limit);
    const q = query.trim().toLowerCase();
    return all
      .filter(
        (m) =>
          m.title.toLowerCase().includes(q) ||
          m.summary.toLowerCase().includes(q) ||
          m.kind.toLowerCase().includes(q),
      )
      .slice(0, limit);
  }

  public close(): void {
    this.db.close();
  }
}

function mapProjectRow(r: Record<string, unknown>): StoredProject {
  return {
    id: String(r.id),
    slug: String(r.slug),
    name: String(r.name),
    repositoryUrl: String(r.repository_url),
    languages: JSON.parse(String(r.languages_json)) as string[],
    retentionDays: Number(r.retention_days),
    allowedReplayHosts: JSON.parse(String(r.allowed_replay_hosts_json)) as string[],
    createdAt: String(r.created_at),
  };
}

function mapScenarioRow(r: Record<string, unknown>): StoredScenario {
  return {
    id: String(r.id),
    projectId: String(r.project_id),
    title: String(r.title),
    category: String(r.category) as ScenarioCategory,
    sourceWorkflow: String(r.source_workflow),
    targetEnvironmentId: String(r.target_environment_id),
    riskLevel: String(r.risk_level) as 'low' | 'medium' | 'high',
    approved: Boolean(r.approved),
    evidenceClass: String(r.evidence_class) as StoredScenario['evidenceClass'],
    steps: JSON.parse(String(r.steps_json)) as string[],
    assertions: JSON.parse(String(r.assertions_json)) as string[],
    prohibitedSideEffects: JSON.parse(String(r.prohibited_json)) as string[],
    httpMethod: String(r.http_method),
    targetUrl: String(r.target_url),
    requestHeaders: JSON.parse(String(r.request_headers_json)) as Record<string, string>,
    requestBody: String(r.request_body),
    expectedStatus: Number(r.expected_status),
    maxLatencyMs: Number(r.max_latency_ms),
    expectedBodySubstring: String(r.expected_body_substring),
    prohibitedBodySubstring: String(r.prohibited_body_substring),
    lastRunStatus: r.last_run_status
      ? (String(r.last_run_status) as 'passed' | 'failed' | 'blocked')
      : undefined,
  };
}
