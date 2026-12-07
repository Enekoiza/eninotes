//! The MCP integration (SRS 8). A device manages it; the API keys it hands out,
//! one for this PC's server and one for claude.ai, reach the notes. Neither kind
//! of credential does the other's job.

mod access;
mod activity;
mod key;
mod manage;
mod read;
pub(crate) mod remote;
mod settings;
mod write;

use axum::extract::DefaultBodyLimit;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::AppState;

const BODY_LIMIT: usize = 8 * 1024 * 1024;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(manage::status))
        .routes(routes!(manage::save_settings))
        .routes(routes!(manage::new_key, manage::revoke_key))
        .routes(routes!(manage::new_remote_key, manage::revoke_remote_key))
        .routes(routes!(key::capabilities))
        .routes(routes!(activity::list))
        .routes(routes!(read::notebooks, write::create_notebook))
        .routes(routes!(read::notes, write::create_note))
        .routes(routes!(read::note, write::edit_note))
        // A JSON body of 1 MiB of text may be larger than axum's default limit.
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
}
