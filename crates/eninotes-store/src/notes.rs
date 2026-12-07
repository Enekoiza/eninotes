use eninotes_core::{
    board::Board,
    note::{BodySize, Note, body_size, validate_title},
    position::Position,
};
use sqlx::{Row, SqliteConnection, sqlite::SqliteRow};
use uuid::Uuid;

use super::{Error, Result, Store, parse_id, parse_position};
use crate::text;

/// Which revision a text being saved started from.
enum Seen {
    /// The one the note has now.
    Current,
    /// The one the editor reports, if it knows.
    Rev(Option<i64>),
}

impl Store {
    /// The notes of a notebook that are not in the trash, in board order.
    pub fn notes(&self, notebook: Uuid) -> Result<Vec<Note>> {
        self.run(async {
            let rows = sqlx::query(
                "SELECT id, notebook_id, position, title, body, pinned, origin, updated_at FROM notes
                 WHERE notebook_id = ? AND deleted_at IS NULL
                 ORDER BY pinned DESC, position, id",
            )
            .bind(notebook.to_string())
            .fetch_all(&self.pool)
            .await?;
            rows.iter().map(note).collect()
        })
    }

    /// An empty note at the top of the notebook (FR-NT-01).
    pub fn create_note(&self, notebook: Uuid) -> Result<Note> {
        self.create_note_with(notebook, "", "")
    }

    /// A note at the top of the notebook, written in one go (FR-NT-01).
    pub fn create_note_with(&self, notebook: Uuid, title: &str, body: &str) -> Result<Note> {
        check_text(title, body)?;
        let now = self.now();
        self.run(async {
            let mut tx = self.write_tx().await?;
            require_notebook(&mut tx, notebook).await?;
            let note = insert_on_top(&mut tx, notebook, title, body, &now).await?;
            tx.commit().await?;
            Ok(note)
        })
    }

    /// Notes at the top of a notebook, each above the one before, in one
    /// transaction: if one cannot be added, none is. Returns how many.
    pub fn create_notes(
        &self,
        notebook: Uuid,
        notes: impl IntoIterator<Item = (String, String)>,
    ) -> Result<usize> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            require_notebook(&mut tx, notebook).await?;
            let mut created = 0;
            for (title, body) in notes {
                check_text(&title, &body)?;
                insert_on_top(&mut tx, notebook, &title, &body, &self.now()).await?;
                created += 1;
            }
            tx.commit().await?;
            Ok(created)
        })
    }

    /// Saves the text of a note and returns its new modification time.
    pub fn update_note(&self, id: Uuid, title: &str, body: &str) -> Result<String> {
        self.save_text(id, title, body, Seen::Current)
    }

    /// Saves the text of a note that was written from revision `seen_rev` of
    /// it. If a pull moved the note on since, the change is sent from the
    /// revision the text started from, so that the server merges it instead of
    /// taking it for an edit of the newer text. `None` means the editor cannot
    /// tell which revision its text came from, so a note already on the server
    /// is sent from revision 0: a remote edit it never saw becomes a conflict
    /// copy, while edits this device wrote itself still apply.
    pub fn update_note_from(
        &self,
        id: Uuid,
        title: &str,
        body: &str,
        seen_rev: Option<i64>,
    ) -> Result<String> {
        self.save_text(id, title, body, Seen::Rev(seen_rev))
    }

    fn save_text(&self, id: Uuid, title: &str, body: &str, seen: Seen) -> Result<String> {
        check_text(title, body)?;
        let now = self.now();
        self.run(async {
            let mut tx = self.write_tx().await?;
            let rev: Option<i64> =
                sqlx::query_scalar("SELECT rev FROM notes WHERE id = ? AND deleted_at IS NULL")
                    .bind(id.to_string())
                    .fetch_optional(&mut *tx)
                    .await?
                    .ok_or(Error::NotFound)?;
            sqlx::query(
                "UPDATE notes SET title = ?, body = ?, updated_at = ?
                 WHERE id = ? AND deleted_at IS NULL",
            )
            .bind(title)
            .bind(body)
            .bind(&now)
            .bind(id.to_string())
            .execute(&mut *tx)
            .await?;
            let base = match seen {
                Seen::Rev(Some(seen)) if rev != Some(seen) => Some(seen),
                Seen::Rev(None) if rev.is_some() => Some(0),
                _ => None,
            };
            if let Some(base) = base {
                sqlx::query(
                    "UPDATE outbox SET base_rev = MIN(COALESCE(base_rev, ?1), ?1)
                     WHERE entity = 'note' AND entity_id = ?2
                       AND json_extract(fields, '$.create') IS NULL",
                )
                .bind(base)
                .bind(id.to_string())
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            Ok(now.clone())
        })
    }

    /// Puts a note at the top of another notebook (FR-NT-06).
    pub fn move_note_to_notebook(&self, id: Uuid, notebook: Uuid) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            require_notebook(&mut tx, notebook).await?;
            let (from, pinned): (String, bool) = sqlx::query_as(
                "SELECT notebook_id, pinned FROM notes WHERE id = ? AND deleted_at IS NULL",
            )
            .bind(id.to_string())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound)?;
            if parse_id(&from)? != notebook {
                let position = top_position(&mut tx, notebook, pinned).await?;
                sqlx::query("UPDATE notes SET notebook_id = ?, position = ? WHERE id = ?")
                    .bind(notebook.to_string())
                    .bind(position.to_string())
                    .bind(id.to_string())
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
            }
            Ok(())
        })
    }

    /// Pins or unpins a note, which goes to the top of its new group.
    pub fn set_pinned(&self, id: Uuid, pinned: bool) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            let original = find(&mut tx, id).await?;
            if original.pinned != pinned {
                let position = top_position(&mut tx, original.notebook_id, pinned).await?;
                sqlx::query("UPDATE notes SET pinned = ?, position = ? WHERE id = ?")
                    .bind(pinned)
                    .bind(position.to_string())
                    .bind(id.to_string())
                    .execute(&mut *tx)
                    .await?;
                tx.commit().await?;
            }
            Ok(())
        })
    }

    /// A copy placed right after the original (FR-NT-08).
    pub fn duplicate_note(&self, id: Uuid) -> Result<Uuid> {
        let copy = Uuid::now_v7();
        let now = self.now();
        self.run(async {
            let mut tx = self.write_tx().await?;
            let original = find(&mut tx, id).await?;
            let next: Option<String> = sqlx::query_scalar(
                "SELECT position FROM notes
                 WHERE notebook_id = ? AND pinned = ? AND position > ? AND deleted_at IS NULL
                 ORDER BY position LIMIT 1",
            )
            .bind(original.notebook_id.to_string())
            .bind(original.pinned)
            .bind(original.position.to_string())
            .fetch_optional(&mut *tx)
            .await?;
            let next = next.as_deref().map(parse_position).transpose()?;
            let position = Position::between(Some(&original.position), next.as_ref())
                .expect("the next key is strictly greater");
            sqlx::query(
                "INSERT INTO notes
                     (id, notebook_id, title, body, position, pinned, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(copy.to_string())
            .bind(original.notebook_id.to_string())
            .bind(text::copy_title(&original.title))
            .bind(&original.body)
            .bind(position.to_string())
            .bind(original.pinned)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(copy)
        })
    }

    /// Puts notes back at the given positions.
    pub fn set_positions(&self, positions: &[(Uuid, Position)]) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            for (id, position) in positions {
                sqlx::query("UPDATE notes SET position = ? WHERE id = ?")
                    .bind(position.to_string())
                    .bind(id.to_string())
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            Ok(())
        })
    }

    /// Writes the positions of the notes a move changed, and nothing else.
    /// The modification time is the text's, so a move leaves it alone.
    pub fn save_positions(&self, board: &Board, changed: &[Uuid]) -> Result<()> {
        let positions: Vec<_> = board
            .notes()
            .iter()
            .filter(|n| changed.contains(&n.id))
            .map(|n| (n.id, n.position.clone()))
            .collect();
        self.set_positions(&positions)
    }
}

