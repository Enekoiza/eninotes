//! Writing with the key (SRS 8.2). Writes stamp revisions as a push does, with
//! the key's id as the author, so devices receive them on their next pull and a
//! device edit made meanwhile follows the usual conflict rules.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use eninotes_core::{
    note::{MAX_BODY_BYTES, validate_title},
    notebook::validate_name,
    position::Position,
};
use eninotes_proto::{
    McpNewNote, McpNewNotebook, McpNoteEdit, McpNotebook, McpSettings, McpTool, McpWritten,
};
use sqlx::{MySql, MySqlConnection, Transaction};
use uuid::Uuid;

use super::{
    access, activity,
    key::{KeyKind, McpClient},
};
use crate::{
    AppState, clock,
    error::{
        ApiError, ApiJson, BadRequest, Forbidden, NotFound, TooLarge, TooManyRequests, Unauthorized,
    },
    sync,
};

/// A write in progress: the account is locked and `rev` is the last one handed out.
struct Write {
    tx: Transaction<'static, MySql>,
    settings: McpSettings,
    rev: i64,
    now: i64,
}

fn bad(detail: &str) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, detail)
}

fn require_write(settings: &McpSettings, notebook: &str) -> Result<(), ApiError> {
    if access::can_write(settings, notebook) {
        Ok(())
    } else {
        Err(access::forbidden("This notebook cannot be written"))
    }
}

fn check_title(title: &str) -> Result<(), ApiError> {
    validate_title(title).map_err(|_| bad("`title` has more than 200 characters"))
}

fn check_body(body: &str) -> Result<(), ApiError> {
    if body.len() > MAX_BODY_BYTES {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "The note would be larger than 1 MiB",
        ));
    }
    Ok(())
}

/// `text` as a new paragraph after `body`.
fn appended(body: &str, text: &str) -> String {
    let separator = if body.is_empty() || body.ends_with("\n\n") {
        ""
    } else if body.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{body}{separator}{text}")
}

fn position_of(text: Option<String>) -> Result<Option<Position>, ApiError> {
    text.map(|text| Position::parse(&text))
        .transpose()
        .map_err(|_| ApiError::internal("a stored position is malformed"))
}

fn between(lower: Option<&Position>, upper: Option<&Position>) -> Result<String, ApiError> {
    Position::between(lower, upper)
        .map(|position| position.to_string())
        .map_err(|_| ApiError::internal("no position fits"))
}

/// Starts a write of `bytes` bytes of text, once the tool and the limits allow it.
async fn begin(
    state: &AppState,
    user: &str,
    tool: McpTool,
    bytes: usize,
) -> Result<Write, ApiError> {
    let mut tx = state.pool.begin().await?;
    let rev = sync::lock_rev(&mut tx, user).await?;
    let settings = access::authorise(&mut tx, user, tool).await?;
    if bytes as i64 > settings.max_note_bytes {
        return Err(ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            format!(
                "At most {} bytes of text can be sent at once",
                settings.max_note_bytes
            ),
        ));
    }
    let now = clock::now();
    // The account is locked, so two writes cannot both take the last place.
    if activity::since(&mut tx, user, now - 60).await? >= settings.writes_per_minute {
        return Err(ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many writes in the last minute",
        ));
    }
    Ok(Write {
        tx,
        settings,
        rev,
        now,
    })
}

impl Write {
    /// Records the activity and makes everything permanent.
    async fn finish(
        mut self,
        client: &McpClient,
        tool: McpTool,
        note: Option<&str>,
        title: &str,
    ) -> Result<(), ApiError> {
        activity::record(
            &mut self.tx,
            &client.user,
            client.kind,
            self.now,
            tool,
            note,
            title,
        )
        .await?;
        sync::save_rev(&mut self.tx, &client.user, self.rev).await?;
        self.tx.commit().await?;
        Ok(())
    }
}

