//! The API key behind a request (SRS 7.1).

use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::{header, request::Parts},
};
use eninotes_proto::McpCapabilities;

use super::settings;
use crate::{
    AppState,
    auth::hash_token,
    error::{ApiError, Unauthorized},
};

/// The prefix that tells a key apart from other secrets.
pub(super) const PREFIX: &str = "enk_";

/// A request made with the current key.
pub(super) struct McpClient {
    pub user: String,
    /// The `mcp_keys.id` of the key the request was made with.
    pub key_id: String,
}

impl FromRequestParts<AppState> for McpClient {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let key = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .filter(|key| key.starts_with(PREFIX))
            .ok_or_else(ApiError::unauthorized)?;
        // Looked up on every request, so a revoked key stops at once.
        let (user, key_id): (String, String) =
            sqlx::query_as("SELECT user_id, id FROM mcp_keys WHERE key_hash = ?")
                .bind(hash_token(key).as_slice())
                .fetch_optional(&state.pool)
                .await?
                .ok_or_else(ApiError::unauthorized)?;
        Ok(Self { user, key_id })
    }
}

/// What the key may do.
#[utoipa::path(
    get,
    path = "/v1/mcp/capabilities",
    summary = "The tools the key may use",
    security(("api_key" = [])),
    responses((status = 200, description = "What is on", body = McpCapabilities), Unauthorized),
)]
pub(super) async fn capabilities(
    client: McpClient,
    State(state): State<AppState>,
) -> Result<Json<McpCapabilities>, ApiError> {
    let mut connection = state.pool.acquire().await?;
    let settings = settings::load(&mut connection, &client.user).await?;
    Ok(Json(McpCapabilities {
        tools: settings.tools,
    }))
}
