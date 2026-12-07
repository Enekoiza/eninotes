//! The log of what either key wrote (FR-MCP-09). Titles only, never bodies (NFR-11).

use axum::{Json, extract::State};
use eninotes_proto::{McpActivity, McpTool};
use sqlx::MySqlConnection;

use super::key::KeyKind;
use crate::{
    AppState,
    auth::Device,
    error::{ApiError, Unauthorized},
};

const SHOWN: i64 = 100;

pub(super) async fn record(
    connection: &mut MySqlConnection,
    user: &str,
    kind: KeyKind,
    now: i64,
    tool: McpTool,
    note: Option<&str>,
    title: &str,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO mcp_activity (user_id, at, tool, note_id, title, remote)
         VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(user)
    .bind(now)
    .bind(tool.name())
    .bind(note)
    .bind(title)
    .bind(matches!(kind, KeyKind::Remote))
    .execute(connection)
    .await?;
    Ok(())
}

/// How many writes there have been after `since` (Unix seconds).
pub(super) async fn since(
    connection: &mut MySqlConnection,
    user: &str,
    since: i64,
) -> Result<i64, ApiError> {
    Ok(
        sqlx::query_scalar("SELECT COUNT(*) FROM mcp_activity WHERE user_id = ? AND at > ?")
            .bind(user)
            .bind(since)
            .fetch_one(connection)
            .await?,
    )
}

/// The latest writes made with either key, newest first.
#[utoipa::path(
    get,
    path = "/v1/mcp/activity",
    summary = "What the keys wrote lately",
    security(("bearer" = [])),
    responses((status = 200, description = "Up to 100 writes", body = Vec<McpActivity>), Unauthorized),
)]
pub(super) async fn list(
    device: Device,
    State(state): State<AppState>,
) -> Result<Json<Vec<McpActivity>>, ApiError> {
    let rows: Vec<(i64, String, Option<String>, String, bool)> = sqlx::query_as(
        "SELECT at, tool, note_id, title, remote FROM mcp_activity WHERE user_id = ?
         ORDER BY id DESC LIMIT ?",
    )
    .bind(&device.user)
    .bind(SHOWN)
    .fetch_all(&state.pool)
    .await?;
    let activity = rows
        .into_iter()
        .filter_map(|(at, tool, note_id, title, remote)| {
            // A tool a newer release added is left out after a rollback.
            let tool = McpTool::ALL
                .into_iter()
                .find(|known| known.name() == tool)?;
            Some(McpActivity {
                at,
                tool,
                note_id,
                title,
                remote,
            })
        })
        .collect();
    Ok(Json(activity))
}
