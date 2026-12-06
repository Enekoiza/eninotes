//! What this device remembers about its sync (SRS 4.2): the device id, the
//! server address and how far it has pulled.

use uuid::Uuid;

use super::{Result, Store};

impl Store {
    pub fn sync_value(&self, key: &str) -> Result<Option<String>> {
        self.run(async {
            let value = sqlx::query_scalar("SELECT value FROM sync_state WHERE key = ?")
                .bind(key)
                .fetch_optional(&self.pool)
                .await?;
            Ok(value)
        })
    }

    pub fn set_sync_value(&self, key: &str, value: &str) -> Result<()> {
        self.run(async {
            sqlx::query(
                "INSERT INTO sync_state (key, value) VALUES (?, ?)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            )
            .bind(key)
            .bind(value)
            .execute(&self.pool)
            .await?;
            Ok(())
        })
    }

    pub fn clear_sync_value(&self, key: &str) -> Result<()> {
        self.run(async {
            sqlx::query("DELETE FROM sync_state WHERE key = ?")
                .bind(key)
                .execute(&self.pool)
                .await?;
            Ok(())
        })
    }

    /// The revision the server gave a note, or `None` while it has none.
    pub fn note_rev(&self, id: Uuid) -> Result<Option<i64>> {
        self.run(async {
            let rev = sqlx::query_scalar("SELECT rev FROM notes WHERE id = ?")
                .bind(id.to_string())
                .fetch_optional(&self.pool)
                .await?
                .ok_or(super::Error::NotFound)?;
            Ok(rev)
        })
    }
}

impl Store {
    /// After a full resync: forgets the rows the server did not send again,
    /// unless they hold changes that were never sent. The server purged them.
    pub fn drop_unseen(
        &self,
        notebooks: &std::collections::HashSet<String>,
        notes: &std::collections::HashSet<String>,
    ) -> Result<()> {
        self.run(async {
            let mut tx = self.pool.begin().await?;
            sqlx::query("CREATE TEMP TABLE IF NOT EXISTS seen (entity TEXT, id TEXT)")
                .execute(&mut *tx)
                .await?;
            sqlx::query("DELETE FROM seen").execute(&mut *tx).await?;
            for (entity, ids) in [("notebook", notebooks), ("note", notes)] {
                for id in ids {
                    sqlx::query("INSERT INTO seen (entity, id) VALUES (?, ?)")
                        .bind(entity)
                        .bind(id)
                        .execute(&mut *tx)
                        .await?;
                }
            }
            sqlx::query(
                "DELETE FROM notes WHERE rev IS NOT NULL
                   AND id NOT IN (SELECT id FROM seen WHERE entity = 'note')
                   AND id NOT IN (SELECT entity_id FROM outbox WHERE entity = 'note')",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM notebooks WHERE rev IS NOT NULL
                   AND id NOT IN (SELECT id FROM seen WHERE entity = 'notebook')
                   AND id NOT IN (SELECT entity_id FROM outbox WHERE entity = 'notebook')",
            )
            .execute(&mut *tx)
            .await?;
            sqlx::query("DROP TABLE seen").execute(&mut *tx).await?;
            tx.commit().await?;
            Ok(())
        })
    }
}
