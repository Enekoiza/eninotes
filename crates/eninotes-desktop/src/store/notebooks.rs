use eninotes_core::{notebook::Notebook, position::Position};
use sqlx::{Row, sqlite::SqliteRow};
use uuid::Uuid;

use super::{Result, Store, parse_id, parse_position};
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

fn notebook(row: &SqliteRow) -> Result<Notebook> {
    Ok(Notebook {
        id: parse_id(row.try_get("id")?)?,
        name: row.try_get("name")?,
        position: parse_position(row.try_get("position")?)?,
        color: row.try_get("color")?,
        is_default: row.try_get("is_default")?,
    })
}
