use axum::{
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Deserialize)]
struct LoginRequest {
    email: String,
    password: String,
    session_ttl_seconds: Option<i64>,
}

#[derive(Serialize)]
struct LoginResponse {
    session_id: Uuid,
    expires_at: Option<String>,
    authenticated: bool,
}

#[derive(Deserialize)]
struct CheckoutRequest {
    session_id: Uuid,
    amount_cents: u64,
    idempotency_key: String,
}

#[derive(Serialize)]
struct CheckoutResponse {
    order_id: Uuid,
    status: &'static str,
    amount_cents: u64,
}

/// Sample Rust microservice instrumented with structured spans.
/// Set `BUG_SKIP_EXPIRY_CHECK=1` to introduce a controlled regression for Verprax verification.
async fn login(Json(req): Json<LoginRequest>) -> (StatusCode, Json<LoginResponse>) {
    let bug_skip_expiry = std::env::var("BUG_SKIP_EXPIRY_CHECK").unwrap_or_default() == "1";

    if req.email.is_empty() || req.password.len() < 8 {
        tracing::warn!(target: "auth_service", "Rejected invalid login attempt");
        return (
            StatusCode::UNAUTHORIZED,
            Json(LoginResponse {
                session_id: Uuid::nil(),
                expires_at: None,
                authenticated: false,
            }),
        );
    }

    let ttl = req.session_ttl_seconds.unwrap_or(3600);
    let expires_at = if bug_skip_expiry {
        None
    } else {
        Some((chrono::Utc::now() + chrono::Duration::seconds(ttl)).to_rfc3339())
    };

    tracing::info!(
        target: "auth_service",
        expiry_present = expires_at.is_some(),
        "Issued authenticated session"
    );

    (
        StatusCode::OK,
        Json(LoginResponse {
            session_id: Uuid::new_v4(),
            expires_at,
            authenticated: true,
        }),
    )
}

async fn checkout(Json(req): Json<CheckoutRequest>) -> (StatusCode, Json<CheckoutResponse>) {
    if req.amount_cents == 0 || req.idempotency_key.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(CheckoutResponse {
                order_id: Uuid::nil(),
                status: "rejected",
                amount_cents: req.amount_cents,
            }),
        );
    }

    tracing::info!(
        target: "checkout_service",
        session = %req.session_id,
        amount_cents = req.amount_cents,
        "Processed checkout order"
    );

    (
        StatusCode::CREATED,
        Json(CheckoutResponse {
            order_id: Uuid::new_v4(),
            status: "confirmed",
            amount_cents: req.amount_cents,
        }),
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/auth/login", post(login))
        .route("/orders/checkout", post(checkout));

    let listener = tokio::net::TcpListener::bind("127.0.0.1:8095").await?;
    tracing::info!("Sample Rust system running on http://127.0.0.1:8095");
    axum::serve(listener, app).await?;
    Ok(())
}
