//! The API key behind a request (SRS 7.1).

use axum::{
    Json,
    extract::{FromRequestParts, State},
    http::{HeaderMap, header, request::Parts},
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

/// Which of the account's keys a request carries.
#[derive(Clone, Copy)]
pub(super) enum KeyKind {
    /// The one the local MCP server uses.
    Local,
    /// The one of the claude.ai connector.
    Remote,
}

/// A request made with a current key.
pub(super) struct McpClient {
    pub user: String,
    pub kind: KeyKind,
    /// The id of the key the request was made with.
    pub key_id: String,
}

/// The key a request carries, if it has the shape of one.
pub(super) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|key| key.starts_with(PREFIX))
}

impl FromRequestParts<AppState> for McpClient {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let key = bearer(&parts.headers).ok_or_else(ApiError::unauthorized)?;
        // Looked up on every request, so a revoked key stops at once.
        let hash = hash_token(key);
        let (user, key_id, remote): (String, String, i64) = sqlx::query_as(
            "SELECT user_id, id, 0 FROM mcp_keys WHERE key_hash = ? \
             UNION ALL SELECT user_id, id, 1 FROM mcp_remote_keys WHERE key_hash = ?",
        )
        .bind(hash.as_slice())
        .bind(hash.as_slice())
        .fetch_optional(&state.pool)
        .await?
        .ok_or_else(ApiError::unauthorized)?;
        let kind = if remote == 0 {
            KeyKind::Local
        } else {
            KeyKind::Remote
        };
        Ok(Self { user, kind, key_id })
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
