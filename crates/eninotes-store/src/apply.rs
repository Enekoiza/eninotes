//! Applying a page of changes from the server (SRS 6.3, 6.5).

use eninotes_core::position::Position;
use eninotes_proto::{NoteRow, NotebookRow, PullResponse};
use sqlx::{Row, SqliteConnection};

use super::Result;
use super::Store;
use crate::text;

/// The field groups of one row that still wait to be sent.
#[derive(Default)]
struct Pending {
    any: bool,
    content: bool,
    placement: bool,
    flags: bool,
    name: bool,
    position: bool,
    color: bool,
    lifecycle: bool,
}

impl Pending {
    async fn of(db: &mut SqliteConnection, entity: &str, id: &str) -> Result<Self> {
        let Some(row) = sqlx::query(
            "SELECT json_extract(fields, '$.create') AS is_new,
                    json_extract(fields, '$.content') AS content,
                    json_extract(fields, '$.placement') AS placement,
                    json_extract(fields, '$.flags') AS flags,
                    json_extract(fields, '$.name') AS name,
                    json_extract(fields, '$.position') AS position,
                    json_extract(fields, '$.color') AS color,
                    json_extract(fields, '$.lifecycle') AS lifecycle
             FROM outbox WHERE entity = ? AND entity_id = ?",
        )
        .bind(entity)
        .bind(id)
        .fetch_optional(&mut *db)
        .await?
        else {
            return Ok(Self::default());
        };
        let set =
            |column: &str| -> Result<bool> { Ok(row.try_get::<Option<i64>, _>(column)?.is_some()) };
        // A row the server has never had is pending in every group.
        let all = set("is_new")?;
        Ok(Self {
            any: true,
            content: all || set("content")?,
            placement: all || set("placement")?,
            flags: all || set("flags")?,
            name: all || set("name")?,
            position: all || set("position")?,
            color: all || set("color")?,
            lifecycle: all || set("lifecycle")?,
        })
    }
}

impl Store {
    /// Brings back every deleted notebook that still holds a live note, so that
    /// the note is not orphaned (SRS 6.4), and queues that for the server.
    /// Only right after a whole pull: halfway, the notes may still be on a
    /// later page. Returns how many came back.
    pub fn restore_notebooks_in_use(&self) -> Result<u64> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            let restored = sqlx::query(
                "UPDATE notebooks SET deleted_at = NULL, purged = 0
                 WHERE deleted_at IS NOT NULL
                   AND EXISTS (SELECT 1 FROM notes n
                               WHERE n.notebook_id = notebooks.id AND n.deleted_at IS NULL)
                   AND NOT EXISTS (SELECT 1 FROM outbox o
                                   WHERE o.entity = 'notebook' AND o.entity_id = notebooks.id
                                     AND json_extract(o.fields, '$.lifecycle') IS NOT NULL)",
            )
            .execute(&mut *tx)
            .await?
            .rows_affected();
            tx.commit().await?;
            Ok(restored)
        })
    }

    /// Applies one page in a single transaction and remembers how far the
    /// device has got. A field group with a change still waiting to be sent is
    /// left as it is; it goes out on the next push (SRS 6.3).
    pub fn apply_pull(&self, page: &PullResponse) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            // The triggers that fill the outbox stay silent while this is set.
            sqlx::query("INSERT OR REPLACE INTO sync_state (key, value) VALUES ('applying', '1')")
                .execute(&mut *tx)
                .await?;
            for row in &page.notebooks {
                apply_notebook(&mut tx, row).await?;
            }
            for row in &page.notes {
                apply_note(&mut tx, row).await?;
            }
            sqlx::query("DELETE FROM sync_state WHERE key = 'applying'")
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT INTO sync_state (key, value) VALUES ('last_pulled_rev', ?)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )
            .bind(page.next_since.to_string())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(())
        })
    }
}

async fn apply_notebook(db: &mut SqliteConnection, row: &NotebookRow) -> Result<()> {
    if row.is_default && row.deleted_at.is_none() {
        adopt_inbox(db, &row.id).await?;
    }
    let known = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM notebooks WHERE id = ?")
        .bind(&row.id)
        .fetch_one(&mut *db)
        .await?
        > 0;
    if !known {
        sqlx::query(
            "INSERT INTO notebooks
                 (id, name, position, color, is_default, created_at, updated_at, deleted_at, rev)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&row.id)
        .bind(&row.name)
        .bind(&row.position)
        .bind(&row.color)
        .bind(row.is_default)
        .bind(&row.created_at)
        .bind(&row.updated_at)
        .bind(&row.deleted_at)
        .bind(row.rev)
        .execute(&mut *db)
        .await?;
        return Ok(());
    }
    let pending = Pending::of(db, "notebook", &row.id).await?;
    // `CASE` keeps the local value where a change is waiting.
    sqlx::query(
        "UPDATE notebooks SET
             name = CASE WHEN ? THEN name ELSE ? END,
             position = CASE WHEN ? THEN position ELSE ? END,
             color = CASE WHEN ? THEN color ELSE ? END,
             deleted_at = CASE WHEN ? THEN deleted_at ELSE ? END,
             purged = CASE WHEN ? OR ? IS NOT NULL THEN purged ELSE 0 END,
             updated_at = CASE WHEN ? THEN updated_at ELSE ? END,
             is_default = ?,
             created_at = ?,
             rev = ?
         WHERE id = ?",
    )
    .bind(pending.name)
    .bind(&row.name)
    .bind(pending.position)
    .bind(&row.position)
    .bind(pending.color)
    .bind(&row.color)
    .bind(pending.lifecycle)
    .bind(&row.deleted_at)
    .bind(pending.lifecycle)
    .bind(&row.deleted_at)
    .bind(pending.any)
    .bind(&row.updated_at)
    .bind(row.is_default)
    .bind(&row.created_at)
    .bind(row.rev)
    .bind(&row.id)
    .execute(&mut *db)
    .await?;
    Ok(())
}

