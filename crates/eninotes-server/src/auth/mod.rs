//! Signing in and rotating tokens (SRS 7.1).

mod device;
mod gate;
mod tokens;

use argon2::{Argon2, PasswordHash, PasswordVerifier};
use axum::{Json, Router, extract::State, http::StatusCode};
use eninotes_proto::{LoginRequest, RefreshRequest, TokenResponse};
use utoipa_axum::{router::OpenApiRouter, routes};
use uuid::Uuid;

pub(crate) use device::Device;
pub(crate) use gate::Gate;
pub use tokens::Keys;
pub(crate) use tokens::hash as hash_token;

use crate::{
    AppState, clock,
    error::{ApiError, ApiJson, BadRequest, TooManyRequests, Unauthorized},
    rate_limit,
};

const MAX_DEVICE_NAME: usize = 100;

/// The routes and their description. The sign-in route alone is rate limited,
/// which is why it is built apart.
pub(crate) fn routes() -> (Router<AppState>, utoipa::openapi::OpenApi) {
    let (login, mut api) = OpenApiRouter::new()
        .routes(routes!(login))
        .split_for_parts();
    let (refresh, refresh_api) = OpenApiRouter::new()
        .routes(routes!(refresh))
        .split_for_parts();
    api.merge(refresh_api);
    (rate_limit::limit_logins(login).merge(refresh), api)
}

/// Signs a device in with the account's email and password.
#[utoipa::path(
    post,
    path = "/v1/auth/login",
    summary = "Sign in and register this device",
    request_body = LoginRequest,
    responses((status = 200, description = "The device's tokens", body = TokenResponse), BadRequest, Unauthorized, TooManyRequests),
)]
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

/// Trades a refresh token for new tokens; each refresh token works once.
#[utoipa::path(
    post,
    path = "/v1/auth/refresh",
    summary = "Renew the tokens of a device",
    request_body = RefreshRequest,
    responses((status = 200, description = "New tokens", body = TokenResponse), BadRequest, Unauthorized),
)]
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
