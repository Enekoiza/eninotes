//! `POST /v1/sync/push` (SRS 6.2).

use axum::{Json, extract::State, http::StatusCode};
use eninotes_proto::{ChangeResult, Entity, Outcome, PushRequest, PushResponse};
use sqlx::MySqlConnection;

use super::{
    TOMBSTONE_SECONDS,
    change::{Parsed, parse},
    edit,
};
use crate::{
    AppState,
    auth::Device,
    clock,
    error::{ApiError, ApiJson, BadRequest, Conflict, NotFound, TooLarge, Unauthorized},
};

const MAX_CHANGES: usize = 200;

fn label(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Applied => "applied",
        Outcome::Merged => "merged",
        Outcome::ConflictCopy => "conflict_copy",
    }
}

fn outcome_of(label: &str) -> Result<Outcome, ApiError> {
    match label {
        "applied" => Ok(Outcome::Applied),
        "merged" => Ok(Outcome::Merged),
        "conflict_copy" => Ok(Outcome::ConflictCopy),
        other => Err(ApiError::internal(format!(
            "unknown stored outcome {other}"
        ))),
    }
}

/// Applies up to 200 changes in one transaction. Sending the same `change_id`
/// again changes nothing and returns the first answer.
#[utoipa::path(
    post,
    path = "/v1/sync/push",
    summary = "Send local changes",
    security(("bearer" = [])),
    request_body = PushRequest,
    responses((status = 200, description = "What became of each change, in order", body = PushResponse), BadRequest, Unauthorized, NotFound, Conflict, TooLarge),
)]
pub(super) async fn push(
    device: Device,
    State(state): State<AppState>,
    ApiJson(request): ApiJson<PushRequest>,
) -> Result<Json<PushResponse>, ApiError> {
    if request.changes.len() > MAX_CHANGES {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("A push carries at most {MAX_CHANGES} changes"),
        ));
    }
    // Everything is checked before anything is written.
    let changes = request
        .changes
        .into_iter()
        .enumerate()
        .map(|(index, change)| parse(index, change))
        .collect::<Result<Vec<_>, _>>()?;

    let mut tx = state.pool.begin().await?;
    // Holding this row serialises the pushes of the account, so revisions never repeat.
    let mut rev: i64 =
        sqlx::query_scalar("SELECT rev FROM rev_counter WHERE user_id = ? FOR UPDATE")
            .bind(&device.user)
            .fetch_one(&mut *tx)
            .await?;
    let now = clock::now();
    let mut results = Vec::with_capacity(changes.len());
    for (index, change) in changes.iter().enumerate() {
        if let Some(done) = already_processed(&mut tx, &device, change).await? {
            results.push(done);
            continue;
        }
        let result = apply(&mut tx, &device, &mut rev, now, index, change).await?;
        sqlx::query(
            "INSERT INTO processed_changes (device_id, change_id, outcome, rev, processed_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&device.id)
        .bind(&change.change_key)
        .bind(label(result.outcome))
        .bind(result.rev)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        results.push(result);
    }
    sqlx::query("UPDATE rev_counter SET rev = ? WHERE user_id = ?")
        .bind(rev)
        .bind(&device.user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(PushResponse { results }))
}

/// What a device was told the first time, for a change it sends again.
async fn already_processed(
    tx: &mut MySqlConnection,
    device: &Device,
    change: &Parsed,
) -> Result<Option<ChangeResult>, ApiError> {
    let stored: Option<(String, i64)> = sqlx::query_as(
        "SELECT outcome, rev FROM processed_changes WHERE device_id = ? AND change_id = ?",
    )
    .bind(&device.id)
    .bind(&change.change_key)
    .fetch_optional(&mut *tx)
    .await?;
    stored
        .map(|(outcome, rev)| {
            Ok(ChangeResult {
                change_id: change.change_id.clone(),
                outcome: outcome_of(&outcome)?,
                rev,
            })
        })
        .transpose()
}

