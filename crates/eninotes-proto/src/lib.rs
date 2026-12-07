//! Request and response bodies shared by the desktop app and the server (SRS 7).

use serde::{Deserialize, Serialize};

mod mcp;

pub use mcp::*;

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
    pub device_name: String,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub device_id: String,
    pub access_token: String,
    /// Lifetime of the access token, in seconds.
    pub expires_in: i64,
    pub refresh_token: String,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds of the last sign-in or token refresh.
    pub last_seen_at: i64,
    pub revoked: bool,
    /// Whether this is the device asking.
    pub current: bool,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Entity {
    Notebook,
    Note,
}

/// The new values of one field group (SRS 6.1). Notes use `content`,
/// `placement`, `flags` and `lifecycle`; notebooks use `name`, `position`,
/// `color` and `lifecycle`.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "group", rename_all = "snake_case")]
pub enum Group {
    Content {
        title: String,
        body: String,
    },
    Placement {
        notebook_id: String,
        position: String,
    },
    Position {
        position: String,
    },
    Flags {
        pinned: bool,
    },
    Name {
        name: String,
    },
    Color {
        color: Option<String>,
    },
    Lifecycle {
        /// RFC 3339. The server stores and returns it in UTC as
        /// `YYYY-MM-DDTHH:MM:SS.mmmZ`, cutting the fraction to milliseconds.
        deleted_at: Option<String>,
    },
}

/// One queued local edit (SRS 6.2).
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// Makes a retried push a no-op.
    pub change_id: String,
    pub entity: Entity,
    pub id: String,
    /// The revision of the row when the edit started; `null` for a new row,
    /// which must then carry every group but `lifecycle`.
    pub base_rev: Option<i64>,
    /// Required for a new row.
    /// RFC 3339. The server stores and returns it in UTC as
    /// `YYYY-MM-DDTHH:MM:SS.mmmZ`, cutting the fraction to milliseconds.
    #[serde(default)]
    pub created_at: Option<String>,
    /// RFC 3339. The server stores and returns it in UTC as
    /// `YYYY-MM-DDTHH:MM:SS.mmmZ`, cutting the fraction to milliseconds.
    pub updated_at: String,
    /// Only read when a notebook is created.
    #[serde(default)]
    pub is_default: bool,
    pub groups: Vec<Group>,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushRequest {
    pub changes: Vec<Change>,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Applied,
    Merged,
    ConflictCopy,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeResult {
    pub change_id: String,
    pub outcome: Outcome,
    /// The revision of the row the change was about; for a conflict copy, the
    /// revision of the copy.
    pub rev: i64,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushResponse {
    pub results: Vec<ChangeResult>,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookRow {
    pub id: String,
    pub name: String,
    pub position: String,
    pub color: Option<String>,
    pub is_default: bool,
    /// UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub created_at: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub updated_at: String,
    /// Set on a tombstone. UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub deleted_at: Option<String>,
    pub rev: i64,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRow {
    pub id: String,
    pub notebook_id: String,
    pub title: String,
    pub body: String,
    pub position: String,
    pub pinned: bool,
    /// `desktop`, or `mcp` once the MCP key has created or changed it.
    #[serde(default = "desktop_origin")]
    pub origin: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub created_at: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub updated_at: String,
    /// Set on a tombstone. UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub deleted_at: Option<String>,
    pub rev: i64,
}

/// A server that predates the field only has notes written by devices.
fn desktop_origin() -> String {
    "desktop".to_owned()
}

/// One page of changes, each list in revision order (SRS 6.3).
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullResponse {
    pub notebooks: Vec<NotebookRow>,
    pub notes: Vec<NoteRow>,
    /// Ask for this next; it equals the request's `since` when nothing is new.
    pub next_since: i64,
    pub has_more: bool,
}
