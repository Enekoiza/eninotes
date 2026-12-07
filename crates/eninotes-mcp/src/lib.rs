//! The MCP server for Claude (SRS 8). A thin client: its tools call the
//! Eninotes server, which decides what the key may do.

mod api;

use std::sync::Arc;

use eninotes_proto::{McpCapabilities, McpNewNote, McpNewNotebook, McpNoteEdit, McpTool};
use rmcp::{
    ErrorData, RoleServer, ServerHandler,
    handler::server::wrapper::Parameters,
    model::{
        CallToolResult, ContentBlock, Implementation, ListToolsResult, PaginatedRequestParams,
        ServerCapabilities, ServerConfig,
    },
    schemars::JsonSchema,
    service::RequestContext,
    tool, tool_handler, tool_router,
};
use serde::Deserialize;

use api::{Api, Method};

/// The server the tools call, and the key they call it with.
#[derive(Clone)]
pub struct Connection {
    pub server_url: String,
    pub api_key: String,
}

type Connect = Arc<dyn Fn() -> Result<Option<Connection>, String> + Send + Sync>;

#[derive(Clone)]
pub struct Server {
    connect: Connect,
    api: Api,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct SearchNotes {
    /// Words that must all appear in the title or the body. Empty lists the
    /// most recently changed notes.
    #[serde(default)]
    query: String,
    /// Only notes of this notebook.
    notebook_id: Option<String>,
    /// At most this many notes, from 1 to 50 (default 20).
    limit: Option<i64>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct NoteId {
    /// The id of the note.
    id: String,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct CreateNote {
    /// The note's Markdown text.
    body: String,
    /// Up to 200 characters.
    #[serde(default)]
    title: String,
    /// Leave out to use the default notebook.
    notebook_id: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct AppendToNote {
    /// The id of the note.
    id: String,
    /// Markdown added as a new paragraph at the end.
    text: String,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct UpdateNote {
    /// The id of the note.
    id: String,
    /// The new title; leave out to keep it.
    title: Option<String>,
    /// The new Markdown text; leave out to keep it.
    body: Option<String>,
}

#[derive(Deserialize, JsonSchema)]
#[schemars(crate = "rmcp::schemars")]
struct CreateNotebook {
    /// 1 to 100 characters.
    name: String,
}

#[tool_router]
impl Server {
    /// `connect` is asked on every request, so a key generated while Claude is
    /// running works at once.
    pub fn new(
        connect: impl Fn() -> Result<Option<Connection>, String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            connect: Arc::new(connect),
            api: Api::new(),
        }
    }

    /// Like [`Server::new`], with an HTTP client of the caller's: for a host
    /// that makes a server per request.
    pub fn with_client(
        connect: impl Fn() -> Result<Option<Connection>, String> + Send + Sync + 'static,
        client: reqwest::Client,
    ) -> Self {
        Self {
            connect: Arc::new(connect),
            api: Api::with_client(client),
        }
    }

    fn connection(&self) -> Result<Connection, String> {
        (self.connect)()?.ok_or_else(|| {
            "There is no key on this PC. In Eninotes, open \"Integración con Claude\" and \
             generate or paste one."
                .to_owned()
        })
    }

    /// Whatever the server answers, as the tool's result.
    async fn answer(&self, method: Method<'_>) -> CallToolResult {
        let result = match self.connection() {
            Ok(connection) => self.api.send(&connection, method).await,
            Err(reason) => Err(reason),
        };
        match result {
            Ok(text) => CallToolResult::success(vec![ContentBlock::text(text)]),
            Err(reason) => CallToolResult::error(vec![ContentBlock::text(reason)]),
        }
    }

    #[tool(description = "List the notebooks, with their ids and note counts.")]
    async fn list_notebooks(&self) -> CallToolResult {
        self.answer(Method::Get(&["v1", "notebooks"], Vec::new()))
            .await
    }

    #[tool(description = "Search notes by words; returns ids, titles and snippets.")]
    async fn search_notes(&self, Parameters(search): Parameters<SearchNotes>) -> CallToolResult {
        let mut query = vec![("q", search.query)];
        query.extend(search.notebook_id.map(|id| ("notebook", id)));
        query.extend(search.limit.map(|limit| ("limit", limit.to_string())));
        self.answer(Method::Get(&["v1", "notes"], query)).await
    }

    #[tool(description = "Read the full title and Markdown text of one note.")]
    async fn get_note(&self, Parameters(note): Parameters<NoteId>) -> CallToolResult {
        match checked(&note.id) {
            Ok(id) => {
                self.answer(Method::Get(&["v1", "notes", id], Vec::new()))
                    .await
            }
            Err(refused) => refused,
        }
    }

    #[tool(description = "Create a note at the top of a notebook.")]
    async fn create_note(&self, Parameters(note): Parameters<CreateNote>) -> CallToolResult {
        let note = McpNewNote {
            notebook_id: note.notebook_id,
            title: note.title,
            body: note.body,
        };
        self.answer(Method::post(&["v1", "notes"], &note)).await
    }

    #[tool(description = "Add text to the end of an existing note.")]
    async fn append_to_note(&self, Parameters(note): Parameters<AppendToNote>) -> CallToolResult {
        let edit = McpNoteEdit {
            append: Some(note.text),
            ..McpNoteEdit::default()
        };
        match checked(&note.id) {
            Ok(id) => {
                self.answer(Method::patch(&["v1", "notes", id], &edit))
                    .await
            }
            Err(refused) => refused,
        }
    }

    #[tool(description = "Replace the title or the text of a note.")]
    async fn update_note(&self, Parameters(note): Parameters<UpdateNote>) -> CallToolResult {
        let edit = McpNoteEdit {
            title: note.title,
            body: note.body,
            append: None,
        };
        match checked(&note.id) {
            Ok(id) => {
                self.answer(Method::patch(&["v1", "notes", id], &edit))
                    .await
            }
            Err(refused) => refused,
        }
    }

    #[tool(description = "Create a notebook.")]
    async fn create_notebook(
        &self,
        Parameters(notebook): Parameters<CreateNotebook>,
    ) -> CallToolResult {
        let notebook = McpNewNotebook {
            name: notebook.name,
        };
        self.answer(Method::post(&["v1", "notebooks"], &notebook))
            .await
    }
}

/// An id goes into the address, so nothing but an id may.
fn checked(id: &str) -> Result<&str, CallToolResult> {
    if !id.is_empty() && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        Ok(id)
    } else {
        Err(CallToolResult::error(vec![ContentBlock::text(
            "That is not a note id",
        )]))
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("eninotes", env!("CARGO_PKG_VERSION")))
            .with_instructions("The user's personal notes: Markdown cards grouped in notebooks.")
    }

    /// Only the tools the user has on; the usual ones when that cannot be asked,
    /// so that calling one explains why.
    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let enabled = match self.connection() {
            Ok(connection) => {
                let get = Method::Get(&["v1", "mcp", "capabilities"], Vec::new());
                let answer = self.api.send(&connection, get).await;
                answer
                    .ok()
                    .and_then(|text| serde_json::from_str::<McpCapabilities>(&text).ok())
                    .map(|capabilities| capabilities.tools)
            }
            Err(_) => None,
        };
        let enabled = enabled.unwrap_or_else(|| McpTool::DEFAULT_ON.to_vec());
        let mut tools = Self::tool_router().list_all();
        tools.retain(|tool| enabled.iter().any(|on| on.name() == tool.name));
        Ok(ListToolsResult::with_all_items(tools))
    }
}
