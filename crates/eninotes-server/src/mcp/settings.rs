//! Reading, checking and storing the settings (FR-MCP-03, 04, 05 and 07).

use axum::http::StatusCode;
use eninotes_core::note::MAX_BODY_BYTES;
use eninotes_proto::{McpSettings, McpTool, NotebookAccess};
use sqlx::MySqlConnection;
use uuid::Uuid;

use crate::error::ApiError;

const MAX_WRITES_PER_MINUTE: i64 = 600;
const MAX_RESTRICTIONS: usize = 1000;

fn bad(detail: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, detail)
}

/// What was saved, or the defaults.
pub(super) async fn load(
    connection: &mut MySqlConnection,
    user: &str,
) -> Result<McpSettings, ApiError> {
    let stored: Option<(String, Option<String>, i64, i64)> = sqlx::query_as(
        "SELECT tools, default_notebook_id, max_note_bytes, writes_per_minute
         FROM mcp_settings WHERE user_id = ?",
    )
    .bind(user)
    .fetch_optional(&mut *connection)
    .await?;
    let Some((tools, default_notebook_id, max_note_bytes, writes_per_minute)) = stored else {
        return Ok(McpSettings::default());
    };
    let restrictions: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT notebook_id, can_read, can_write FROM mcp_restrictions
         WHERE user_id = ? ORDER BY notebook_id",
    )
    .bind(user)
    .fetch_all(&mut *connection)
    .await?;
    let names: Vec<String> = serde_json::from_str(&tools).map_err(ApiError::internal)?;
    Ok(McpSettings {
        // A tool a newer release added is left out after a rollback.
        tools: names
            .iter()
            .filter_map(|name| McpTool::ALL.into_iter().find(|tool| tool.name() == name))
            .collect(),
        default_notebook_id,
        restrictions: restrictions
            .into_iter()
            .map(|(notebook_id, read, write)| NotebookAccess {
                notebook_id,
                read,
                write,
            })
            .collect(),
        max_note_bytes,
        writes_per_minute,
    })
}

/// Puts the ids in canonical form, drops repeated tools and refuses what is out
/// of range.
fn check(mut settings: McpSettings) -> Result<McpSettings, ApiError> {
    if !(1..=MAX_BODY_BYTES as i64).contains(&settings.max_note_bytes) {
        return Err(bad("`max_note_bytes` must be from 1 to 1048576"));
    }
    if !(1..=MAX_WRITES_PER_MINUTE).contains(&settings.writes_per_minute) {
        return Err(bad("`writes_per_minute` must be from 1 to 600"));
    }
    let mut tools = Vec::with_capacity(settings.tools.len());
    for tool in settings.tools {
        if !tools.contains(&tool) {
            tools.push(tool);
        }
    }
    settings.tools = tools;
    if settings.restrictions.len() > MAX_RESTRICTIONS {
        return Err(bad("Too many restrictions"));
    }
    let canonical = |text: &str| {
        Uuid::parse_str(text)
            .map(|id| id.to_string())
            .map_err(|_| bad("A notebook id is not a UUID"))
    };
    for access in &mut settings.restrictions {
        access.notebook_id = canonical(&access.notebook_id)?;
    }
    settings
        .restrictions
        .sort_by(|a, b| a.notebook_id.cmp(&b.notebook_id));
    if settings
        .restrictions
        .windows(2)
        .any(|pair| pair[0].notebook_id == pair[1].notebook_id)
    {
        return Err(bad("A notebook appears twice"));
    }
    if let Some(id) = &settings.default_notebook_id {
        settings.default_notebook_id = Some(canonical(id)?);
    }
    Ok(settings)
}

/// Replaces everything saved for the account.
pub(super) async fn save(
    connection: &mut MySqlConnection,
    user: &str,
    settings: McpSettings,
) -> Result<McpSettings, ApiError> {
    let settings = check(settings)?;
    if let Some(notebook) = &settings.default_notebook_id {
        let found: Option<i32> = sqlx::query_scalar(
            "SELECT 1 FROM notebooks WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(notebook)
        .bind(user)
        .fetch_optional(&mut *connection)
        .await?;
        if found.is_none() {
            return Err(bad("The default notebook is unknown"));
        }
    }
    let tools = serde_json::to_string(&settings.tools).map_err(ApiError::internal)?;
    sqlx::query(
        "REPLACE INTO mcp_settings
             (user_id, tools, default_notebook_id, max_note_bytes, writes_per_minute)
         VALUES (?, ?, ?, ?, ?)",
    )
    .bind(user)
    .bind(tools)
    .bind(&settings.default_notebook_id)
    .bind(settings.max_note_bytes)
    .bind(settings.writes_per_minute)
    .execute(&mut *connection)
    .await?;
    sqlx::query("DELETE FROM mcp_restrictions WHERE user_id = ?")
        .bind(user)
        .execute(&mut *connection)
        .await?;
    for access in &settings.restrictions {
        sqlx::query(
            "INSERT INTO mcp_restrictions (user_id, notebook_id, can_read, can_write)
             VALUES (?, ?, ?, ?)",
        )
        .bind(user)
        .bind(&access.notebook_id)
        .bind(access.read)
        .bind(access.write)
        .execute(&mut *connection)
        .await?;
    }
    Ok(settings)
}
