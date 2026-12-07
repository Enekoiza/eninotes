//! Whether the key may do something (FR-MCP-03 and 05).

use axum::http::StatusCode;
use eninotes_proto::{McpSettings, McpTool};
use sqlx::MySqlConnection;

use super::settings;
use crate::error::ApiError;

pub(super) fn forbidden(detail: impl Into<String>) -> ApiError {
    ApiError::new(StatusCode::FORBIDDEN, detail)
}

/// The settings, once it is known that `tool` is on.
pub(super) async fn authorise(
    connection: &mut MySqlConnection,
    user: &str,
    tool: McpTool,
) -> Result<McpSettings, ApiError> {
    let settings = settings::load(connection, user).await?;
    if !settings.tools.contains(&tool) {
        return Err(forbidden(format!(
            "The tool `{}` is turned off in Eninotes",
            tool.name()
        )));
    }
    Ok(settings)
}

pub(super) fn can_read(settings: &McpSettings, notebook: &str) -> bool {
    settings
        .restrictions
        .iter()
        .all(|access| access.notebook_id != notebook || access.read)
}

pub(super) fn can_write(settings: &McpSettings, notebook: &str) -> bool {
    settings
        .restrictions
        .iter()
        .all(|access| access.notebook_id != notebook || access.write)
}

pub(super) fn require_read(settings: &McpSettings, notebook: &str) -> Result<(), ApiError> {
    if can_read(settings, notebook) {
        Ok(())
    } else {
        Err(forbidden("This notebook cannot be read"))
    }
}
