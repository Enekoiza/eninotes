//! The queue of local changes the server has not seen (SRS 6.2).
//!
//! Triggers (migration 0004) record which field groups of which row moved. The
//! values are read from the row when a change is sent, so editing a row again
//! before a sync costs nothing extra.

use eninotes_proto::{Change, Entity, Group};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use uuid::Uuid;

use super::{Result, Store};

/// What the server said about a change that was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settled {
    pub change_id: String,
    pub entity: Entity,
    pub id: String,
    /// `None` for a conflict copy: the server kept another text on the row,
    /// so the row is marked as coming from the revision the change was sent
    /// from, and the pull cursor goes back to just before the revision the row
    /// had locally (never below 1, never forward), so the next pull brings the
    /// original and the copy.
    pub rev: Option<i64>,
    /// The title and body the change carried, if it carried them. A text that
    /// went out unchanged is not queued again. Always `None` for a create: a
    /// create keeps its id when its row is edited again, so its answer may be
    /// for an earlier text.
    pub content: Option<(String, String)>,
}

impl Store {
    /// The oldest queued changes, up to `limit`, ready to send; notebooks go
    /// before notes, which may have moved into a notebook made after them. A change that
    /// was asked for before and has not changed since keeps its id, so that a
    /// retried push is recognised by the server (SRS 6.2).
    pub fn pending_changes(&self, limit: usize) -> Result<Vec<Change>> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            let rows = sqlx::query(
                "SELECT seq, entity, entity_id, base_rev, change_id,
                        json_extract(fields, '$.create') AS is_new,
                        json_extract(fields, '$.content') AS content,
                        json_extract(fields, '$.placement') AS placement,
                        json_extract(fields, '$.flags') AS flags,
                        json_extract(fields, '$.name') AS name,
                        json_extract(fields, '$.position') AS position,
                        json_extract(fields, '$.color') AS color,
                        json_extract(fields, '$.lifecycle') AS lifecycle
                 FROM outbox ORDER BY entity = 'notebook' DESC, seq LIMIT ?",
            )
            .bind(limit as i64)
            .fetch_all(&mut *tx)
            .await?;
            let mut changes = Vec::new();
            for row in &rows {
                let seq: i64 = row.try_get("seq")?;
                let entity: String = row.try_get("entity")?;
                let id: String = row.try_get("entity_id")?;
                let dirty = Dirty::of(row)?;
                let built = if entity == "note" {
                    note_change(&mut tx, &id, row.try_get("base_rev")?, &dirty).await?
                } else {
                    notebook_change(&mut tx, &id, row.try_get("base_rev")?, &dirty).await?
                };
                let Some(mut change) = built else {
                    // The row was purged for good before it was ever sent.
                    sqlx::query("DELETE FROM outbox WHERE seq = ?")
                        .bind(seq)
                        .execute(&mut *tx)
                        .await?;
                    continue;
                };
                let change_id = match row.try_get::<Option<String>, _>("change_id")? {
                    Some(change_id) => change_id,
                    None => {
                        let change_id = Uuid::now_v7().to_string();
                        sqlx::query("UPDATE outbox SET change_id = ? WHERE seq = ?")
                            .bind(&change_id)
                            .bind(seq)
                            .execute(&mut *tx)
                            .await?;
                        change_id
                    }
                };
                change.change_id = change_id;
                changes.push(change);
            }
            tx.commit().await?;
            Ok(changes)
        })
    }

    /// Whether anything queued would be sent: rows purged for good before
    /// they were ever sent do not count. Only reads.
    pub fn has_pending_changes(&self) -> Result<bool> {
        self.run(async {
            let queued: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM outbox o WHERE CASE o.entity
                     WHEN 'note' THEN EXISTS (SELECT 1 FROM notes WHERE id = o.entity_id)
                     ELSE EXISTS (SELECT 1 FROM notebooks WHERE id = o.entity_id) END)",
            )
            .fetch_one(&self.pool)
            .await?;
            Ok(queued)
        })
    }

    /// Takes sent changes off the queue. Only a row the server did not have
    /// yet takes the revision it was given: for any other, another device may
    /// have written in between, and only a pull tells what this one has seen.
    /// The server lets a device write over its own changes, so an old revision
    /// does no harm. That holds only while the device id stays the same; a new
    /// sign-in gets a new one, which is why the engine pulls after every push
    /// that sends something. A round cut short between its push and its pull
    /// can still leave an old revision behind. So can a row edited again while
    /// its change was on the way: it stays queued, and if the server already
    /// had it, it stays queued from the revision seen before the push, even
    /// after the pull. If this PC signs in again before sending it, the server
    /// takes its earlier write for another device's and keeps a conflict copy
    /// of an edited text. Raising that base to the pulled revision would hide a
    /// real edit from another device, so closing the gap needs the server to
    /// recognise the installation. A text that went out unchanged is not queued
    /// again.
    pub fn settle_pushed(&self, settled: &[Settled]) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            for one in settled {
                let entity = entity_name(one.entity);
                // A conflict copy leaves the row under the winner's text, which
                // this device has not seen: the row is marked as coming from the
                // revision the change was sent from, and the pull cursor goes
                // back to just before the revision the row had locally (never
                // below 1, never forward), so the next pull brings the original
                // and the copy.
                let base = if one.rev.is_none() {
                    let base: Option<Option<i64>> = sqlx::query_scalar(
                        "SELECT base_rev FROM outbox WHERE entity = ? AND entity_id = ?",
                    )
                    .bind(entity)
                    .bind(&one.id)
                    .fetch_optional(&mut *tx)
                    .await?;
                    Some(base.flatten().unwrap_or(0))
                } else {
                    None
                };
                let removed = sqlx::query(
                    "DELETE FROM outbox
                     WHERE entity = ? AND entity_id = ? AND change_id = ? AND edited_since_sent = 0",
                )
                .bind(entity)
                .bind(&one.id)
                .bind(&one.change_id)
                .execute(&mut *tx)
                .await?
                .rows_affected();
                // The row was edited while the change was on the way: a text
                // that went out unchanged is not queued again.
                if removed == 0
                    && one.entity == Entity::Note
                    && let Some((title, body)) = &one.content
                {
                    sqlx::query(
                        "UPDATE outbox SET fields = json_remove(fields, '$.content')
                         WHERE entity = 'note' AND entity_id = ?1
                           AND EXISTS (SELECT 1 FROM notes WHERE id = ?1 AND title = ?2 AND body = ?3)",
                    )
                    .bind(&one.id)
                    .bind(title)
                    .bind(body)
                    .execute(&mut *tx)
                    .await?;
                }
                let update = match one.entity {
                    Entity::Note => "UPDATE notes SET rev = ? WHERE id = ?",
                    Entity::Notebook => "UPDATE notebooks SET rev = ? WHERE id = ?",
                };
                let Some(rev) = one.rev else {
                    let base = base.unwrap_or(0);
                    let select = match one.entity {
                        Entity::Note => "SELECT rev FROM notes WHERE id = ?",
                        Entity::Notebook => "SELECT rev FROM notebooks WHERE id = ?",
                    };
                    let local: Option<Option<i64>> = sqlx::query_scalar(select)
                        .bind(&one.id)
                        .fetch_optional(&mut *tx)
                        .await?;
                    let target = local.flatten().map_or(1, |rev| (rev - 1).max(1));
                    sqlx::query(update)
                        .bind(base)
                        .bind(&one.id)
                        .execute(&mut *tx)
                        .await?;
                    let cursor: Option<String> = sqlx::query_scalar(
                        "SELECT value FROM sync_state WHERE key = 'last_pulled_rev'",
                    )
                    .fetch_optional(&mut *tx)
                    .await?;
                    if let Some(cursor) = cursor
                        && cursor.parse::<i64>().map_or(true, |v| v > target)
                    {
                        sqlx::query(
                            "INSERT INTO sync_state (key, value) VALUES ('last_pulled_rev', ?)
                             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                        )
                        .bind(target.to_string())
                        .execute(&mut *tx)
                        .await?;
                    }
                    sqlx::query("DELETE FROM outbox WHERE entity = ? AND entity_id = ? AND fields = '{}'")
                        .bind(entity)
                        .bind(&one.id)
                        .execute(&mut *tx)
                        .await?;
                    continue;
                };
                let first = match one.entity {
                    Entity::Note => "UPDATE notes SET rev = ? WHERE id = ? AND rev IS NULL",
                    Entity::Notebook => "UPDATE notebooks SET rev = ? WHERE id = ? AND rev IS NULL",
                };
                sqlx::query(first)
                    .bind(rev)
                    .bind(&one.id)
                    .execute(&mut *tx)
                    .await?;
                if removed == 0 {
                    sqlx::query(
                        "UPDATE outbox
                         SET base_rev = COALESCE(base_rev, ?), fields = json_remove(fields, '$.create'),
                             change_id = NULL, edited_since_sent = 0
                         WHERE entity = ? AND entity_id = ?",
                    )
                    .bind(rev)
                    .bind(entity)
                    .bind(&one.id)
                    .execute(&mut *tx)
                    .await?;
                    sqlx::query("DELETE FROM outbox WHERE entity = ? AND entity_id = ? AND fields = '{}'")
                        .bind(entity)
                        .bind(&one.id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            crate::trash::sweep(&mut tx).await?;
            tx.commit().await?;
            Ok(())
        })
    }
}

