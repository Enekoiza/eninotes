//! What a signed-in device does with the integration (FR-MCP-01 and 02).

use axum::{Json, extract::State, http::StatusCode};
use eninotes_proto::{McpKeyResponse, McpSettings, McpStatus};
use uuid::Uuid;

use super::{key::PREFIX, settings};
use crate::{
    AppState,
    auth::{Device, hash_token},
    clock,
    error::{ApiError, ApiJson, BadRequest, Unauthorized},
};

/// How much of the key is kept to recognise it.
const HINT_CHARS: usize = 4;

/// Whether the integration is on, and its settings.
#[utoipa::path(
    get,
    path = "/v1/mcp",
    summary = "The state of the MCP integration",
    security(("bearer" = [])),
    responses((status = 200, description = "Its state", body = McpStatus), Unauthorized),
)]
pub(super) async fn status(
    device: Device,
    State(state): State<AppState>,
) -> Result<Json<McpStatus>, ApiError> {
    let mut connection = state.pool.acquire().await?;
    let hint: Option<String> = sqlx::query_scalar("SELECT hint FROM mcp_keys WHERE user_id = ?")
        .bind(&device.user)
        .fetch_optional(&mut *connection)
        .await?;
    let remote_hint: Option<String> =
        sqlx::query_scalar("SELECT hint FROM mcp_remote_keys WHERE user_id = ?")
            .bind(&device.user)
            .fetch_optional(&mut *connection)
            .await?;
    Ok(Json(McpStatus {
        enabled: hint.is_some(),
        key_hint: hint,
        remote_key_hint: remote_hint,
        settings: settings::load(&mut connection, &device.user).await?,
    }))
}

/// Replaces the settings.
#[utoipa::path(
    put,
    path = "/v1/mcp/settings",
    summary = "Change what the key may do",
    security(("bearer" = [])),
    request_body = McpSettings,
    responses((status = 200, description = "As saved", body = McpSettings), BadRequest, Unauthorized),
)]
pub(super) async fn save_settings(
    device: Device,
    State(state): State<AppState>,
    ApiJson(request): ApiJson<McpSettings>,
) -> Result<Json<McpSettings>, ApiError> {
    let mut tx = state.pool.begin().await?;
    let saved = settings::save(&mut tx, &device.user, request).await?;
    tx.commit().await?;
    Ok(Json(saved))
}

/// A new key, which replaces the previous one at once.
#[utoipa::path(
    post,
    path = "/v1/mcp/key",
    summary = "Generate or rotate the API key",
    security(("bearer" = [])),
    responses((status = 200, description = "The key, shown only here", body = McpKeyResponse), Unauthorized),
)]
pub(super) async fn new_key(
    device: Device,
    State(state): State<AppState>,
) -> Result<Json<McpKeyResponse>, ApiError> {
    let store =
        "REPLACE INTO mcp_keys (user_id, id, key_hash, hint, created_at) VALUES (?, ?, ?, ?, ?)";
    issue(&state, store, &device.user).await
}

/// A new key for the claude.ai connector, which replaces the previous one at once.
#[utoipa::path(
    post,
    path = "/v1/mcp/remote-key",
    summary = "Generate or rotate the key of the claude.ai connector",
    security(("bearer" = [])),
    responses((status = 200, description = "The key, shown only here", body = McpKeyResponse), Unauthorized),
)]
pub(super) async fn new_remote_key(
    device: Device,
    State(state): State<AppState>,
) -> Result<Json<McpKeyResponse>, ApiError> {
    let store = "REPLACE INTO mcp_remote_keys (user_id, id, key_hash, hint, created_at) \
                 VALUES (?, ?, ?, ?, ?)";
    issue(&state, store, &device.user).await
}

/// Generates a key, keeps its hash with `store` and returns it.
async fn issue(
    state: &AppState,
    store: &'static str,
    user: &str,
) -> Result<Json<McpKeyResponse>, ApiError> {
    let secret: String = rand::random::<[u8; 32]>()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let api_key = format!("{PREFIX}{secret}");
    sqlx::query(store)
        .bind(user)
        .bind(Uuid::now_v7().to_string())
        .bind(hash_token(&api_key).as_slice())
        .bind(&api_key[api_key.len() - HINT_CHARS..])
        .bind(clock::now())
        .execute(&state.pool)
        .await?;
    Ok(Json(McpKeyResponse { api_key }))
}

/// Turns the integration off. The settings stay for next time.
#[utoipa::path(
    delete,
    path = "/v1/mcp/key",
    summary = "Revoke the API key",
    security(("bearer" = [])),
    responses((status = 204, description = "No key is valid now"), Unauthorized),
)]
pub(super) async fn revoke_key(
    device: Device,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiError> {
    sqlx::query("DELETE FROM mcp_keys WHERE user_id = ?")
        .bind(&device.user)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Cuts claude.ai off. The local key stays.
#[utoipa::path(
    delete,
    path = "/v1/mcp/remote-key",
    summary = "Revoke the key of the claude.ai connector",
    security(("bearer" = [])),
    responses((status = 204, description = "claude.ai has no valid key now"), Unauthorized),
)]
pub(super) async fn revoke_remote_key(
    device: Device,
    State(state): State<AppState>,
) -> Result<StatusCode, ApiError> {
    sqlx::query("DELETE FROM mcp_remote_keys WHERE user_id = ?")
        .bind(&device.user)
        .execute(&state.pool)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
