//! Listing, searching and reading notes with the key (SRS 8.2).

use axum::{
    Json,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::StatusCode,
};
use eninotes_proto::{McpNote, McpNoteSummary, McpNotebook, McpTool};
use serde::Deserialize;
use utoipa::IntoParams;

use super::{access, key::McpClient};
use crate::{
    AppState,
    error::{ApiError, BadRequest, Forbidden, NotFound, Unauthorized},
};

const DEFAULT_LIMIT: i64 = 20;
const MAX_LIMIT: i64 = 50;
const MAX_QUERY_CHARS: usize = 200;
const MAX_WORDS: usize = 10;

/// The notebooks the key can read, in the sidebar's order.
#[utoipa::path(
    get,
    path = "/v1/notebooks",
    summary = "List the notebooks",
    security(("api_key" = [])),
    responses((status = 200, description = "The notebooks", body = Vec<McpNotebook>), Unauthorized, Forbidden),
)]
pub(super) async fn notebooks(
    client: McpClient,
    State(state): State<AppState>,
) -> Result<Json<Vec<McpNotebook>>, ApiError> {
    let mut connection = state.pool.acquire().await?;
    let settings = access::authorise(&mut connection, &client.user, McpTool::ListNotebooks).await?;
    let rows: Vec<(String, String, bool, i64)> = sqlx::query_as(
        "SELECT b.id, b.name, b.is_default, COUNT(n.id)
         FROM notebooks b
         LEFT JOIN notes n ON n.notebook_id = b.id AND n.deleted_at IS NULL
         WHERE b.user_id = ? AND b.deleted_at IS NULL
         GROUP BY b.id, b.name, b.is_default, b.position
         ORDER BY b.position, b.id",
    )
    .bind(&client.user)
    .fetch_all(&mut *connection)
    .await?;
    let notebooks = rows
        .into_iter()
        .filter(|(id, ..)| access::can_read(&settings, id))
        .map(|(id, name, is_default, note_count)| McpNotebook {
            writable: access::can_write(&settings, &id),
            id,
            name,
            is_default,
            note_count,
        })
        .collect();
    Ok(Json(notebooks))
}

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct Search {
    /// Only notes of this notebook.
    notebook: Option<String>,
    /// Words that must all appear in the title or the body.
    #[serde(default)]
    q: String,
    /// At most this many notes, from 1 to 50 (default 20).
    limit: Option<i64>,
}

/// A `LIKE` pattern that matches `word` literally.
fn pattern(word: &str) -> String {
    let escaped = word
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// The most recently changed notes the key can read, narrowed by the search.
#[utoipa::path(
    get,
    path = "/v1/notes",
    summary = "List or search notes",
    security(("api_key" = [])),
    params(Search),
    responses((status = 200, description = "The notes", body = Vec<McpNoteSummary>), BadRequest, Unauthorized, Forbidden),
)]
pub(super) async fn notes(
    client: McpClient,
    State(state): State<AppState>,
    search: Result<Query<Search>, QueryRejection>,
) -> Result<Json<Vec<McpNoteSummary>>, ApiError> {
    let bad = |detail: String| ApiError::new(StatusCode::BAD_REQUEST, detail);
    let Query(search) = search.map_err(|rejection| bad(rejection.body_text()))?;
    if search.q.chars().count() > MAX_QUERY_CHARS {
        return Err(bad("`q` is longer than 200 characters".to_owned()));
    }
    let limit = match search.limit {
        None => DEFAULT_LIMIT,
        Some(limit) if limit >= 1 => limit.min(MAX_LIMIT),
        Some(_) => return Err(bad("`limit` must be at least 1".to_owned())),
    };
    let mut connection = state.pool.acquire().await?;
    let settings = access::authorise(&mut connection, &client.user, McpTool::SearchNotes).await?;
    if let Some(notebook) = &search.notebook {
        access::require_read(&settings, notebook)?;
    }
    let words: Vec<&str> = search.q.split_whitespace().take(MAX_WORDS).collect();

    // `LOCATE` and `LIKE` follow the column's collation, which ignores case and accents.
    let mut sql = String::from(
        "SELECT n.id, n.notebook_id, n.title,
             SUBSTRING(n.body, GREATEST(CAST(LOCATE(?, n.body) AS SIGNED) - 60, 1), 200),
             n.updated_at
         FROM notes n
         LEFT JOIN mcp_restrictions r
             ON r.user_id = n.user_id AND r.notebook_id = n.notebook_id
         WHERE n.user_id = ? AND n.deleted_at IS NULL AND COALESCE(r.can_read, TRUE)",
    );
    if search.notebook.is_some() {
        sql.push_str(" AND n.notebook_id = ?");
    }
    for _ in &words {
        sql.push_str(" AND (n.title LIKE ? OR n.body LIKE ?)");
    }
    sql.push_str(" ORDER BY n.updated_at DESC, n.id DESC LIMIT ?");
    // Only fixed text is added to the statement; every value is bound.
    let mut query =
        sqlx::query_as::<_, (String, String, String, String, String)>(sqlx::AssertSqlSafe(sql))
            .bind(words.first().copied().unwrap_or_default())
            .bind(&client.user);
    if let Some(notebook) = &search.notebook {
        query = query.bind(notebook);
    }
    for word in &words {
        query = query.bind(pattern(word)).bind(pattern(word));
    }
    let rows = query.bind(limit).fetch_all(&mut *connection).await?;
    let notes = rows
        .into_iter()
        .map(
            |(id, notebook_id, title, snippet, updated_at)| McpNoteSummary {
                id,
                notebook_id,
                title,
                snippet,
                updated_at,
            },
        )
        .collect();
    Ok(Json(notes))
}

/// The title and body of one note.
#[utoipa::path(
    get,
    path = "/v1/notes/{id}",
    summary = "Read one note",
    security(("api_key" = [])),
    params(("id" = String, Path, description = "The note")),
    responses((status = 200, description = "The note", body = McpNote), Unauthorized, Forbidden, NotFound),
)]
pub(super) async fn note(
    client: McpClient,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<McpNote>, ApiError> {
    let mut connection = state.pool.acquire().await?;
    let settings = access::authorise(&mut connection, &client.user, McpTool::GetNote).await?;
    let (id, notebook_id, title, body, updated_at): (String, String, String, String, String) =
        sqlx::query_as(
            "SELECT id, notebook_id, title, body, updated_at FROM notes
             WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(&id)
        .bind(&client.user)
        .fetch_optional(&mut *connection)
        .await?
        .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "No such note"))?;
    access::require_read(&settings, &notebook_id)?;
    Ok(Json(McpNote {
        id,
        notebook_id,
        title,
        body,
        updated_at,
    }))
}
