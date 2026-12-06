//! Signing in and rotating tokens (SRS 7.1).

mod device;
mod gate;
mod tokens;

use argon2::{Argon2, PasswordHash, PasswordVerifier};
use axum::{Json, Router, extract::State, http::StatusCode, routing::post};
use eninotes_proto::{LoginRequest, RefreshRequest, TokenResponse};
use uuid::Uuid;

pub(crate) use device::Device;
pub(crate) use gate::Gate;
pub use tokens::Keys;

use crate::{
    AppState, clock,
    error::{ApiError, ApiJson},
    rate_limit,
};

const MAX_DEVICE_NAME: usize = 100;

pub(crate) fn routes() -> Router<AppState> {
    rate_limit::limit_logins(Router::new().route("/v1/auth/login", post(login)))
        .route("/v1/auth/refresh", post(refresh))
}

async fn login(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    let name = request.device_name.trim();
    if name.is_empty() || name.chars().count() > MAX_DEVICE_NAME {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "`device_name` must have 1 to 100 characters",
        ));
    }
    let (user, email, hash): (String, String, String) =
        sqlx::query_as("SELECT id, email, password_hash FROM users")
            .fetch_one(&state.pool)
            .await?;
    // The password is checked whatever the email, so timing tells nothing about it.
    let password_matches = verify(&state.hashing, request.password, hash).await?;
    if !password_matches || !request.email.eq_ignore_ascii_case(&email) {
        return Err(ApiError::unauthorized());
    }

    let device = Uuid::now_v7().to_string();
    let now = clock::now();
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO devices (id, user_id, name, created_at, last_seen_at) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&device)
    .bind(&user)
    .bind(name)
    .bind(now)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    let tokens = state.keys.issue(&mut tx, &user, device).await?;
    tx.commit().await?;
    Ok(Json(tokens))
}

async fn refresh(
    State(state): State<AppState>,
    ApiJson(request): ApiJson<RefreshRequest>,
) -> Result<Json<TokenResponse>, ApiError> {
    let hash = tokens::hash(&request.refresh_token);
    let now = clock::now();
    let mut tx = state.pool.begin().await?;
    let (user, device): (String, String) = sqlx::query_as(
        "SELECT d.user_id, d.id FROM refresh_tokens r JOIN devices d ON d.id = r.device_id
         WHERE r.token_hash = ? AND r.expires_at > ? AND d.revoked = FALSE
         FOR UPDATE",
    )
    .bind(hash.as_slice())
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(ApiError::unauthorized)?;
    // A refresh token works once.
    sqlx::query("DELETE FROM refresh_tokens WHERE token_hash = ?")
        .bind(hash.as_slice())
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE devices SET last_seen_at = ? WHERE id = ?")
        .bind(now)
        .bind(&device)
        .execute(&mut *tx)
        .await?;
    let tokens = state.keys.issue(&mut tx, &user, device).await?;
    tx.commit().await?;
    Ok(Json(tokens))
}

/// Argon2 is slow on purpose, so it runs off the async threads, a few at a time.
async fn verify(gate: &Gate, password: String, hash: String) -> Result<bool, ApiError> {
    gate.run(move || {
        let hash = PasswordHash::new(&hash).map_err(ApiError::internal)?;
        Ok(Argon2::default()
            .verify_password(password.as_bytes(), &hash)
            .is_ok())
    })
    .await?
}