/// The key's id, once it is known to be still the current key: it may have been
/// revoked or rotated while this request waited for its turn. A locking read: it
/// sees a rotation or revocation committed after this transaction's snapshot,
/// waits for one in progress, and holds the key until the write commits, so a
/// rotation cannot pass it.
async fn author(tx: &mut MySqlConnection, client: &McpClient) -> Result<String, ApiError> {
    // Only the table of this key is locked, so a write with one key never holds
    // back the rotation of the other.
    let check = match client.kind {
        KeyKind::Local => "SELECT 1 FROM mcp_keys WHERE user_id = ? AND id = ? FOR SHARE",
        KeyKind::Remote => "SELECT 1 FROM mcp_remote_keys WHERE user_id = ? AND id = ? FOR SHARE",
    };
    let current: Option<i32> = sqlx::query_scalar(check)
        .bind(&client.user)
        .bind(&client.key_id)
        .fetch_optional(tx)
        .await?;
    current
        .map(|_| client.key_id.clone())
        .ok_or_else(ApiError::unauthorized)
}

/// The notebook a new note goes to: the one named, the default one, or the Inbox.
async fn target(
    tx: &mut MySqlConnection,
    user: &str,
    named: Option<&str>,
    default: Option<&str>,
) -> Result<String, ApiError> {
    for id in named.into_iter().chain(default) {
        let found: Option<String> = sqlx::query_scalar(
            "SELECT id FROM notebooks WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
        )
        .bind(id)
        .bind(user)
        .fetch_optional(&mut *tx)
        .await?;
        match found {
            Some(id) => return Ok(id),
            None if named.is_some() => {
                return Err(ApiError::new(StatusCode::NOT_FOUND, "No such notebook"));
            }
            // The default notebook was deleted: the Inbox takes over.
            None => {}
        }
    }
    sqlx::query_scalar(
        "SELECT id FROM notebooks WHERE user_id = ? AND is_default AND deleted_at IS NULL
         ORDER BY position, id LIMIT 1",
    )
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| bad("There is no notebook to write to: sync the app first"))
}

/// Adds a note at the top of a notebook.
#[utoipa::path(
    post,
    path = "/v1/notes",
    summary = "Create a note",
    security(("api_key" = [])),
    request_body = McpNewNote,
    responses((status = 201, description = "The new note", body = McpWritten), BadRequest, Unauthorized, Forbidden, NotFound, TooLarge, TooManyRequests),
)]
pub(super) async fn create_note(
    client: McpClient,
    State(state): State<AppState>,
    ApiJson(request): ApiJson<McpNewNote>,
) -> Result<(StatusCode, Json<McpWritten>), ApiError> {
    check_title(&request.title)?;
    check_body(&request.body)?;
    let bytes = request.body.len();
    let mut write = begin(&state, &client.user, McpTool::CreateNote, bytes).await?;
    let author = author(&mut write.tx, &client).await?;
    let notebook = target(
        &mut write.tx,
        &client.user,
        request.notebook_id.as_deref(),
        write.settings.default_notebook_id.as_deref(),
    )
    .await?;
    require_write(&write.settings, &notebook)?;
    let first: Option<String> = sqlx::query_scalar(
        "SELECT position FROM notes
         WHERE user_id = ? AND notebook_id = ? AND deleted_at IS NULL AND NOT pinned
         ORDER BY position LIMIT 1",
    )
    .bind(&client.user)
    .bind(&notebook)
    .fetch_optional(&mut *write.tx)
    .await?;
    let position = between(None, position_of(first)?.as_ref())?;
    let id = Uuid::now_v7().to_string();
    let when = clock::timestamp(write.now);
    write.rev += 1;
    let rev = write.rev;
    sqlx::query(
        "INSERT INTO notes (id, user_id, notebook_id, title, body, position, pinned, origin,
             created_at, updated_at, rev, updated_by_device,
             content_rev, content_device, placement_rev, placement_device,
             flags_rev, flags_device, lifecycle_rev, lifecycle_device)
         VALUES (?, ?, ?, ?, ?, ?, FALSE, 'mcp', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&client.user)
    .bind(&notebook)
    .bind(&request.title)
    .bind(&request.body)
    .bind(&position)
    .bind(&when)
    .bind(&when)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .execute(&mut *write.tx)
    .await?;
    write
        .finish(&client, McpTool::CreateNote, Some(&id), &request.title)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(McpWritten {
            id,
            notebook_id: notebook,
            title: Some(request.title),
        }),
    ))
}

