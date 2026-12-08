//! Applying an edit of an existing row, group by group (SRS 6.2, 6.4).

use axum::http::StatusCode;
use eninotes_core::{
    merge::{Change, Rule, Stored, Verdict, conflict_title, decide, decide_lifecycle},
    position::Position,
};
use eninotes_proto::{ChangeResult, Entity, Outcome};
use sqlx::{MySqlConnection, Row, mysql::MySqlRow};
use uuid::Uuid;

use super::{TOMBSTONE_SECONDS, change::Parsed};
use crate::{auth::Device, clock, error::ApiError};

/// What one change did, before it becomes a [`ChangeResult`].
struct Tally {
    outcome: Outcome,
    /// The revision to report.
    rev: i64,
}

fn not_found(index: usize) -> ApiError {
    ApiError::new(
        StatusCode::NOT_FOUND,
        format!("change {index}: no such row"),
    )
}

fn purge_at(deleted_at: &Option<String>, now: i64) -> Option<i64> {
    deleted_at.as_ref().map(|_| now + TOMBSTONE_SECONDS)
}

fn stored(row: &MySqlRow, group: &str) -> Result<(i64, String), ApiError> {
    Ok((
        row.try_get(format!("{group}_rev").as_str())?,
        row.try_get(format!("{group}_device").as_str())?,
    ))
}

/// Edit wins over delete: every group of the row counts, not only the lifecycle one.
fn lifecycle_verdict(
    row: &MySqlRow,
    groups: [&str; 4],
    base_rev: i64,
    device: &str,
    deletes: bool,
) -> Result<Verdict, ApiError> {
    let written = groups
        .iter()
        .map(|group| stored(row, group))
        .collect::<Result<Vec<_>, _>>()?;
    let written: Vec<Stored<'_>> = written
        .iter()
        .map(|(rev, writer)| Stored {
            rev: *rev,
            device: writer,
        })
        .collect();
    Ok(decide_lifecycle(
        &written,
        Change {
            base_rev,
            device,
            deletes,
        },
    ))
}

pub(super) async fn apply(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: &mut i64,
    now: i64,
    index: usize,
    change: &Parsed,
) -> Result<ChangeResult, ApiError> {
    let tally = match change.entity {
        Entity::Note => edit_note(tx, device, rev, now, index, change).await?,
        Entity::Notebook => edit_notebook(tx, device, rev, now, index, change).await?,
    };
    Ok(ChangeResult {
        change_id: change.change_id.clone(),
        outcome: tally.outcome,
        rev: tally.rev,
    })
}

/// A notebook that was deleted comes back when something is added to it.
pub(super) async fn revive_notebook(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: &mut i64,
    index: usize,
    notebook: &str,
) -> Result<(), ApiError> {
    let deleted_at: Option<Option<String>> = sqlx::query_scalar(
        "SELECT deleted_at FROM notebooks WHERE id = ? AND user_id = ? FOR UPDATE",
    )
    .bind(notebook)
    .bind(&device.user)
    .fetch_optional(&mut *tx)
    .await?;
    match deleted_at {
        None => Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            format!("change {index}: the notebook is unknown"),
        )),
        Some(None) => Ok(()),
        Some(Some(_)) => {
            *rev += 1;
            sqlx::query(
                "UPDATE notebooks SET deleted_at = NULL, purge_at = NULL, rev = ?,
                     updated_by_device = ?, lifecycle_rev = ?, lifecycle_device = ?
                 WHERE id = ?",
            )
            .bind(*rev)
            .bind(&device.id)
            .bind(*rev)
            .bind(&device.id)
            .bind(notebook)
            .execute(&mut *tx)
            .await?;
            Ok(())
        }
    }
}

