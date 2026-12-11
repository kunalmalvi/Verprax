use chrono::{DateTime, Duration as ChronoDuration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{
    Row, SqlitePool,
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;
use verprax_domain::{
    BehaviourMemoryEntry, CanonicalEvent, EnvironmentId, EventCategory, EventStatus, EvidenceClass,
    ProjectId, VerificationRecord,
};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredContract {
    pub id: String,
    pub workspace_id: String,
    pub contract_key: String,
    pub name: String,
    pub version: i64,
    pub source_path: Option<String>,
    pub raw_yaml: String,
    pub schema_valid: bool,
    pub runtime_verified: bool,
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub mapped_services: Vec<String>,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoredScenario {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub category: String,
    pub source_workflow: String,
    pub target_environment: String,
    pub risk_level: String,
    pub evidence_class: EvidenceClass,
    pub steps: Vec<String>,
    pub assertions: Vec<String>,
    pub prohibited: Vec<String>,
    pub http_method: Option<String>,
    pub target_url: Option<String>,
    pub expected_status: Option<i64>,
    pub max_latency_ms: Option<i64>,
    pub last_run_status: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DatabaseDiagnostics {
    pub db_path: String,
    pub integrity_ok: bool,
    pub applied_migrations: i64,
    pub workspace_count: i64,
    pub telemetry_event_count: i64,
    pub verification_count: i64,
}

#[derive(Clone)]
pub struct LocalDatabase {
    pool: SqlitePool,
    db_path: PathBuf,
}

impl LocalDatabase {
    /// Resolves the default OS-local SQLite path (`~/.local/share/verprax/verprax.db` or `VERPRAX_DB_PATH`).
    pub fn default_db_path() -> PathBuf {
        if let Ok(custom) = std::env::var("VERPRAX_DB_PATH")
            && !custom.trim().is_empty()
        {
            return PathBuf::from(custom.trim());
        }
        let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join("verprax").join("verprax.db")
    }

    pub async fn open_local(path: Option<PathBuf>) -> Result<Self, sqlx::Error> {
        let db_path = path.unwrap_or_else(Self::default_db_path);
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        let opts = SqliteConnectOptions::from_str(&format!("sqlite://{}", db_path.display()))?
            .create_if_missing(true)
            .foreign_keys(true)
            .journal_mode(SqliteJournalMode::Wal)
            .busy_timeout(Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await?;

        let instance = Self { pool, db_path };
        instance.run_migrations().await?;
        Ok(instance)
    }

    pub async fn open_in_memory() -> Result<Self, sqlx::Error> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")?
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await?;
        let instance = Self {
            pool,
            db_path: PathBuf::from(":memory:"),
        };
        instance.run_migrations().await?;
        Ok(instance)
    }

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn path(&self) -> &PathBuf {
        &self.db_path
    }

    /// Runs formal versioned SQLx migrations safely and idempotently (never splits SQL on `;`).
    pub async fn run_migrations(&self) -> Result<(), sqlx::Error> {
        MIGRATOR
            .run(&self.pool)
            .await
            .map_err(|e| sqlx::Error::Protocol(format!("migration failed: {e}")))
    }

    /// Upserts a workspace anchored on canonical `root_path` (supports duplicate folder names cleanly).
    #[allow(clippy::too_many_arguments)]
    pub async fn upsert_workspace(
        &self,
        workspace_id: &str,
        slug: &str,
        name: &str,
        root_path: &str,
        git_root: Option<&str>,
        git_branch: Option<&str>,
        languages: &[String],
        frameworks: &[String],
        monorepo_packages: &[String],
        test_commands: &[String],
    ) -> Result<String, sqlx::Error> {
        let now = Utc::now().to_rfc3339();
        let existing: Option<(String,)> =
            sqlx::query_as("SELECT id FROM workspaces WHERE root_path = ?1")
                .bind(root_path)
                .fetch_optional(&self.pool)
                .await?;

        let langs_json = serde_json::to_string(languages).unwrap_or_else(|_| "[]".into());
        let fw_json = serde_json::to_string(frameworks).unwrap_or_else(|_| "[]".into());
        let pkg_json = serde_json::to_string(monorepo_packages).unwrap_or_else(|_| "[]".into());
        let test_json = serde_json::to_string(test_commands).unwrap_or_else(|_| "[]".into());

        if let Some((id,)) = existing {
            sqlx::query(
                r#"
                UPDATE workspaces
                SET slug = ?1, name = ?2, git_root = ?3, git_branch = ?4,
                    languages_json = ?5, frameworks_json = ?6, monorepo_packages_json = ?7,
                    test_commands_json = ?8, last_indexed_at = ?9
                WHERE id = ?10
                "#,
            )
            .bind(slug)
            .bind(name)
            .bind(git_root)
            .bind(git_branch)
            .bind(&langs_json)
            .bind(&fw_json)
            .bind(&pkg_json)
            .bind(&test_json)
            .bind(&now)
            .bind(&id)
            .execute(&self.pool)
            .await?;
            return Ok(id);
        }

        sqlx::query(
            r#"
            INSERT INTO workspaces (
                id, slug, name, root_path, git_root, git_branch,
                languages_json, frameworks_json, monorepo_packages_json,
                test_commands_json, last_indexed_at, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)
            "#,
        )
        .bind(workspace_id)
        .bind(slug)
        .bind(name)
        .bind(root_path)
        .bind(git_root)
        .bind(git_branch)
        .bind(&langs_json)
        .bind(&fw_json)
        .bind(&pkg_json)
        .bind(&test_json)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(workspace_id.to_string())
    }

    pub async fn insert_telemetry_events(
        &self,
        workspace_id: &str,
        environment_name: &str,
        events: &[CanonicalEvent],
    ) -> Result<usize, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let mut inserted = 0usize;
        for ev in events {
            let fingerprint = format!(
                "{}:{}:{}:{}",
                environment_name, ev.trace_id, ev.span_id, ev.operation_name
            );
            let attrs_json = serde_json::to_string(&ev.attributes).unwrap_or_else(|_| "{}".into());
            let res = sqlx::query(
                r#"
                INSERT OR IGNORE INTO telemetry_events (
                    workspace_id, event_id, schema_version, environment_name,
                    event_type, source, observed_at, trace_id, span_id,
                    parent_span_id, service_name, operation_name, duration_ms,
                    status, evidence_class, attributes_json, redacted_fields_json, fingerprint
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, '[]', ?17)
                "#,
            )
            .bind(workspace_id)
            .bind(&ev.event_id)
            .bind(&ev.schema_version)
            .bind(environment_name)
            .bind(&ev.event_type)
            .bind(&ev.source)
            .bind(ev.timestamp.to_rfc3339())
            .bind(&ev.trace_id)
            .bind(&ev.span_id)
            .bind(&ev.parent_span_id)
            .bind(&ev.service_name)
            .bind(&ev.operation_name)
            .bind(ev.duration_ms as i64)
            .bind(ev.status.as_str())
            .bind(ev.evidence_class.as_str())
            .bind(&attrs_json)
            .bind(&fingerprint)
            .execute(&mut *tx)
            .await?;
            if res.rows_affected() > 0 {
                inserted += 1;
            }
        }
        tx.commit().await?;
        Ok(inserted)
    }

    pub async fn list_events(
        &self,
        workspace_id: &str,
        limit: i64,
    ) -> Result<Vec<CanonicalEvent>, sqlx::Error> {
        let rows = sqlx::query(
            r#"
            SELECT event_id, schema_version, event_type, source, observed_at, trace_id,
                   span_id, parent_span_id, service_name, operation_name, duration_ms,
                   status, evidence_class, attributes_json
            FROM telemetry_events
            WHERE workspace_id = ?1
            ORDER BY observed_at DESC
            LIMIT ?2
            "#,
        )
        .bind(workspace_id)
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;

        let proj_id = ProjectId(Uuid::nil());
        let env_id = EnvironmentId(Uuid::nil());
        Ok(rows
            .into_iter()
            .map(|r| {
                let ts_str: String = r.get("observed_at");
                let ts = DateTime::parse_from_rfc3339(&ts_str)
                    .map(|d| d.with_timezone(&Utc))
                    .unwrap_or_else(|_| Utc::now());
                let attrs_raw: String = r.get("attributes_json");
                let attributes: BTreeMap<String, serde_json::Value> =
                    serde_json::from_str(&attrs_raw).unwrap_or_default();
                let status_str: String = r.get("status");
                let ev_class_str: String = r.get("evidence_class");
                CanonicalEvent {
                    event_id: r.get("event_id"),
                    schema_version: r.get("schema_version"),
                    project_id: proj_id,
                    environment_id: env_id,
                    event_type: r.get("event_type"),
                    category: EventCategory::Span,
                    source: r.get("source"),
                    timestamp: ts,
                    trace_id: r.get("trace_id"),
                    span_id: r.get("span_id"),
                    parent_span_id: r.get("parent_span_id"),
                    service_name: r.get("service_name"),
                    operation_name: r.get("operation_name"),
                    duration_ms: r.get::<i64, _>("duration_ms").max(0) as u64,
                    status: EventStatus::parse(&status_str),
                    evidence_class: EvidenceClass::parse(&ev_class_str),
                    attributes,
                }
            })
            .collect())
    }

    pub async fn get_trace_events(
        &self,
        workspace_id: &str,
        trace_id: &str,
    ) -> Result<Vec<CanonicalEvent>, sqlx::Error> {
        let all = self.list_events(workspace_id, 500).await?;
        Ok(all.into_iter().filter(|e| e.trace_id == trace_id).collect())
    }

    pub async fn upsert_behaviour_memory(
        &self,
        entry: &BehaviourMemoryEntry,
    ) -> Result<(), sqlx::Error> {
        let refs_json = serde_json::to_string(&entry.evidence_refs).unwrap_or_else(|_| "[]".into());
        sqlx::query(
            r#"
            INSERT INTO behaviour_memory (
                id, workspace_id, kind, title, summary, evidence_class,
                evidence_refs_json, confidence, stale, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(id) DO UPDATE SET
                kind = excluded.kind,
                title = excluded.title,
                summary = excluded.summary,
                evidence_class = excluded.evidence_class,
                evidence_refs_json = excluded.evidence_refs_json,
                confidence = excluded.confidence,
                stale = excluded.stale,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&entry.id)
        .bind(&entry.workspace_id)
        .bind(&entry.kind)
        .bind(&entry.title)
        .bind(&entry.summary)
        .bind(entry.evidence_class.as_str())
        .bind(&refs_json)
        .bind(&entry.confidence)
        .bind(if entry.stale { 1 } else { 0 })
        .bind(entry.updated_at.to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn search_behaviour_memory(
        &self,
        workspace_id: &str,
        query: Option<&str>,
        limit: i64,
    ) -> Result<Vec<BehaviourMemoryEntry>, sqlx::Error> {
        let rows = if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
            let pattern = format!("%{}%", q.to_ascii_lowercase());
            sqlx::query(
                r#"
                SELECT id, workspace_id, kind, title, summary, evidence_class,
                       evidence_refs_json, confidence, stale, updated_at
                FROM behaviour_memory
                WHERE workspace_id = ?1
                  AND (LOWER(title) LIKE ?2 OR LOWER(summary) LIKE ?2 OR LOWER(kind) LIKE ?2)
                ORDER BY stale ASC, updated_at DESC
                LIMIT ?3
                "#,
            )
            .bind(workspace_id)
            .bind(&pattern)
            .bind(limit.clamp(1, 50))
            .fetch_all(&self.pool)
            .await?
        } else {
            sqlx::query(
                r#"
                SELECT id, workspace_id, kind, title, summary, evidence_class,
                       evidence_refs_json, confidence, stale, updated_at
                FROM behaviour_memory
                WHERE workspace_id = ?1
                ORDER BY stale ASC, updated_at DESC
                LIMIT ?2
                "#,
            )
            .bind(workspace_id)
            .bind(limit.clamp(1, 50))
            .fetch_all(&self.pool)
            .await?
        };

        Ok(rows
            .into_iter()
            .map(|r| {
                let refs_raw: String = r.get("evidence_refs_json");
                let ts_raw: String = r.get("updated_at");
                let ev_cls: String = r.get("evidence_class");
                BehaviourMemoryEntry {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    kind: r.get("kind"),
                    title: r.get("title"),
                    summary: r.get("summary"),
                    evidence_class: EvidenceClass::parse(&ev_cls),
                    evidence_refs: serde_json::from_str(&refs_raw).unwrap_or_default(),
                    confidence: r.get("confidence"),
                    stale: r.get::<i64, _>("stale") != 0,
                    updated_at: DateTime::parse_from_rfc3339(&ts_raw)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                }
            })
            .collect())
    }

    pub async fn upsert_contract(&self, contract: &StoredContract) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            INSERT INTO reality_contracts (
                id, workspace_id, contract_key, name, version, source_path, raw_yaml,
                schema_valid, runtime_verified, errors_json, warnings_json, mapped_services_json, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
            ON CONFLICT(workspace_id, contract_key, version) DO UPDATE SET
                name = excluded.name,
                source_path = excluded.source_path,
                raw_yaml = excluded.raw_yaml,
                schema_valid = excluded.schema_valid,
                errors_json = excluded.errors_json,
                warnings_json = excluded.warnings_json,
                mapped_services_json = excluded.mapped_services_json,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&contract.id)
        .bind(&contract.workspace_id)
        .bind(&contract.contract_key)
        .bind(&contract.name)
        .bind(contract.version)
        .bind(&contract.source_path)
        .bind(&contract.raw_yaml)
        .bind(if contract.schema_valid { 1 } else { 0 })
        .bind(if contract.runtime_verified { 1 } else { 0 })
        .bind(serde_json::to_string(&contract.errors).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(&contract.warnings).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(&contract.mapped_services).unwrap_or_else(|_| "[]".into()))
        .bind(&contract.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_contracts(
        &self,
        workspace_id: &str,
    ) -> Result<Vec<StoredContract>, sqlx::Error> {
        let rows = sqlx::query(
            r#"
            SELECT id, workspace_id, contract_key, name, version, source_path, raw_yaml,
                   schema_valid, runtime_verified, errors_json, warnings_json,
                   mapped_services_json, updated_at
            FROM reality_contracts
            WHERE workspace_id = ?1
            ORDER BY contract_key ASC, version DESC
            "#,
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| StoredContract {
                id: r.get("id"),
                workspace_id: r.get("workspace_id"),
                contract_key: r.get("contract_key"),
                name: r.get("name"),
                version: r.get("version"),
                source_path: r.get("source_path"),
                raw_yaml: r.get("raw_yaml"),
                schema_valid: r.get::<i64, _>("schema_valid") != 0,
                runtime_verified: r.get::<i64, _>("runtime_verified") != 0,
                errors: serde_json::from_str(&r.get::<String, _>("errors_json"))
                    .unwrap_or_default(),
                warnings: serde_json::from_str(&r.get::<String, _>("warnings_json"))
                    .unwrap_or_default(),
                mapped_services: serde_json::from_str(&r.get::<String, _>("mapped_services_json"))
                    .unwrap_or_default(),
                updated_at: r.get("updated_at"),
            })
            .collect())
    }

    pub async fn upsert_scenario(&self, scenario: &StoredScenario) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            INSERT INTO scenarios (
                id, workspace_id, title, category, source_workflow, target_environment,
                risk_level, evidence_class, steps_json, assertions_json, prohibited_json,
                http_method, target_url, expected_status, max_latency_ms, last_run_status, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)
            ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                last_run_status = excluded.last_run_status
            "#,
        )
        .bind(&scenario.id)
        .bind(&scenario.workspace_id)
        .bind(&scenario.title)
        .bind(&scenario.category)
        .bind(&scenario.source_workflow)
        .bind(&scenario.target_environment)
        .bind(&scenario.risk_level)
        .bind(scenario.evidence_class.as_str())
        .bind(serde_json::to_string(&scenario.steps).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(&scenario.assertions).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(&scenario.prohibited).unwrap_or_else(|_| "[]".into()))
        .bind(&scenario.http_method)
        .bind(&scenario.target_url)
        .bind(scenario.expected_status)
        .bind(scenario.max_latency_ms)
        .bind(&scenario.last_run_status)
        .bind(&scenario.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_scenarios(
        &self,
        workspace_id: &str,
    ) -> Result<Vec<StoredScenario>, sqlx::Error> {
        let rows = sqlx::query(
            r#"
            SELECT id, workspace_id, title, category, source_workflow, target_environment,
                   risk_level, evidence_class, steps_json, assertions_json, prohibited_json,
                   http_method, target_url, expected_status, max_latency_ms, last_run_status, created_at
            FROM scenarios
            WHERE workspace_id = ?1
            ORDER BY created_at DESC
            LIMIT 100
            "#,
        )
        .bind(workspace_id)
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let ev_cls: String = r.get("evidence_class");
                StoredScenario {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    title: r.get("title"),
                    category: r.get("category"),
                    source_workflow: r.get("source_workflow"),
                    target_environment: r.get("target_environment"),
                    risk_level: r.get("risk_level"),
                    evidence_class: EvidenceClass::parse(&ev_cls),
                    steps: serde_json::from_str(&r.get::<String, _>("steps_json"))
                        .unwrap_or_default(),
                    assertions: serde_json::from_str(&r.get::<String, _>("assertions_json"))
                        .unwrap_or_default(),
                    prohibited: serde_json::from_str(&r.get::<String, _>("prohibited_json"))
                        .unwrap_or_default(),
                    http_method: r.get("http_method"),
                    target_url: r.get("target_url"),
                    expected_status: r.get("expected_status"),
                    max_latency_ms: r.get("max_latency_ms"),
                    last_run_status: r.get("last_run_status"),
                    created_at: r.get("created_at"),
                }
            })
            .collect())
    }

    /// Records a verification result while enforcing truthful evidence provenance:
    /// harness submissions default to `HarnessReported`, promoting to `ArtifactCorrelated`
    /// only when verified artifact references/SHA-256 digests are supplied.
    pub async fn record_verification_result(
        &self,
        record: &VerificationRecord,
    ) -> Result<String, sqlx::Error> {
        let effective_class = if record.evidence_class == EvidenceClass::RuntimeObserved {
            EvidenceClass::RuntimeObserved
        } else if !record.artifact_refs.is_empty() && record.artifact_sha256.is_some() {
            EvidenceClass::ArtifactCorrelated
        } else {
            EvidenceClass::HarnessReported
        };

        sqlx::query(
            r#"
            INSERT INTO verification_results (
                id, workspace_id, source, command_or_scenario, working_directory,
                test_framework, status, exit_code, duration_ms, git_branch, git_commit,
                summary, redacted_output, affected_files_json, artifact_refs_json,
                artifact_sha256, evidence_class, recorded_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
            "#,
        )
        .bind(&record.id)
        .bind(&record.workspace_id)
        .bind(&record.source)
        .bind(&record.command_or_scenario)
        .bind(&record.working_directory)
        .bind(&record.test_framework)
        .bind(&record.status)
        .bind(record.exit_code)
        .bind(record.duration_ms)
        .bind(&record.git_branch)
        .bind(&record.git_commit)
        .bind(&record.summary)
        .bind(&record.redacted_output)
        .bind(serde_json::to_string(&record.affected_files).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(&record.artifact_refs).unwrap_or_else(|_| "[]".into()))
        .bind(&record.artifact_sha256)
        .bind(effective_class.as_str())
        .bind(record.recorded_at.to_rfc3339())
        .execute(&self.pool)
        .await?;

        Ok(record.id.clone())
    }

    pub async fn list_verification_results(
        &self,
        workspace_id: &str,
        limit: i64,
    ) -> Result<Vec<VerificationRecord>, sqlx::Error> {
        let rows = sqlx::query(
            r#"
            SELECT id, workspace_id, source, command_or_scenario, working_directory,
                   test_framework, status, exit_code, duration_ms, git_branch, git_commit,
                   summary, redacted_output, affected_files_json, artifact_refs_json,
                   artifact_sha256, evidence_class, recorded_at
            FROM verification_results
            WHERE workspace_id = ?1
            ORDER BY recorded_at DESC
            LIMIT ?2
            "#,
        )
        .bind(workspace_id)
        .bind(limit.clamp(1, 50))
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| {
                let ts_raw: String = r.get("recorded_at");
                let ev_cls: String = r.get("evidence_class");
                VerificationRecord {
                    id: r.get("id"),
                    workspace_id: r.get("workspace_id"),
                    source: r.get("source"),
                    command_or_scenario: r.get("command_or_scenario"),
                    working_directory: r.get("working_directory"),
                    test_framework: r.get("test_framework"),
                    status: r.get("status"),
                    exit_code: r.get("exit_code"),
                    duration_ms: r.get("duration_ms"),
                    git_branch: r.get("git_branch"),
                    git_commit: r.get("git_commit"),
                    summary: r.get("summary"),
                    redacted_output: r.get("redacted_output"),
                    affected_files: serde_json::from_str(
                        &r.get::<String, _>("affected_files_json"),
                    )
                    .unwrap_or_default(),
                    artifact_refs: serde_json::from_str(&r.get::<String, _>("artifact_refs_json"))
                        .unwrap_or_default(),
                    artifact_sha256: r.get("artifact_sha256"),
                    evidence_class: EvidenceClass::parse(&ev_cls),
                    recorded_at: DateTime::parse_from_rfc3339(&ts_raw)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                }
            })
            .collect())
    }

    pub async fn record_audit(
        &self,
        workspace_id: Option<&str>,
        actor: &str,
        action: &str,
        target: &str,
        outcome: &str,
        details: &serde_json::Value,
    ) -> Result<(), sqlx::Error> {
        let id = format!("aud-{}", &Uuid::new_v4().simple().to_string()[..10]);
        sqlx::query(
            r#"
            INSERT INTO audit_logs (id, workspace_id, actor, action, target, outcome, details_json, created_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            "#,
        )
        .bind(&id)
        .bind(workspace_id)
        .bind(actor)
        .bind(action)
        .bind(target)
        .bind(outcome)
        .bind(details.to_string())
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn count_workspace_events(&self, workspace_id: &str) -> Result<i64, sqlx::Error> {
        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM telemetry_events WHERE workspace_id = ?1")
                .bind(workspace_id)
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }

    /// Prunes expired raw telemetry events older than `retention_days` while preserving derived memory & contracts.
    pub async fn prune_expired_telemetry(
        &self,
        workspace_id: &str,
        retention_days: i64,
    ) -> Result<u64, sqlx::Error> {
        let cutoff = (Utc::now() - ChronoDuration::days(retention_days.max(1))).to_rfc3339();
        let res = sqlx::query(
            "DELETE FROM telemetry_events WHERE workspace_id = ?1 AND observed_at < ?2",
        )
        .bind(workspace_id)
        .bind(&cutoff)
        .execute(&self.pool)
        .await?;
        let deleted = res.rows_affected();

        let run_id = format!("ret-{}", &Uuid::new_v4().simple().to_string()[..10]);
        sqlx::query(
            "INSERT INTO retention_runs (id, workspace_id, cutoff_iso, deleted_events, executed_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(&run_id)
        .bind(workspace_id)
        .bind(&cutoff)
        .bind(deleted as i64)
        .bind(Utc::now().to_rfc3339())
        .execute(&self.pool)
        .await?;

        Ok(deleted)
    }

    /// Creates a consistent, WAL-safe snapshot backup using SQLite's `VACUUM INTO`.
    /// Never overwrites an existing backup file silently.
    pub async fn backup_to_path(&self, destination: &Path) -> Result<(), sqlx::Error> {
        if destination.exists() {
            return Err(sqlx::Error::Protocol(format!(
                "refusing to overwrite existing backup at '{}'",
                destination.display()
            )));
        }
        if let Some(parent) = destination.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        sqlx::query("VACUUM INTO ?1")
            .bind(destination.to_string_lossy().to_string())
            .execute(&self.pool)
            .await?;
        Ok(())
    }

    pub async fn diagnostics(&self) -> Result<DatabaseDiagnostics, sqlx::Error> {
        let (integrity,): (String,) = sqlx::query_as("PRAGMA integrity_check")
            .fetch_one(&self.pool)
            .await?;
        let (applied_migrations,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&self.pool)
            .await
            .unwrap_or((0,));
        let (workspace_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM workspaces")
            .fetch_one(&self.pool)
            .await?;
        let (telemetry_event_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM telemetry_events")
                .fetch_one(&self.pool)
                .await?;
        let (verification_count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM verification_results")
                .fetch_one(&self.pool)
                .await?;

        Ok(DatabaseDiagnostics {
            db_path: self.db_path.to_string_lossy().to_string(),
            integrity_ok: integrity.eq_ignore_ascii_case("ok"),
            applied_migrations,
            workspace_count,
            telemetry_event_count,
            verification_count,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn supports_duplicate_workspace_folder_names_without_collision() {
        let db = LocalDatabase::open_in_memory().await.unwrap();
        let ws1 = db
            .upsert_workspace(
                "ws-aaa",
                "api",
                "api",
                "/team-a/api",
                None,
                Some("main"),
                &[],
                &[],
                &[],
                &[],
            )
            .await
            .unwrap();
        let ws2 = db
            .upsert_workspace(
                "ws-bbb",
                "api",
                "api",
                "/team-b/api",
                None,
                Some("main"),
                &[],
                &[],
                &[],
                &[],
            )
            .await
            .unwrap();
        assert_ne!(ws1, ws2);
        let diag = db.diagnostics().await.unwrap();
        assert!(diag.integrity_ok);
        assert_eq!(diag.workspace_count, 2);
        assert_eq!(diag.applied_migrations, 2);
    }

    #[tokio::test]
    async fn enforces_harness_reported_vs_artifact_correlated_provenance() {
        let db = LocalDatabase::open_in_memory().await.unwrap();
        db.upsert_workspace(
            "ws-1",
            "demo",
            "demo",
            "/demo",
            None,
            None,
            &[],
            &[],
            &[],
            &[],
        )
        .await
        .unwrap();

        let self_reported = VerificationRecord {
            id: "ver-1".into(),
            workspace_id: "ws-1".into(),
            source: "harness_test".into(),
            command_or_scenario: "cargo test".into(),
            working_directory: Some("/demo".into()),
            test_framework: Some("cargo-test".into()),
            status: "passed".into(),
            exit_code: Some(0),
            duration_ms: 120,
            git_branch: Some("main".into()),
            git_commit: Some("abc1234".into()),
            summary: "10 passed".into(),
            redacted_output: "".into(),
            affected_files: vec![],
            artifact_refs: vec![],
            artifact_sha256: None,
            evidence_class: EvidenceClass::HarnessReported,
            recorded_at: Utc::now(),
        };
        db.record_verification_result(&self_reported).await.unwrap();

        let corroborated = VerificationRecord {
            id: "ver-2".into(),
            artifact_refs: vec!["target/junit.xml".into()],
            artifact_sha256: Some("deadbeef".into()),
            ..self_reported
        };
        db.record_verification_result(&corroborated).await.unwrap();

        let list = db.list_verification_results("ws-1", 10).await.unwrap();
        let r1 = list.iter().find(|r| r.id == "ver-1").unwrap();
        let r2 = list.iter().find(|r| r.id == "ver-2").unwrap();
        assert_eq!(r1.evidence_class, EvidenceClass::HarnessReported);
        assert_eq!(r2.evidence_class, EvidenceClass::ArtifactCorrelated);
    }

    #[tokio::test]
    async fn wal_safe_backup_creates_valid_copy_and_refuses_overwrite() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("verprax.db");
        let backup_path = dir.path().join("verprax-backup.db");
        let db = LocalDatabase::open_local(Some(db_path)).await.unwrap();
        db.upsert_workspace("ws-bk", "bk", "bk", "/bk", None, None, &[], &[], &[], &[])
            .await
            .unwrap();

        db.backup_to_path(&backup_path).await.unwrap();
        assert!(backup_path.exists());
        assert!(db.backup_to_path(&backup_path).await.is_err());

        let restored = LocalDatabase::open_local(Some(backup_path)).await.unwrap();
        assert_eq!(restored.diagnostics().await.unwrap().workspace_count, 1);
    }
}
