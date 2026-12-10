use chrono::Utc;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions},
    SqlitePool,
};
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;
use uuid::Uuid;

#[derive(Clone)]
pub struct LocalDatabase {
    pool: SqlitePool,
    db_path: PathBuf,
}

impl LocalDatabase {
    /// Resolves the default OS-local SQLite path (~/.local/share/verprax/verprax.db or VERPRAX_DB_PATH).
    pub fn default_db_path() -> PathBuf {
        let env_key = verprax_brand::env_var("DB_PATH");
        if let Ok(custom) = std::env::var(&env_key) {
            if !custom.trim().is_empty() {
                return PathBuf::from(custom.trim());
            }
        }
        let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
        base.join(verprax_brand::current().brand.slug.as_str())
            .join("verprax.db")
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

    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    pub fn path(&self) -> &PathBuf {
        &self.db_path
    }

    pub async fn run_migrations(&self) -> Result<(), sqlx::Error> {
        let schema = include_str!("../../../migrations/0001_local_sqlite_schema.sql");
        for statement in schema.split(';') {
            let trimmed = statement.trim();
            if !trimmed.is_empty() && !trimmed.starts_with("--") {
                sqlx::query(trimmed).execute(&self.pool).await?;
            }
        }
        Ok(())
    }

    pub async fn upsert_workspace(
        &self,
        slug: &str,
        name: &str,
        root_path: &str,
        git_branch: Option<&str>,
        languages: &[String],
        frameworks: &[String],
        test_commands: &[String],
    ) -> Result<String, sqlx::Error> {
        let now = Utc::now().to_rfc3339();
        let existing: Option<(String,)> =
            sqlx::query_as("SELECT id FROM workspaces WHERE root_path = ?1")
                .bind(root_path)
                .fetch_optional(&self.pool)
                .await?;

        if let Some((id,)) = existing {
            sqlx::query(
                "UPDATE workspaces SET git_branch = ?1, languages_json = ?2, frameworks_json = ?3, test_commands_json = ?4, last_indexed_at = ?5 WHERE id = ?6",
            )
            .bind(git_branch)
            .bind(serde_json::to_string(languages).unwrap_or_else(|_| "[]".into()))
            .bind(serde_json::to_string(frameworks).unwrap_or_else(|_| "[]".into()))
            .bind(serde_json::to_string(test_commands).unwrap_or_else(|_| "[]".into()))
            .bind(&now)
            .bind(&id)
            .execute(&self.pool)
            .await?;
            return Ok(id);
        }

        let id = format!("ws-{}", Uuid::new_v4().simple());
        sqlx::query(
            r#"
            INSERT INTO workspaces (
                id, slug, name, root_path, git_branch, languages_json,
                frameworks_json, test_commands_json, last_indexed_at, created_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
            "#,
        )
        .bind(&id)
        .bind(slug)
        .bind(name)
        .bind(root_path)
        .bind(git_branch)
        .bind(serde_json::to_string(languages).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(frameworks).unwrap_or_else(|_| "[]".into()))
        .bind(serde_json::to_string(test_commands).unwrap_or_else(|_| "[]".into()))
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(id)
    }

    pub async fn record_verification_result(
        &self,
        workspace_id: &str,
        source: &str,
        command_or_scenario: &str,
        status: &str,
        exit_code: Option<i32>,
        duration_ms: i64,
        git_branch: Option<&str>,
        git_commit: Option<&str>,
        summary: &str,
        redacted_output: &str,
    ) -> Result<String, sqlx::Error> {
        let id = format!("ver-{}", &Uuid::new_v4().simple().to_string()[..10]);
        let now = Utc::now().to_rfc3339();
        sqlx::query(
            r#"
            INSERT INTO verification_results (
                id, workspace_id, source, command_or_scenario, status, exit_code,
                duration_ms, git_branch, git_commit, summary, redacted_output,
                evidence_class, recorded_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'observed', ?12)
            "#,
        )
        .bind(&id)
        .bind(workspace_id)
        .bind(source)
        .bind(command_or_scenario)
        .bind(status)
        .bind(exit_code)
        .bind(duration_ms)
        .bind(git_branch)
        .bind(git_commit)
        .bind(summary)
        .bind(redacted_output)
        .bind(&now)
        .execute(&self.pool)
        .await?;

        Ok(id)
    }

    pub async fn count_workspace_events(&self, workspace_id: &str) -> Result<i64, sqlx::Error> {
        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM telemetry_events WHERE workspace_id = ?1")
                .bind(workspace_id)
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }
}
