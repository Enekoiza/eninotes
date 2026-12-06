//! `GET /v1/sync/pull` (SRS 6.3).

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    http::StatusCode,
};
use eninotes_proto::{NoteRow, NotebookRow, PullResponse};
use serde::Deserialize;
use utoipa::IntoParams;

use crate::{
    AppState,
    auth::Device,
    error::{ApiError, BadRequest, Gone, Unauthorized},
};

const DEFAULT_LIMIT: i64 = 500;
const MAX_LIMIT: i64 = 500;

#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub(super) struct Params {
    /// The `next_since` of the previous page; 0 for everything.
    #[serde(default)]
    since: i64,
    /// At most this many rows, from 1 to 500 (default 500).
    limit: Option<i64>,
    /// Set while paging through everything again after a 410.
    #[serde(default)]
    resync: bool,
}

fn bad_query(rejection: QueryRejection) -> ApiError {
    ApiError::new(StatusCode::BAD_REQUEST, rejection.body_text())
}

/// Notebooks and notes, tombstones included, changed after `since`, in revision order.
#[utoipa::path(
    get,
    path = "/v1/sync/pull",
    summary = "Fetch changes from other devices",
    security(("bearer" = [])),
    params(Params),
    responses((status = 200, description = "One page of changes", body = PullResponse), BadRequest, Unauthorized, Gone),
)]
pub(super) async fn pull(
    device: Device,
    State(state): State<AppState>,
    params: Result<Query<Params>, QueryRejection>,
) -> Result<Json<PullResponse>, ApiError> {
    let Query(params) = params.map_err(bad_query)?;
    if params.since < 0 {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "`since` cannot be negative",
        ));
    }
    let limit = match params.limit {
        None => DEFAULT_LIMIT,
        Some(limit) if limit >= 1 => limit.min(MAX_LIMIT),
        Some(_) => {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "`limit` must be at least 1",
            ));
        }
    };

    // One snapshot, so a push that lands halfway cannot split a page.
    let mut tx = state.pool.begin().await?;
    let purged_rev: i64 =
        sqlx::query_scalar("SELECT purged_rev FROM rev_counter WHERE user_id = ?")
            .bind(&device.user)
            .fetch_one(&mut *tx)
            .await?;
    // A device that has never pulled has nothing to lose, so it may start from zero.
    if !params.resync && params.since > 0 && params.since < purged_rev {
        return Err(ApiError::new(
            StatusCode::GONE,
            "Deletions older than this device's last pull were purged: pull everything again with `resync=true`",
        ));
    }
    let notebooks: Vec<(i64, NotebookRow)> = sqlx::query_as::<_, NotebookQuery>(
        "SELECT id, name, position, color, is_default, created_at, updated_at, deleted_at, rev
         FROM notebooks WHERE user_id = ? AND rev > ? ORDER BY rev LIMIT ?",
    )
    .bind(&device.user)
    .bind(params.since)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|row| (row.rev, row.into()))
    .collect();
    let notes: Vec<(i64, NoteRow)> = sqlx::query_as::<_, NoteQuery>(
        "SELECT id, notebook_id, title, body, position, pinned, created_at, updated_at,
             deleted_at, rev
         FROM notes WHERE user_id = ? AND rev > ? ORDER BY rev LIMIT ?",
    )
    .bind(&device.user)
    .bind(params.since)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|row| (row.rev, row.into()))
    .collect();
    tx.commit().await?;

    // Both lists are cut at the same revision, the `limit`-th of the two together.
    let mut every: Vec<i64> = notebooks
        .iter()
        .map(|(rev, _)| *rev)
        .chain(notes.iter().map(|(rev, _)| *rev))
        .collect();
    every.sort_unstable();
    let limit = usize::try_from(limit).unwrap_or(usize::MAX);
    let has_more = every.len() > limit;
    let next_since = match every.len() {
        0 => params.since,
        len => every[len.min(limit) - 1],
    };
    Ok(Json(PullResponse {
        notebooks: notebooks
            .into_iter()
            .filter(|(rev, _)| *rev <= next_since)
            .map(|(_, row)| row)
            .collect(),
        notes: notes
            .into_iter()
            .filter(|(rev, _)| *rev <= next_since)
            .map(|(_, row)| row)
            .collect(),
        next_since,
        has_more,
    }))
}

#[derive(sqlx::FromRow)]
struct NotebookQuery {
    id: String,
    name: String,
    position: String,
    color: Option<String>,
    is_default: bool,
    created_at: String,
    updated_at: String,
    deleted_at: Option<String>,
    rev: i64,
}

impl From<NotebookQuery> for NotebookRow {
    fn from(row: NotebookQuery) -> Self {
        Self {
            id: row.id,
            name: row.name,
            position: row.position,
            color: row.color,
            is_default: row.is_default,
            created_at: row.created_at,
            updated_at: row.updated_at,
            deleted_at: row.deleted_at,
            rev: row.rev,
        }
    }
}

#[derive(sqlx::FromRow)]
struct NoteQuery {
    id: String,
    notebook_id: String,
    title: String,
    body: String,
    position: String,
    pinned: bool,
    created_at: String,
    updated_at: String,
    deleted_at: Option<String>,
    rev: i64,
}

impl From<NoteQuery> for NoteRow {
    fn from(row: NoteQuery) -> Self {
        Self {
            id: row.id,
            notebook_id: row.notebook_id,
            title: row.title,
            body: row.body,
            position: row.position,
            pinned: row.pinned,
            created_at: row.created_at,
            updated_at: row.updated_at,
            deleted_at: row.deleted_at,
            rev: row.rev,
        }
    }
}
