//! Soft delete, restore and purge (SRS 4.5).

use eninotes_core::{note::Note, notebook::Notebook};
use jiff::SignedDuration;
use sqlx::{Row, SqliteConnection};
use uuid::Uuid;

use super::{Error, Result, Store, notebooks::notebook, notes::note, timestamp_text};

const RETENTION: SignedDuration = SignedDuration::from_hours(30 * 24);

#[derive(Debug, Default)]
pub struct Trash {
    /// Newest deletion first.
    pub notebooks: Vec<TrashedNotebook>,
    /// Notes deleted on their own, newest first.
    pub notes: Vec<TrashedNote>,
}

#[derive(Debug)]
pub struct TrashedNotebook {
    pub notebook: Notebook,
    pub deleted_at: String,
    /// The notes that come back with it.
    pub note_count: usize,
}

#[derive(Debug)]
pub struct TrashedNote {
    pub note: Note,
    pub deleted_at: String,
}

impl Store {
    pub fn delete_note(&self, id: Uuid) -> Result<()> {
        let now = self.now();
        self.run(async {
            let done =
                sqlx::query("UPDATE notes SET deleted_at = ? WHERE id = ? AND deleted_at IS NULL")
                    .bind(&now)
                    .bind(id.to_string())
                    .execute(&self.pool)
                    .await?;
            if done.rows_affected() == 0 {
                return Err(Error::NotFound);
            }
            Ok(())
        })
    }

    pub fn trash(&self) -> Result<Trash> {
        self.run(async {
            let notebooks = sqlx::query(
                "SELECT b.id, b.name, b.position, b.color, b.is_default, b.deleted_at,
                        (SELECT COUNT(*) FROM notes n
                         WHERE n.notebook_id = b.id AND n.deleted_at = b.deleted_at) AS note_count
                 FROM notebooks b
                 WHERE b.deleted_at IS NOT NULL AND b.purged = 0
                 ORDER BY b.deleted_at DESC, b.id",
            )
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(|row| {
                Ok(TrashedNotebook {
                    notebook: notebook(row)?,
                    deleted_at: row.try_get("deleted_at")?,
                    note_count: row.try_get::<i64, _>("note_count")? as usize,
                })
            })
            .collect::<Result<_>>()?;
            let notes = sqlx::query(
                "SELECT n.id, n.notebook_id, n.position, n.title, n.body, n.pinned, n.origin,
                        n.updated_at, n.deleted_at
                 FROM notes n JOIN notebooks b ON b.id = n.notebook_id
                 WHERE n.deleted_at IS NOT NULL AND n.purged = 0
                   AND (b.deleted_at IS NULL OR b.deleted_at <> n.deleted_at)
                 ORDER BY n.deleted_at DESC, n.id",
            )
            .fetch_all(&self.pool)
            .await?
            .iter()
            .map(|row| {
                Ok(TrashedNote {
                    note: note(row)?,
                    deleted_at: row.try_get("deleted_at")?,
                })
            })
            .collect::<Result<_>>()?;
            Ok(Trash { notebooks, notes })
        })
    }

    /// Restores a note, and its notebook if that is in the trash too.
    pub fn restore_note(&self, id: Uuid) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            let notebook: String = sqlx::query_scalar(
                "UPDATE notes SET deleted_at = NULL, purged = 0
                 WHERE id = ? AND deleted_at IS NOT NULL RETURNING notebook_id",
            )
            .bind(id.to_string())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound)?;
            sqlx::query("UPDATE notebooks SET deleted_at = NULL, purged = 0 WHERE id = ?")
                .bind(notebook)
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok(())
        })
    }

    /// Restores a notebook with the notes that were deleted with it.
    pub fn restore_notebook(&self, id: Uuid) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            let deleted_at: String = sqlx::query_scalar(
                "SELECT deleted_at FROM notebooks WHERE id = ? AND deleted_at IS NOT NULL",
            )
            .bind(id.to_string())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound)?;
            sqlx::query(
                "UPDATE notes SET deleted_at = NULL, purged = 0
                 WHERE notebook_id = ? AND deleted_at = ?",
            )
            .bind(id.to_string())
            .bind(deleted_at)
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE notebooks SET deleted_at = NULL, purged = 0 WHERE id = ?")
                .bind(id.to_string())
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok(())
        })
    }

    /// Removes for good what has been in the trash for 30 days (FR-TR-03).
    pub fn purge_expired(&self) -> Result<()> {
        let cutoff = timestamp_text((self.clock)() - RETENTION);
        self.purge(cutoff)
    }

    pub fn empty_trash(&self) -> Result<()> {
        // Every deletion time sorts before "~".
        self.purge("~".to_owned())
    }

    /// Removes what was moved to the trash at `cutoff` or earlier. What the
    /// server has yet to hear about is only hidden, see [`sweep`].
    fn purge(&self, cutoff: String) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            for table in [
                "UPDATE notes SET purged = 1 WHERE deleted_at <= ?",
                "UPDATE notebooks SET purged = 1 WHERE deleted_at <= ?",
            ] {
                sqlx::query(table).bind(&cutoff).execute(&mut *tx).await?;
            }
            sweep(&mut tx).await?;
            tx.commit().await?;
            Ok(())
        })
    }
}

/// Hard-deletes the purged rows that have nothing left to send. A change still
/// queued is kept only for a row the server has, or may have, received. A
/// notebook stays while it holds any note, and a row brought back from the
/// trash is never removed.
pub(crate) async fn sweep(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query(
        "DELETE FROM notes WHERE purged = 1 AND deleted_at IS NOT NULL AND NOT EXISTS (
             SELECT 1 FROM outbox o WHERE o.entity = 'note' AND o.entity_id = notes.id
                 AND (notes.rev IS NOT NULL OR o.change_id IS NOT NULL))",
    )
    .execute(&mut *db)
    .await?;
    sqlx::query(
        "DELETE FROM notebooks WHERE purged = 1 AND deleted_at IS NOT NULL AND NOT EXISTS (
             SELECT 1 FROM outbox o WHERE o.entity = 'notebook' AND o.entity_id = notebooks.id
                 AND (notebooks.rev IS NOT NULL OR o.change_id IS NOT NULL))
         AND NOT EXISTS (SELECT 1 FROM notes n WHERE n.notebook_id = notebooks.id)",
    )
    .execute(&mut *db)
    .await?;
    Ok(())
}