async fn edit_note(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: &mut i64,
    now: i64,
    index: usize,
    change: &Parsed,
) -> Result<Tally, ApiError> {
    let base_rev = change.base_rev.unwrap_or_default();
    let row = sqlx::query("SELECT * FROM notes WHERE id = ? AND user_id = ? FOR UPDATE")
        .bind(&change.id)
        .bind(&device.user)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| not_found(index))?;
    let groups = &change.groups;
    let row_rev: i64 = row.try_get("rev")?;
    let was_deleted = row.try_get::<Option<String>, _>("deleted_at")?.is_some();
    let mut notebook: String = row.try_get("notebook_id")?;
    let mut position: String = row.try_get("position")?;
    let mut tally = Tally {
        outcome: Outcome::Applied,
        rev: row_rev,
    };

    // The verdicts come first: they do not depend on the revisions handed out below.
    let verdict = |rule: Rule, group: &str| -> Result<Verdict, ApiError> {
        let (rev, writer) = stored(&row, group)?;
        Ok(decide(
            rule,
            Stored {
                rev,
                device: &writer,
            },
            Change {
                base_rev,
                device: &device.id,
                deletes: false,
            },
        ))
    };
    let content = groups
        .content
        .as_ref()
        .map(|_| verdict(Rule::Copy, "content"))
        .transpose()?;
    let placement = groups
        .placement
        .as_ref()
        .map(|_| verdict(Rule::LastArrival, "placement"))
        .transpose()?;
    let flags = groups
        .pinned
        .map(|_| verdict(Rule::LastArrival, "flags"))
        .transpose()?;
    let lifecycle = groups
        .deleted_at
        .as_ref()
        .map(|deleted_at| {
            lifecycle_verdict(
                &row,
                ["content", "placement", "flags", "lifecycle"],
                base_rev,
                &device.id,
                deleted_at.is_some(),
            )
        })
        .transpose()?;

    let writes =
        |verdict: Option<Verdict>| matches!(verdict, Some(Verdict::Apply | Verdict::Overwrite));
    let content_written = writes(content);
    let placement_written = writes(placement);
    let flags_written = writes(flags);
    let lifecycle_written = writes(lifecycle);
    let merged = placement == Some(Verdict::Overwrite)
        || flags == Some(Verdict::Overwrite)
        || lifecycle == Some(Verdict::Skip);

    if placement_written && let Some((target, key)) = &groups.placement {
        revive_notebook(tx, device, rev, index, target).await?;
        notebook.clone_from(target);
        position.clone_from(key);
    }
    let pinned: bool = match (groups.pinned, flags_written) {
        (Some(pinned), true) => pinned,
        _ => row.try_get("pinned")?,
    };
    // An edit of a deleted note brings it back, unless this change says otherwise.
    let revive = was_deleted
        && groups.deleted_at.is_none()
        && (content_written || placement_written || flags_written);

    if content_written || placement_written || flags_written || lifecycle_written || revive {
        *rev += 1;
        let stamp = *rev;
        let mut deleted_at: Option<String> = row.try_get("deleted_at")?;
        if lifecycle_written {
            deleted_at = groups.deleted_at.clone().flatten();
        } else if revive {
            deleted_at = None;
        }
        let (title, body): (String, String) = match (&groups.content, content_written) {
            (Some((title, body)), true) => (title.clone(), body.clone()),
            _ => (row.try_get("title")?, row.try_get("body")?),
        };
        let pick = |written: bool, group: &str| -> Result<(i64, String), ApiError> {
            if written {
                Ok((stamp, device.id.clone()))
            } else {
                stored(&row, group)
            }
        };
        let (content_rev, content_device) = pick(content_written, "content")?;
        let (placement_rev, placement_device) = pick(placement_written, "placement")?;
        let (flags_rev, flags_device) = pick(flags_written, "flags")?;
        let (lifecycle_rev, lifecycle_device) = pick(lifecycle_written || revive, "lifecycle")?;
        sqlx::query(
            "UPDATE notes SET notebook_id = ?, title = ?, body = ?, position = ?, pinned = ?,
                 updated_at = ?, deleted_at = ?, purge_at = ?, rev = ?, updated_by_device = ?,
                 content_rev = ?, content_device = ?, placement_rev = ?, placement_device = ?,
                 flags_rev = ?, flags_device = ?, lifecycle_rev = ?, lifecycle_device = ?
             WHERE id = ?",
        )
        .bind(&notebook)
        .bind(&title)
        .bind(&body)
        .bind(&position)
        .bind(pinned)
        .bind(&change.updated_at)
        .bind(&deleted_at)
        .bind(purge_at(&deleted_at, now))
        .bind(stamp)
        .bind(&device.id)
        .bind(content_rev)
        .bind(&content_device)
        .bind(placement_rev)
        .bind(&placement_device)
        .bind(flags_rev)
        .bind(&flags_device)
        .bind(lifecycle_rev)
        .bind(&lifecycle_device)
        .bind(&change.id)
        .execute(&mut *tx)
        .await?;
        tally.rev = stamp;
    } else if lifecycle == Some(Verdict::Skip) {
        tally.rev = resend("UPDATE notes SET rev = ? WHERE id = ?", tx, rev, &change.id).await?;
    }

    if content == Some(Verdict::Copy) {
        if let Some((title, body)) = &groups.content {
            // The text that lost is kept, so nothing the device wrote is lost.
            let title = conflict_title(title, &device_name(tx, device).await?, &clock::date(now));
            let place = Place {
                notebook: &notebook,
                position: &position,
                pinned,
            };
            let copy_rev = conflict_copy(tx, device, rev, change, &place, &title, body).await?;
            tally = Tally {
                outcome: Outcome::ConflictCopy,
                rev: copy_rev,
            };
        }
    } else if merged {
        tally.outcome = Outcome::Merged;
    }
    Ok(tally)
}

