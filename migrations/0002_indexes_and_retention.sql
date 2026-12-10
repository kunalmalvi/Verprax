-- Verprax Local SQLite Schema (Migration 0002)
-- Adds retention metadata tracking and composite query indexes for fast workspace intelligence retrieval.

CREATE TABLE IF NOT EXISTS retention_runs (
    id TEXT PRIMARY KEY,
    workspace_id TEXT NOT NULL REFERENCES workspaces(id) ON DELETE CASCADE,
    cutoff_iso TEXT NOT NULL,
    deleted_events INTEGER NOT NULL DEFAULT 0,
    executed_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_retention_workspace ON retention_runs(workspace_id, executed_at DESC);

CREATE INDEX IF NOT EXISTS idx_events_workspace_observed_at ON telemetry_events(workspace_id, observed_at DESC);
CREATE INDEX IF NOT EXISTS idx_memory_workspace_stale ON behaviour_memory(workspace_id, stale, updated_at DESC);
CREATE INDEX IF NOT EXISTS idx_verifications_workspace_status ON verification_results(workspace_id, status, recorded_at DESC);