/// Whether a title and a body are within their limits.
fn check_text(title: &str, body: &str) -> Result<()> {
    validate_title(title).map_err(|_| Error::TitleTooLong)?;
    if body_size(body) == BodySize::TooLarge {
        return Err(Error::BodyTooLarge);
    }
    Ok(())
}

/// Writes a new, unpinned note above the others of its notebook.
async fn insert_on_top(
    db: &mut SqliteConnection,
    notebook: Uuid,
    title: &str,
    body: &str,
    now: &str,
) -> Result<Note> {
    let id = Uuid::now_v7();
    let position = top_position(db, notebook, false).await?;
    sqlx::query(
        "INSERT INTO notes
             (id, notebook_id, title, body, position, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(id.to_string())
    .bind(notebook.to_string())
    .bind(title)
    .bind(body)
    .bind(position.to_string())
    .bind(now)
    .bind(now)
    .execute(db)
    .await?;
    Ok(Note {
        id,
        notebook_id: notebook,
        position,
        title: title.to_owned(),
        body: body.to_owned(),
        pinned: false,
        from_mcp: false,
        updated_at: now.to_owned(),
    })
}

async fn find(db: &mut SqliteConnection, id: Uuid) -> Result<Note> {
    let row = sqlx::query(
        "SELECT id, notebook_id, position, title, body, pinned, origin, updated_at FROM notes
         WHERE id = ? AND deleted_at IS NULL",
    )
    .bind(id.to_string())
    .fetch_optional(db)
    .await?
    .ok_or(Error::NotFound)?;
    note(&row)
}

pub(super) async fn require_notebook(db: &mut SqliteConnection, notebook: Uuid) -> Result<()> {
    sqlx::query("SELECT 1 FROM notebooks WHERE id = ? AND deleted_at IS NULL")
        .bind(notebook.to_string())
        .fetch_optional(db)
        .await?
        .ok_or(Error::NotFound)?;
    Ok(())
}

/// The key that puts a note first among the pinned or unpinned notes.
pub(super) async fn top_position(
    db: &mut SqliteConnection,
    notebook: Uuid,
    pinned: bool,
) -> Result<Position> {
    let first: Option<String> = sqlx::query_scalar(
        "SELECT position FROM notes
         WHERE notebook_id = ? AND pinned = ? AND deleted_at IS NULL
         ORDER BY position LIMIT 1",
    )
    .bind(notebook.to_string())
    .bind(pinned)
    .fetch_optional(db)
    .await?;
    let first = first.as_deref().map(parse_position).transpose()?;
    Ok(Position::between(None, first.as_ref()).expect("an open lower bound always has room"))
}

pub(super) fn note(row: &SqliteRow) -> Result<Note> {
    Ok(Note {
        id: parse_id(row.try_get("id")?)?,
        notebook_id: parse_id(row.try_get("notebook_id")?)?,
        position: parse_position(row.try_get("position")?)?,
        title: row.try_get("title")?,
        body: row.try_get("body")?,
        pinned: row.try_get("pinned")?,
        from_mcp: row.try_get::<String, _>("origin")? == "mcp",
        updated_at: row.try_get("updated_at")?,
    })
}
