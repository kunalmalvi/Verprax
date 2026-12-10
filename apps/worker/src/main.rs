use std::time::Duration;
use verprax_brand as brand;
use verprax_database::Database;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let worker_id = format!("worker-{}", uuid::Uuid::new_v4());
    let db_url = std::env::var(brand::env_var("DATABASE_URL"))
        .or_else(|_| std::env::var("DATABASE_URL"))?;

    let db = Database::connect(&db_url).await?;
    tracing::info!("{} background worker {} started", brand::current().brand.name, worker_id);

    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                tracing::info!("Graceful shutdown signal received for {}", worker_id);
                break;
            }
            claimed = db.claim_next_background_job(&worker_id) => {
                match claimed {
                    Ok(Some((job_id, job_type, _payload))) => {
                        tracing::info!("Claimed job {} ({})", job_id, job_type);
                    }
                    Ok(None) => tokio::time::sleep(Duration::from_millis(500)).await,
                    Err(err) => {
                        tracing::error!("Worker claim error: {}", err);
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                }
            }
        }
    }

    Ok(())
}