fn entity_name(entity: Entity) -> &'static str {
    match entity {
        Entity::Note => "note",
        Entity::Notebook => "notebook",
    }
}

struct Dirty {
    new: bool,
    content: bool,
    placement: bool,
    flags: bool,
    name: bool,
    position: bool,
    color: bool,
    lifecycle: bool,
}

impl Dirty {
    fn of(row: &SqliteRow) -> Result<Self> {
        let set =
            |column: &str| -> Result<bool> { Ok(row.try_get::<Option<i64>, _>(column)?.is_some()) };
        Ok(Self {
            new: set("is_new")?,
            content: set("content")?,
            placement: set("placement")?,
            flags: set("flags")?,
            name: set("name")?,
            position: set("position")?,
            color: set("color")?,
            lifecycle: set("lifecycle")?,
        })
    }
}

async fn note_change(
    db: &mut SqliteConnection,
    id: &str,
    base_rev: Option<i64>,
    dirty: &Dirty,
) -> Result<Option<Change>> {
    let Some(row) = sqlx::query(
        "SELECT notebook_id, title, body, position, pinned, created_at, updated_at, deleted_at
         FROM notes WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(None);
    };
    let deleted_at: Option<String> = row.try_get("deleted_at")?;
    let mut groups = Vec::new();
    if dirty.new || dirty.content {
        groups.push(Group::Content {
            title: row.try_get("title")?,
            body: row.try_get("body")?,
        });
    }
    if dirty.new || dirty.placement {
        groups.push(Group::Placement {
            notebook_id: row.try_get("notebook_id")?,
            position: row.try_get("position")?,
        });
    }
    if dirty.new || dirty.flags {
        groups.push(Group::Flags {
            pinned: row.try_get("pinned")?,
        });
    }
    if dirty.lifecycle || (dirty.new && deleted_at.is_some()) {
        groups.push(Group::Lifecycle { deleted_at });
    }
    Ok(Some(Change {
        change_id: String::new(),
        entity: Entity::Note,
        id: id.to_owned(),
        base_rev: if dirty.new { None } else { base_rev },
        created_at: dirty.new.then(|| row.try_get("created_at")).transpose()?,
        updated_at: row.try_get("updated_at")?,
        is_default: false,
        groups,
    }))
}