/// A device that has never synced has an Inbox of its own, waiting to be sent.
/// When the server already has one, the server's is the Inbox: the notes of
/// the local one move into it and the local one goes.
async fn adopt_inbox(db: &mut SqliteConnection, server_id: &str) -> Result<()> {
    let Some(local): Option<String> = sqlx::query_scalar(
        "SELECT id FROM notebooks
         WHERE is_default = 1 AND id <> ? AND rev IS NULL",
    )
    .bind(server_id)
    .fetch_optional(&mut *db)
    .await?
    else {
        return Ok(());
    };
    let placeholder = placeholder_notebook(db, server_id).await?;
    sqlx::query("UPDATE notes SET notebook_id = ? WHERE notebook_id = ?")
        .bind(placeholder)
        .bind(&local)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM outbox WHERE entity = 'notebook' AND entity_id = ?")
        .bind(&local)
        .execute(&mut *db)
        .await?;
    sqlx::query("DELETE FROM notebooks WHERE id = ?")
        .bind(&local)
        .execute(&mut *db)
        .await?;
    Ok(())
}

/// A stand-in for a notebook the server has not told us about yet, so that a
/// note can be stored before it. The real row takes its place when it arrives.
async fn placeholder_notebook(db: &mut SqliteConnection, id: &str) -> Result<String> {
    let known = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM notebooks WHERE id = ?")
        .bind(id)
        .fetch_one(&mut *db)
        .await?
        > 0;
    if !known {
        let position = Position::between(None, None)
            .expect("open bounds always have room")
            .to_string();
        sqlx::query(
            "INSERT INTO notebooks (id, name, position, is_default, created_at, updated_at, rev)
             VALUES (?, ?, ?, 0, '', '', 0)",
        )
        .bind(id)
        .bind(text::PENDING_NOTEBOOK)
        .bind(position)
        .execute(&mut *db)
        .await?;
    }
    Ok(id.to_owned())
}

async fn apply_note(db: &mut SqliteConnection, row: &NoteRow) -> Result<()> {
    placeholder_notebook(db, &row.notebook_id).await?;
    let known = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM notes WHERE id = ?")
        .bind(&row.id)
        .fetch_one(&mut *db)
        .await?
        > 0;
    if !known {
        sqlx::query(
            "INSERT INTO notes
                 (id, notebook_id, title, body, position, pinned,
                  created_at, updated_at, deleted_at, rev, origin)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&row.id)
        .bind(&row.notebook_id)
        .bind(&row.title)
        .bind(&row.body)
        .bind(&row.position)
        .bind(row.pinned)
        .bind(&row.created_at)
        .bind(&row.updated_at)
        .bind(&row.deleted_at)
        .bind(row.rev)
        .bind(&row.origin)
        .execute(&mut *db)
        .await?;
        return Ok(());
    }
    let pending = Pending::of(db, "note", &row.id).await?;
    sqlx::query(
        "UPDATE notes SET
             title = CASE WHEN ?1 THEN title ELSE ?2 END,
             body = CASE WHEN ?1 THEN body ELSE ?3 END,
             notebook_id = CASE WHEN ?4 THEN notebook_id ELSE ?5 END,
             position = CASE WHEN ?4 THEN position ELSE ?6 END,
             pinned = CASE WHEN ?7 THEN pinned ELSE ?8 END,
             deleted_at = CASE WHEN ?9 THEN deleted_at ELSE ?10 END,
             purged = CASE WHEN ?9 OR ?10 IS NOT NULL THEN purged ELSE 0 END,
             updated_at = CASE WHEN ?11 THEN updated_at ELSE ?12 END,
             rev = ?13,
             origin = ?15
         WHERE id = ?14",
    )
    .bind(pending.content)
    .bind(&row.title)
    .bind(&row.body)
    .bind(pending.placement)
    .bind(&row.notebook_id)
    .bind(&row.position)
    .bind(pending.flags)
    .bind(row.pinned)
    .bind(pending.lifecycle)
    .bind(&row.deleted_at)
    .bind(pending.any)
    .bind(&row.updated_at)
    .bind(row.rev)
    .bind(&row.id)
    // Only the server decides it.
    .bind(&row.origin)
    .execute(&mut *db)
    .await?;
    Ok(())
}