/// Appends to a note, or replaces its title or body.
#[utoipa::path(
    patch,
    path = "/v1/notes/{id}",
    summary = "Change a note",
    security(("api_key" = [])),
    params(("id" = String, Path, description = "The note")),
    request_body = McpNoteEdit,
    responses((status = 200, description = "The changed note", body = McpWritten), BadRequest, Unauthorized, Forbidden, NotFound, TooLarge, TooManyRequests),
)]
pub(super) async fn edit_note(
    client: McpClient,
    State(state): State<AppState>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<McpNoteEdit>,
) -> Result<Json<McpWritten>, ApiError> {
    let replaces = request.title.is_some() || request.body.is_some();
    let tool = match &request.append {
        Some(text) if !replaces && !text.is_empty() => McpTool::AppendToNote,
        None if replaces => McpTool::UpdateNote,
        _ => return Err(bad("Send `append`, or `title` and `body`")),
    };
    let sent = request.append.as_ref().or(request.body.as_ref());
    let mut write = begin(&state, &client.user, tool, sent.map_or(0, String::len)).await?;
    let author = author(&mut write.tx, &client).await?;
    let (id, notebook, title, body): (String, String, String, String) = sqlx::query_as(
        "SELECT id, notebook_id, title, body FROM notes
         WHERE id = ? AND user_id = ? AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(&id)
    .bind(&client.user)
    .fetch_optional(&mut *write.tx)
    .await?
    .ok_or_else(|| ApiError::new(StatusCode::NOT_FOUND, "No such note"))?;
    require_write(&write.settings, &notebook)?;
    let body = match &request.append {
        Some(text) => appended(&body, text),
        None => request.body.unwrap_or(body),
    };
    let sent_title = request.title.is_some();
    let title = request.title.unwrap_or(title);
    check_title(&title)?;
    check_body(&body)?;
    write.rev += 1;
    sqlx::query(
        "UPDATE notes SET title = ?, body = ?, origin = 'mcp', updated_at = ?, rev = ?,
             updated_by_device = ?, content_rev = ?, content_device = ?
         WHERE id = ?",
    )
    .bind(&title)
    .bind(&body)
    .bind(clock::timestamp(write.now))
    .bind(write.rev)
    .bind(&author)
    .bind(write.rev)
    .bind(&author)
    .bind(&id)
    .execute(&mut *write.tx)
    .await?;
    let title_shown = sent_title || access::can_read(&write.settings, &notebook);
    write.finish(&client, tool, Some(&id), &title).await?;
    Ok(Json(McpWritten {
        id,
        notebook_id: notebook,
        title: title_shown.then_some(title),
    }))
}

/// Adds a notebook at the end of the sidebar.
#[utoipa::path(
    post,
    path = "/v1/notebooks",
    summary = "Create a notebook",
    security(("api_key" = [])),
    request_body = McpNewNotebook,
    responses((status = 201, description = "The new notebook", body = McpNotebook), BadRequest, Unauthorized, Forbidden, TooLarge, TooManyRequests),
)]
pub(super) async fn create_notebook(
    client: McpClient,
    State(state): State<AppState>,
    ApiJson(request): ApiJson<McpNewNotebook>,
) -> Result<(StatusCode, Json<McpNotebook>), ApiError> {
    let name =
        validate_name(&request.name).map_err(|_| bad("`name` must have 1 to 100 characters"))?;
    let mut write = begin(&state, &client.user, McpTool::CreateNotebook, name.len()).await?;
    let author = author(&mut write.tx, &client).await?;
    let last: Option<String> = sqlx::query_scalar(
        "SELECT position FROM notebooks WHERE user_id = ? AND deleted_at IS NULL
         ORDER BY position DESC LIMIT 1",
    )
    .bind(&client.user)
    .fetch_optional(&mut *write.tx)
    .await?;
    let position = between(position_of(last)?.as_ref(), None)?;
    let id = Uuid::now_v7().to_string();
    let when = clock::timestamp(write.now);
    write.rev += 1;
    let rev = write.rev;
    sqlx::query(
        "INSERT INTO notebooks (id, user_id, name, position, created_at, updated_at, rev,
             updated_by_device, name_rev, name_device, position_rev, position_device,
             color_rev, color_device, lifecycle_rev, lifecycle_device)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&client.user)
    .bind(name)
    .bind(&position)
    .bind(&when)
    .bind(&when)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .bind(rev)
    .bind(&author)
    .execute(&mut *write.tx)
    .await?;
    write
        .finish(&client, McpTool::CreateNotebook, None, name)
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(McpNotebook {
            id,
            name: name.to_owned(),
            is_default: false,
            note_count: 0,
            writable: true,
        }),
    ))
}
