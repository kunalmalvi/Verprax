-- Verprax Local-First Embedded SQLite Schema (Migration 0001)
-- Canonical workspace identity is anchored on `root_path` (UNIQUE); `slug` is a non-unique
-- display/search identifier so separate directories sharing a folder name never collide.

CREATE TABLE IF NOT EXISTS workspaces (
    id TEXT PRIMARY KEY,
    slug TEXT NOT NULL,
    name TEXT NOT NULL,
    root_path TEXT NOT NULL UNIQUE,
    git_root TEXT,
    git_branch TEXT,
    languages_json TEXT NOT NULL DEFAULT '[]',
    frameworks_json TEXT NOT NULL DEFAULT '[]',
    monorepo_packages_json TEXT NOT NULL DEFAULT '[]',
    test_commands_json TEXT NOT NULL DEFAULT '[]',
    allowed_replay_hosts_json TEXT NOT NULL DEFAULT '["localhost","127.0.0.1"]',
    retention_days INTEGER NOT NULL DEFAULT 30,
    last_indexed_at TEXT NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_workspaces_slug ON workspaces(slug);

CREATE TABLE IF NOT EXISTS telemetry_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    event_id TEXT NOT NULL,
    schema_version TEXT NOT NULL DEFAULT '1.0',
    environment_name TEXT NOT NULL DEFAULT 'local',
    event_type TEXT NOT NULL,
    source TEXT NOT NULL,
    observed_at TEXT NOT NULL,
    trace_id TEXT NOT NULL,
    span_id TEXT NOT NULL,
    parent_span_id TEXT,
    service_name TEXT NOT NULL,
    operation_name TEXT NOT NULL,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    evidence_class TEXT NOT NULL DEFAULT 'runtime_observed',
    attributes_json TEXT NOT NULL DEFAULT '{}',
    redacted_fields_json TEXT NOT NULL DEFAULT '[]',
    fingerprint TEXT NOT NULL,
    UNIQUE(workspace_id, fingerprint)
);
CREATE INDEX IF NOT EXISTS idx_events_workspace_trace ON telemetry_events(workspace_id, trace_id);
CREATE INDEX IF NOT EXISTS idx_events_workspace_status ON telemetry_events(workspace_id, status, observed_at DESC);
CREATE INDEX IF NOT EXISTS idx_events_workspace_service ON telemetry_events(workspace_id, service_name, operation_name);

CREATE TABLE IF NOT EXISTS behaviour_memory (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    kind TEXT NOT NULL, -- workflow | failure_pattern | edge_case | regression | dependency
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    evidence_class TEXT NOT NULL DEFAULT 'inferred',
    evidence_refs_json TEXT NOT NULL DEFAULT '[]',
    confidence TEXT NOT NULL DEFAULT 'medium',
    stale INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_memory_workspace_kind ON behaviour_memory(workspace_id, kind);

CREATE TABLE IF NOT EXISTS reality_contracts (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    contract_key TEXT NOT NULL,
    name TEXT NOT NULL,
    version INTEGER NOT NULL DEFAULT 1,
    source_path TEXT,
    raw_yaml TEXT NOT NULL,
    schema_valid INTEGER NOT NULL DEFAULT 0,
    runtime_verified INTEGER NOT NULL DEFAULT 0,
    errors_json TEXT NOT NULL DEFAULT '[]',
    warnings_json TEXT NOT NULL DEFAULT '[]',
    mapped_services_json TEXT NOT NULL DEFAULT '[]',
    updated_at TEXT NOT NULL,
    UNIQUE(workspace_id, contract_key, version)
);
CREATE INDEX IF NOT EXISTS idx_contracts_workspace ON reality_contracts(workspace_id, contract_key);

CREATE TABLE IF NOT EXISTS scenarios (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    title TEXT NOT NULL,
    category TEXT NOT NULL,
    source_workflow TEXT NOT NULL,
    target_environment TEXT NOT NULL DEFAULT 'local',
    risk_level TEXT NOT NULL DEFAULT 'medium',
    evidence_class TEXT NOT NULL DEFAULT 'declared',
    steps_json TEXT NOT NULL DEFAULT '[]',
    assertions_json TEXT NOT NULL DEFAULT '[]',
    prohibited_json TEXT NOT NULL DEFAULT '[]',
    http_method TEXT,
    target_url TEXT,
    expected_status INTEGER,
    max_latency_ms INTEGER,
    last_run_status TEXT,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_scenarios_workspace ON scenarios(workspace_id, category);

CREATE TABLE IF NOT EXISTS verification_results (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    source TEXT NOT NULL, -- harness_test | artifact_corroborated | scenario_adapter | contract_check
    command_or_scenario TEXT NOT NULL,
    working_directory TEXT,
    test_framework TEXT,
    status TEXT NOT NULL, -- passed | failed | blocked | inconclusive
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
CREATE INDEX IF NOT EXISTS idx_verifications_workspace ON verification_results(workspace_id, recorded_at DESC);

CREATE TABLE IF NOT EXISTS audit_logs (
    id TEXT PRIMARY KEY,
    workspace_id TEXT,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT NOT NULL,
    outcome TEXT NOT NULL,
    details_json TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_audit_created ON audit_logs(created_at DESC);