/// Gives a row a new revision without changing it, so that a device whose
/// delete was dropped receives the row again.
async fn resend(
    update: &'static str,
    tx: &mut MySqlConnection,
    rev: &mut i64,
    id: &str,
) -> Result<i64, ApiError> {
    *rev += 1;
    sqlx::query(update)
        .bind(*rev)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    Ok(*rev)
}

async fn device_name(tx: &mut MySqlConnection, device: &Device) -> Result<String, ApiError> {
    Ok(sqlx::query_scalar("SELECT name FROM devices WHERE id = ?")
        .bind(&device.id)
        .fetch_one(&mut *tx)
        .await?)
}

/// Where the note that won sits on its board.
struct Place<'a> {
    notebook: &'a str,
    position: &'a str,
    pinned: bool,
}

/// Inserts the note that keeps the text that lost, directly after the original,
/// and returns its revision.
#[allow(clippy::too_many_arguments)]
async fn conflict_copy(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: &mut i64,
    change: &Parsed,
    place: &Place<'_>,
    title: &str,
    body: &str,
) -> Result<i64, ApiError> {
    let next: Option<String> = sqlx::query_scalar(
        "SELECT position FROM notes
         WHERE user_id = ? AND notebook_id = ? AND deleted_at IS NULL AND position > ?
           AND pinned = ?
         ORDER BY position LIMIT 1",
    )
    .bind(&device.user)
    .bind(place.notebook)
    .bind(place.position)
    .bind(place.pinned)
    .fetch_optional(&mut *tx)
    .await?;
    let key = |text: &str| {
        Position::parse(text).map_err(|_| ApiError::internal("a stored position is malformed"))
    };
    let lower = key(place.position)?;
    let upper = next.as_deref().map(key).transpose()?;
    let position = Position::between(Some(&lower), upper.as_ref())
        .map_err(|_| ApiError::internal("no position fits after the original"))?
        .to_string();
    *rev += 1;
    let id = Uuid::now_v7().to_string();
    sqlx::query(
        "INSERT INTO notes (id, user_id, notebook_id, title, body, position, pinned, created_at,
             updated_at, deleted_at, purge_at, rev, updated_by_device,
             content_rev, content_device, placement_rev, placement_device,
             flags_rev, flags_device, lifecycle_rev, lifecycle_device)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, NULL, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(&device.user)
    .bind(place.notebook)
    .bind(title)
    .bind(body)
    .bind(&position)
    .bind(place.pinned)
    .bind(&change.updated_at)
    .bind(&change.updated_at)
    .bind(*rev)
    .bind(&device.id)
    .bind(*rev)
    .bind(&device.id)
    .bind(*rev)
    .bind(&device.id)
    .bind(*rev)
    .bind(&device.id)
    .bind(*rev)
    .bind(&device.id)
    .execute(&mut *tx)
    .await?;
    Ok(*rev)
}

