use sqlx::{postgres::PgPoolOptions, PgPool};
use std::time::Duration;
use verprax_domain::{CanonicalEvent, Project, ProjectId};

#[derive(Clone)]
pub struct Database {
    pool: PgPool,
}

impl Database {
    pub async fn connect(database_url: &str) -> Result<Self, sqlx::Error> {
        let pool = PgPoolOptions::new()
            .max_connections(20)
            .acquire_timeout(Duration::from_secs(5))
            .connect(database_url)
            .await?;
        Ok(Self { pool })
    }

    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn run_migrations(&self) -> Result<(), sqlx::migrate::MigrateError> {
        sqlx::migrate!("../../migrations").run(&self.pool).await
    }

    pub async fn insert_project(&self, project: &Project) -> Result<(), sqlx::Error> {
        sqlx::query(
            r#"
            INSERT INTO projects (id, slug, name, repository_url, languages, retention_days, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
        )
        .bind(project.id.0)
        .bind(&project.slug)
        .bind(&project.name)
        .bind(&project.repository_url)
        .bind(&project.languages)
        .bind(project.retention_days as i32)
        .bind(project.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn insert_canonical_events(&self, events: &[CanonicalEvent]) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let mut inserted = 0u64;
        for ev in events {
            let res = sqlx::query(
                r#"
                INSERT INTO telemetry_events (
                    event_id, schema_version, project_id, environment_id,
                    event_type, source, observed_at, trace_id, span_id,
                    parent_span_id, service_name, operation_name, duration_ms,
                    status, evidence_class, attributes
                )
                VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16)
                ON CONFLICT (project_id, event_id) DO NOTHING
                "#,
            )
            .bind(&ev.event_id)
            .bind(&ev.schema_version)
            .bind(ev.project_id.0)
            .bind(ev.environment_id.0)
            .bind(&ev.event_type)
            .bind(&ev.source)
            .bind(ev.timestamp)
            .bind(&ev.trace_id)
            .bind(&ev.span_id)
            .bind(&ev.parent_span_id)
            .bind(&ev.service_name)
            .bind(&ev.operation_name)
            .bind(ev.duration_ms as i64)
            .bind(format!("{:?}", ev.status).to_lowercase())
            .bind(format!("{:?}", ev.evidence_class).to_lowercase())
            .bind(serde_json::to_value(&ev.attributes).unwrap_or_default())
            .execute(&mut *tx)
            .await?;
            inserted += res.rows_affected();
        }
        tx.commit().await?;
        Ok(inserted)
    }

    pub async fn claim_next_background_job(
        &self,
        worker_id: &str,
    ) -> Result<Option<(uuid::Uuid, String, serde_json::Value)>, sqlx::Error> {
        let row: Option<(uuid::Uuid, String, serde_json::Value)> = sqlx::query_as(
            r#"
            UPDATE background_jobs
            SET status = 'running', claimed_by = $1, started_at = NOW(), attempts = attempts + 1
            WHERE id = (
                SELECT id FROM background_jobs
                WHERE status = 'queued' AND run_after <= NOW()
                ORDER BY priority DESC, created_at ASC
                FOR UPDATE SKIP LOCKED
                LIMIT 1
            )
            RETURNING id, job_type, payload
            "#,
        )
        .bind(worker_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row)
    }

    pub async fn health_check(&self) -> Result<(), sqlx::Error> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    pub async fn count_project_events(&self, project_id: ProjectId) -> Result<i64, sqlx::Error> {
        let (count,): (i64,) =
            sqlx::query_as("SELECT COUNT(*) FROM telemetry_events WHERE project_id = $1")
                .bind(project_id.0)
                .fetch_one(&self.pool)
                .await?;
        Ok(count)
    }
}