async fn notebook_change(
    db: &mut SqliteConnection,
    id: &str,
    base_rev: Option<i64>,
    dirty: &Dirty,
) -> Result<Option<Change>> {
    let Some(row) = sqlx::query(
        "SELECT name, position, color, is_default, created_at, updated_at, deleted_at
         FROM notebooks WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(None);
    };
    let deleted_at: Option<String> = row.try_get("deleted_at")?;
    let mut groups = Vec::new();
    if dirty.new || dirty.name {
        groups.push(Group::Name {
            name: row.try_get("name")?,
        });
    }
    if dirty.new || dirty.position {
        groups.push(Group::Position {
            position: row.try_get("position")?,
        });
    }
    if dirty.new || dirty.color {
        groups.push(Group::Color {
            color: row.try_get("color")?,
        });
    }
    if dirty.lifecycle || (dirty.new && deleted_at.is_some()) {
        groups.push(Group::Lifecycle { deleted_at });
    }
    Ok(Some(Change {
        change_id: String::new(),
        entity: Entity::Notebook,
        id: id.to_owned(),
        base_rev: if dirty.new { None } else { base_rev },
        created_at: dirty.new.then(|| row.try_get("created_at")).transpose()?,
        updated_at: row.try_get("updated_at")?,
        is_default: row.try_get("is_default")?,
        groups,
    }))
}