async fn edit_notebook(
    tx: &mut MySqlConnection,
    device: &Device,
    rev: &mut i64,
    now: i64,
    index: usize,
    change: &Parsed,
) -> Result<Tally, ApiError> {
    let base_rev = change.base_rev.unwrap_or_default();
    let row = sqlx::query("SELECT * FROM notebooks WHERE id = ? AND user_id = ? FOR UPDATE")
        .bind(&change.id)
        .bind(&device.user)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| not_found(index))?;
    let groups = &change.groups;
    let row_rev: i64 = row.try_get("rev")?;
    let verdict = |rule: Rule, group: &str| -> Result<Verdict, ApiError> {
        let (rev, writer) = stored(&row, group)?;
        Ok(decide(
            rule,
            Stored {
                rev,
                device: &writer,
            },
            Change {
                base_rev,
                device: &device.id,
                deletes: false,
            },
        ))
    };
    let name = groups
        .name
        .as_ref()
        .map(|_| verdict(Rule::LastArrival, "name"))
        .transpose()?;
    let position = groups
        .position
        .as_ref()
        .map(|_| verdict(Rule::LastArrival, "position"))
        .transpose()?;
    let color = groups
        .color
        .as_ref()
        .map(|_| verdict(Rule::LastArrival, "color"))
        .transpose()?;
    let lifecycle = groups
        .deleted_at
        .as_ref()
        .map(|deleted_at| {
            lifecycle_verdict(
                &row,
                ["name", "position", "color", "lifecycle"],
                base_rev,
                &device.id,
                deleted_at.is_some(),
            )
        })
        .transpose()?;

    let writes =
        |verdict: Option<Verdict>| matches!(verdict, Some(Verdict::Apply | Verdict::Overwrite));
    let (name_w, position_w, color_w, lifecycle_w) = (
        writes(name),
        writes(position),
        writes(color),
        writes(lifecycle),
    );
    let merged = [name, position, color].contains(&Some(Verdict::Overwrite))
        || lifecycle == Some(Verdict::Skip);
    let mut tally = Tally {
        outcome: if merged {
            Outcome::Merged
        } else {
            Outcome::Applied
        },
        rev: row_rev,
    };
    if name_w || position_w || color_w || lifecycle_w {
        *rev += 1;
        let stamp = *rev;
        let mut deleted_at: Option<String> = row.try_get("deleted_at")?;
        if lifecycle_w {
            deleted_at = groups.deleted_at.clone().flatten();
        }
        let pick = |written: bool, group: &str| -> Result<(i64, String), ApiError> {
            if written {
                Ok((stamp, device.id.clone()))
            } else {
                stored(&row, group)
            }
        };
        let (name_rev, name_device) = pick(name_w, "name")?;
        let (position_rev, position_device) = pick(position_w, "position")?;
        let (color_rev, color_device) = pick(color_w, "color")?;
        let (lifecycle_rev, lifecycle_device) = pick(lifecycle_w, "lifecycle")?;
        let new_name: String = match (&groups.name, name_w) {
            (Some(value), true) => value.clone(),
            _ => row.try_get("name")?,
        };
        let new_position: String = match (&groups.position, position_w) {
            (Some(value), true) => value.clone(),
            _ => row.try_get("position")?,
        };
        let new_color: Option<String> = match (&groups.color, color_w) {
            (Some(value), true) => value.clone(),
            _ => row.try_get("color")?,
        };
        sqlx::query(
            "UPDATE notebooks SET name = ?, position = ?, color = ?, updated_at = ?,
                 deleted_at = ?, purge_at = ?, rev = ?, updated_by_device = ?,
                 name_rev = ?, name_device = ?, position_rev = ?, position_device = ?,
                 color_rev = ?, color_device = ?, lifecycle_rev = ?, lifecycle_device = ?
             WHERE id = ?",
        )
        .bind(&new_name)
        .bind(&new_position)
        .bind(&new_color)
        .bind(&change.updated_at)
        .bind(&deleted_at)
        .bind(purge_at(&deleted_at, now))
        .bind(stamp)
        .bind(&device.id)
        .bind(name_rev)
        .bind(&name_device)
        .bind(position_rev)
        .bind(&position_device)
        .bind(color_rev)
        .bind(&color_device)
        .bind(lifecycle_rev)
        .bind(&lifecycle_device)
        .bind(&change.id)
        .execute(&mut *tx)
        .await?;
        tally.rev = stamp;
    } else if lifecycle == Some(Verdict::Skip) {
        let update = "UPDATE notebooks SET rev = ? WHERE id = ?";
        tally.rev = resend(update, tx, rev, &change.id).await?;
    }
    Ok(tally)
}