async fn apply(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: &mut i64,
    now: i64,
    index: usize,
    change: &Parsed,
) -> Result<ChangeResult, ApiError> {
    if change.base_rev.is_some() {
        return edit::apply(tx, device, rev, now, index, change).await;
    }
    let exists_in = match change.entity {
        Entity::Notebook => "notebooks",
        Entity::Note => "notes",
    };
    let taken: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT 1 FROM {exists_in} WHERE id = ?"
    )))
    .bind(&change.id)
    .fetch_optional(&mut *tx)
    .await?;
    if taken.is_some() {
        return Err(row_exists(index));
    }
    if let Some((notebook, _)) = &change.groups.placement {
        edit::revive_notebook(tx, device, rev, index, notebook).await?;
    }
    *rev += 1;
    match change.entity {
        Entity::Notebook => create_notebook(tx, device, *rev, now, index, change).await?,
        Entity::Note => create_note(tx, device, *rev, now, index, change).await?,
    }
    Ok(ChangeResult {
        change_id: change.change_id.clone(),
        outcome: Outcome::Applied,
        rev: *rev,
    })
}

fn row_exists(index: usize) -> ApiError {
    ApiError::new(
        StatusCode::CONFLICT,
        format!("change {index}: a row with this id already exists"),
    )
}

/// Another push created the same id between the check and the insert.
fn duplicate_is_conflict(index: usize) -> impl FnOnce(sqlx::Error) -> ApiError {
    move |error| match &error {
        sqlx::Error::Database(db) if db.is_unique_violation() => row_exists(index),
        _ => error.into(),
    }
}

fn purge_at(deleted_at: &Option<String>, now: i64) -> Option<i64> {
    deleted_at.as_ref().map(|_| now + TOMBSTONE_SECONDS)
}

fn missing(index: usize) -> ApiError {
    ApiError::internal(format!(
        "change {index} passed the checks without its groups"
    ))
}

async fn create_notebook(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: i64,
    now: i64,
    index: usize,
    change: &Parsed,
) -> Result<(), ApiError> {
    let groups = &change.groups;
    let (Some(name), Some(position), Some(color)) = (&groups.name, &groups.position, &groups.color)
    else {
        return Err(missing(index));
    };
    let deleted_at = groups.deleted_at.clone().flatten();
    sqlx::query(
        "INSERT INTO notebooks (id, user_id, name, position, color, is_default, created_at,
             updated_at, deleted_at, purge_at, rev, updated_by_device,
             name_rev, name_device, position_rev, position_device,
             color_rev, color_device, lifecycle_rev, lifecycle_device)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&change.id)
    .bind(&device.user)
    .bind(name)
    .bind(position)
    .bind(color)
    .bind(change.is_default)
    .bind(&change.created_at)
    .bind(&change.updated_at)
    .bind(&deleted_at)
    .bind(purge_at(&deleted_at, now))
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .execute(&mut *tx)
    .await
    .map_err(duplicate_is_conflict(index))?;
    Ok(())
}

async fn create_note(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: i64,
    now: i64,
    index: usize,
    change: &Parsed,
) -> Result<(), ApiError> {
    let groups = &change.groups;
    let (Some((title, body)), Some((notebook, position)), Some(pinned)) =
        (&groups.content, &groups.placement, groups.pinned)
    else {
        return Err(missing(index));
    };
    let deleted_at = groups.deleted_at.clone().flatten();
    sqlx::query(
        "INSERT INTO notes (id, user_id, notebook_id, title, body, position, pinned, created_at,
             updated_at, deleted_at, purge_at, rev, updated_by_device,
             content_rev, content_device, placement_rev, placement_device,
             flags_rev, flags_device, lifecycle_rev, lifecycle_device)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&change.id)
    .bind(&device.user)
    .bind(notebook)
    .bind(title)
    .bind(body)
    .bind(position)
    .bind(pinned)
    .bind(&change.created_at)
    .bind(&change.updated_at)
    .bind(&deleted_at)
    .bind(purge_at(&deleted_at, now))
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .bind(rev)
    .bind(&device.id)
    .execute(&mut *tx)
    .await
    .map_err(duplicate_is_conflict(index))?;
    Ok(())
}
