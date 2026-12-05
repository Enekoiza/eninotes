use std::collections::HashMap;

use eninotes_core::{
    notebook::{Notebook, validate_name},
    position::Position,
};
use sqlx::{Row, sqlite::SqliteRow};
use uuid::Uuid;

use super::{Error, Result, Store, parse_id, parse_position};
use crate::strings;

impl Store {
    /// The notebooks that are not in the trash, in sidebar order.
    pub fn notebooks(&self) -> Result<Vec<Notebook>> {
        self.run(async {
            let rows = sqlx::query(
                "SELECT id, name, position, color, is_default FROM notebooks
                 WHERE deleted_at IS NULL ORDER BY position, id",
            )
            .fetch_all(&self.pool)
            .await?;
            rows.iter().map(notebook).collect()
        })
    }

    /// A new notebook at the bottom of the sidebar.
    pub fn create_notebook(&self, name: &str) -> Result<Notebook> {
        let name = validate_name(name).map_err(|_| Error::InvalidName)?;
        let id = Uuid::now_v7();
        let last = self.notebooks()?.pop().map(|n| n.position);
        let position =
            Position::between(last.as_ref(), None).expect("an open upper bound always has room");
        let now = self.now();
        self.run(async {
            sqlx::query(
                "INSERT INTO notebooks (id, name, position, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?)",
            )
            .bind(id.to_string())
            .bind(name)
            .bind(position.to_string())
            .bind(&now)
            .bind(&now)
            .execute(&self.pool)
            .await?;
            Ok(Notebook {
                id,
                position: position.clone(),
                name: name.to_owned(),
                color: None,
                is_default: false,
            })
        })
    }

    pub fn rename_notebook(&self, id: Uuid, name: &str) -> Result<()> {
        let name = validate_name(name).map_err(|_| Error::InvalidName)?;
        let now = self.now();
        self.run(async {
            let done = sqlx::query(
                "UPDATE notebooks SET name = ?, updated_at = ?
                 WHERE id = ? AND deleted_at IS NULL",
            )
            .bind(name)
            .bind(&now)
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
            changed_one(done.rows_affected())
        })
    }

    pub fn set_notebook_color(&self, id: Uuid, color: Option<&str>) -> Result<()> {
        let now = self.now();
        self.run(async {
            let done = sqlx::query(
                "UPDATE notebooks SET color = ?, updated_at = ?
                 WHERE id = ? AND deleted_at IS NULL",
            )
            .bind(color)
            .bind(&now)
            .bind(id.to_string())
            .execute(&self.pool)
            .await?;
            changed_one(done.rows_affected())
        })
    }

    /// Moves a notebook into the gap before the one currently at `gap`.
    pub fn move_notebook(&self, id: Uuid, gap: usize) -> Result<()> {
        let mut notebooks = self.notebooks()?;
        let from = notebooks
            .iter()
            .position(|n| n.id == id)
            .ok_or(Error::NotFound)?;
        let gap = gap.min(notebooks.len());
        let to = if gap > from { gap - 1 } else { gap };
        if to == from {
            return Ok(());
        }
        let moved = notebooks.remove(from);
        notebooks.insert(to, moved);

        let before = to.checked_sub(1).map(|i| &notebooks[i].position);
        let after = notebooks.get(to + 1).map(|n| &n.position);
        let keys: Vec<(Uuid, Position)> = match Position::between(before, after) {
            Ok(key) => vec![(id, key)],
            // Neighbours share a key (possible once synced): re-key them all.
            Err(_) => {
                let mut last = None;
                notebooks
                    .iter()
                    .map(|n| {
                        let key = Position::between(last.as_ref(), None)
                            .expect("an open upper bound always has room");
                        last = Some(key.clone());
                        (n.id, key)
                    })
                    .collect()
            }
        };
        let now = self.now();
        self.run(async {
            let mut tx = self.pool.begin().await?;
            for (id, key) in &keys {
                sqlx::query("UPDATE notebooks SET position = ?, updated_at = ? WHERE id = ?")
                    .bind(key.to_string())
                    .bind(&now)
                    .bind(id.to_string())
                    .execute(&mut *tx)
                    .await?;
            }
            tx.commit().await?;
            Ok(())
        })
    }

    /// Sends a notebook and its notes to the trash (FR-NB-03).
    /// The notebook and the notes deleted with it share one `deleted_at`,
    /// which is how they are restored together.
    pub fn delete_notebook(&self, id: Uuid) -> Result<()> {
        let now = self.now();
        self.run(async {
            let mut tx = self.pool.begin().await?;
            let is_default: bool = sqlx::query_scalar(
                "SELECT is_default FROM notebooks WHERE id = ? AND deleted_at IS NULL",
            )
            .bind(id.to_string())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(Error::NotFound)?;
            if is_default {
                return Err(Error::InboxIsPermanent);
            }
            sqlx::query("UPDATE notebooks SET deleted_at = ? WHERE id = ?")
                .bind(&now)
                .bind(id.to_string())
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "UPDATE notes SET deleted_at = ? WHERE notebook_id = ? AND deleted_at IS NULL",
            )
            .bind(&now)
            .bind(id.to_string())
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            Ok(())
        })
    }

    /// How many notes each notebook holds; empty notebooks are absent.
    pub fn note_counts(&self) -> Result<HashMap<Uuid, usize>> {
        self.run(async {
            let rows: Vec<(String, i64)> = sqlx::query_as(
                "SELECT notebook_id, COUNT(*) FROM notes
                 WHERE deleted_at IS NULL GROUP BY notebook_id",
            )
            .fetch_all(&self.pool)
            .await?;
            rows.iter()
                .map(|(id, count)| Ok((parse_id(id)?, *count as usize)))
                .collect()
        })
    }

    /// The app always has the default notebook (FR-NB-05).
    pub(super) fn ensure_inbox(&self) -> Result<()> {
        let id = Uuid::now_v7().to_string();
        let position = Position::between(None, None)
            .expect("open bounds always have room")
            .to_string();
        let now = self.now();
        self.run(async {
            sqlx::query(
                "INSERT INTO notebooks (id, name, position, is_default, created_at, updated_at)
                 SELECT ?, ?, ?, 1, ?, ?
                 WHERE NOT EXISTS (SELECT 1 FROM notebooks WHERE is_default = 1)",
            )
            .bind(id)
            .bind(strings::INBOX)
            .bind(position)
            .bind(&now)
            .bind(&now)
            .execute(&self.pool)
            .await?;
            Ok(())
        })
    }
}

fn changed_one(rows: u64) -> Result<()> {
    if rows == 0 {
        Err(Error::NotFound)
    } else {
        Ok(())
    }
}

pub(super) fn notebook(row: &SqliteRow) -> Result<Notebook> {
    Ok(Notebook {
        id: parse_id(row.try_get("id")?)?,
        name: row.try_get("name")?,
        position: parse_position(row.try_get("position")?)?,
        color: row.try_get("color")?,
        is_default: row.try_get("is_default")?,
    })
}
