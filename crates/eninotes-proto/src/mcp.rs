//! The MCP integration: its key, its settings and what the key may do (SRS 8).

use serde::{Deserialize, Serialize};

/// The tools of SRS 8.2. Deleting is deliberately not one of them.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpTool {
    ListNotebooks,
    SearchNotes,
    GetNote,
    CreateNote,
    AppendToNote,
    UpdateNote,
    CreateNotebook,
}

impl McpTool {
    pub const ALL: [Self; 7] = [
        Self::ListNotebooks,
        Self::SearchNotes,
        Self::GetNote,
        Self::CreateNote,
        Self::AppendToNote,
        Self::UpdateNote,
        Self::CreateNotebook,
    ];

    /// On until the user says otherwise.
    pub const DEFAULT_ON: [Self; 5] = [
        Self::ListNotebooks,
        Self::SearchNotes,
        Self::GetNote,
        Self::CreateNote,
        Self::AppendToNote,
    ];

    /// The name the MCP server gives the tool.
    pub fn name(self) -> &'static str {
        match self {
            Self::ListNotebooks => "list_notebooks",
            Self::SearchNotes => "search_notes",
            Self::GetNote => "get_note",
            Self::CreateNote => "create_note",
            Self::AppendToNote => "append_to_note",
            Self::UpdateNote => "update_note",
            Self::CreateNotebook => "create_notebook",
        }
    }
}

/// What the key may do with one notebook. A notebook without one of these can
/// be both read and written.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotebookAccess {
    pub notebook_id: String,
    pub read: bool,
    pub write: bool,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSettings {
    /// The tools that are on.
    pub tools: Vec<McpTool>,
    /// Where a new note goes when none is named; `null` is the Inbox.
    pub default_notebook_id: Option<String>,
    pub restrictions: Vec<NotebookAccess>,
    /// The most text, in bytes of UTF-8, one write may carry.
    pub max_note_bytes: i64,
    pub writes_per_minute: i64,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            tools: McpTool::DEFAULT_ON.to_vec(),
            default_notebook_id: None,
            restrictions: Vec::new(),
            max_note_bytes: 100 * 1024,
            writes_per_minute: 30,
        }
    }
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpStatus {
    /// Whether there is a key.
    pub enabled: bool,
    /// The last characters of the key, to tell keys apart.
    pub key_hint: Option<String>,
    /// The same for the key of the claude.ai connector; `null` if there is none.
    #[serde(default)]
    pub remote_key_hint: Option<String>,
    pub settings: McpSettings,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Serialize, Deserialize)]
pub struct McpKeyResponse {
    /// Shown here and never again.
    pub api_key: String,
}

/// What the MCP server needs to know about itself.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCapabilities {
    pub tools: Vec<McpTool>,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpNotebook {
    pub id: String,
    pub name: String,
    /// The Inbox.
    pub is_default: bool,
    pub note_count: i64,
    /// Whether notes can be added or changed in it.
    pub writable: bool,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpNoteSummary {
    pub id: String,
    pub notebook_id: String,
    pub title: String,
    /// Part of the body, around the first word searched for.
    pub snippet: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub updated_at: String,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpNote {
    pub id: String,
    pub notebook_id: String,
    pub title: String,
    pub body: String,
    /// UTC, `YYYY-MM-DDTHH:MM:SS.mmmZ`.
    pub updated_at: String,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpNewNote {
    /// `null` for the default notebook.
    #[serde(default)]
    pub notebook_id: Option<String>,
    #[serde(default)]
    pub title: String,
    pub body: String,
}

/// Either `append`, or `title` and `body` to replace.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpNoteEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub append: Option<String>,
}

/// The note a write was about. No body: the key may be unable to read it.
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpWritten {
    pub id: String,
    pub notebook_id: String,
    /// The note's title: absent when the key cannot read the notebook and did
    /// not send a new title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpNewNotebook {
    pub name: String,
}

/// One write made with either key (FR-MCP-09).
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpActivity {
    /// Unix seconds.
    pub at: i64,
    pub tool: McpTool,
    /// `null` for a new notebook.
    pub note_id: Option<String>,
    /// The note's title, or the notebook's name.
    pub title: String,
    /// Made with the key of the claude.ai connector, not the local one. `false`
    /// from a server that predates that key.
    #[serde(default)]
    pub remote: bool,
}
