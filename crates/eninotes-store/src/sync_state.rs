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

    /// Puts sync values back as they were, all at once.
    pub fn restore_sync_values(&self, values: &[(&str, Option<String>)]) -> Result<()> {
        self.run(async {
            let mut tx = self.write_tx().await?;
            for (key, value) in values {
                match value {
                    Some(value) => {
                        sqlx::query(
                            "INSERT INTO sync_state (key, value) VALUES (?, ?)
                             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                        )
                        .bind(key)
                        .bind(value)
                        .execute(&mut *tx)
                        .await?;
                    }
                    None => {
                        sqlx::query("DELETE FROM sync_state WHERE key = ?")
                            .bind(key)
                            .execute(&mut *tx)
                            .await?;
                    }
                }
            }
            tx.commit().await?;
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

    /// The revision the local text of a note comes from: while a text change
    /// or a create waits to be sent, the revision it is sent from; otherwise
    /// the one the server gave.
    pub fn note_seen_rev(&self, id: Uuid) -> Result<Option<i64>> {
        self.run(async {
            let rev = sqlx::query_scalar(
                "SELECT CASE WHEN o.entity_id IS NOT NULL THEN o.base_rev ELSE n.rev END
                 FROM notes n
                 LEFT JOIN outbox o ON o.entity = 'note' AND o.entity_id = n.id
                   AND (json_extract(o.fields, '$.content') IS NOT NULL
                        OR json_extract(o.fields, '$.create') IS NOT NULL)
                 WHERE n.id = ?",
            )
            .bind(id.to_string())
            .fetch_optional(&self.pool)
            .await?
            .ok_or(super::Error::NotFound)?;
            Ok(rev)
        })
    }
}

/// Notes the server did not send in a resync and that still have a revision.
macro_rules! unseen_notes {
    () => {
        "rev IS NOT NULL AND id NOT IN (SELECT id FROM seen WHERE entity = 'note')"
    };
}

/// Notebooks the server did not send in a resync that still matter: they have
/// changes of their own, or hold a note that is not on the server.
macro_rules! unseen_notebooks {
    () => {
        "rev IS NOT NULL
         AND id NOT IN (SELECT id FROM seen WHERE entity = 'notebook')
         AND (id IN (SELECT entity_id FROM outbox WHERE entity = 'notebook')
              OR id IN (SELECT notebook_id FROM notes WHERE rev IS NULL)
              OR id IN (SELECT notebook_id FROM notes
                        WHERE id IN (SELECT entity_id FROM outbox WHERE entity = 'note')))"
    };
}

impl Store {
    /// Marks a full resync as started, so that one cut short by an error or a
    /// closed window starts again from the beginning instead of resuming
    /// halfway, which would take the rows already seen for purged ones.
    pub fn begin_resync(&self) -> Result<()> {
        self.set_sync_value("resync_in_progress", "1")
    }

    /// Whether a full resync was started and has not finished.
    pub fn resync_pending(&self) -> Result<bool> {
        Ok(self.sync_value("resync_in_progress")?.is_some())
    }

    /// After a full resync: forgets the rows the server did not send again,
    /// unless they hold changes that were never sent. The server purged
    /// those, so what is left of them is sent again as new, with the notebook
    /// that holds it. A notebook only known from its notes is sent with the
    /// time it is sent as its dates. Ends the resync. What was purged from the
    /// trash and the server no longer has is forgotten, not sent again.
    pub fn drop_unseen(
        &self,
        notebooks: &std::collections::HashSet<String>,
        notes: &std::collections::HashSet<String>,
    ) -> Result<()> {
        let now = self.now();
        self.run(async {
            let mut tx = self.write_tx().await?;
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
            // What is left of the unseen notes has changes to send: the server
            // no longer has the row, so they go as a new note.
            sqlx::query(concat!(
                "UPDATE outbox
                 SET fields = json_patch(fields, '{\"create\":1}'), base_rev = NULL,
                     change_id = NULL, edited_since_sent = 0
                 WHERE entity = 'note' AND entity_id IN (SELECT id FROM notes WHERE ",
                unseen_notes!(),
                ")"
            ))
            .execute(&mut *tx)
            .await?;
            sqlx::query(concat!(
                "UPDATE notes SET rev = NULL WHERE ",
                unseen_notes!()
            ))
            .execute(&mut *tx)
            .await?;
            // What was purged from the trash and the server no longer has goes
            // now, so that it keeps no notebook alive.
            crate::trash::sweep(&mut tx).await?;
            // A notebook only known from its notes has no dates yet: it is
            // sent with the time it is sent.
            sqlx::query(concat!(
                "UPDATE notebooks
                 SET created_at = CASE WHEN created_at = '' THEN ?1 ELSE created_at END,
                     updated_at = CASE WHEN updated_at = '' THEN ?1 ELSE updated_at END
                 WHERE (created_at = '' OR updated_at = '') AND ",
                unseen_notebooks!()
            ))
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            // A purged notebook that still matters goes again too: it has
            // changes of its own, or holds a note that is not on the server.
            sqlx::query(concat!(
                "INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
                 SELECT 'notebook', id, '{\"create\":1}', NULL, ?
                 FROM notebooks WHERE ",
                unseen_notebooks!(),
                " ON CONFLICT (entity, entity_id)
                 DO UPDATE SET fields = json_patch(fields, '{\"create\":1}'), base_rev = NULL,
                               change_id = NULL, edited_since_sent = 0"
            ))
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            sqlx::query(concat!(
                "UPDATE notebooks SET rev = NULL WHERE ",
                unseen_notebooks!()
            ))
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "DELETE FROM notebooks WHERE rev IS NOT NULL
                   AND id NOT IN (SELECT id FROM seen WHERE entity = 'notebook')
                   AND id NOT IN (SELECT entity_id FROM outbox WHERE entity = 'notebook')
                   AND id NOT IN (SELECT notebook_id FROM notes)",
            )
            .execute(&mut *tx)
            .await?;
            crate::trash::sweep(&mut tx).await?;
            sqlx::query("DROP TABLE seen").execute(&mut *tx).await?;
            sqlx::query("DELETE FROM sync_state WHERE key = 'resync_in_progress'")
                .execute(&mut *tx)
                .await?;
            tx.commit().await?;
            Ok(())
        })
    }
}

impl Store {
    /// Records which server and account this device is signing in to, and the
    /// device the server gave this sign-in, all in one go. When it
    /// is another account than before, what the old one's server knew means
    /// nothing to the new one: the pull position is forgotten and every row
    /// is queued as new. Returns whether that happened. Another address for
    /// the same account keeps everything. A notebook only known from its notes
    /// is sent with the time it is sent as its dates, or forgotten when it
    /// holds no note, or only notes purged from the trash. What was purged from
    /// the trash is forgotten rather than sent to the new account.
    pub fn begin_session(&self, server_url: &str, account: &str, device_id: &str) -> Result<bool> {
        let account = account.trim().to_lowercase();
        let now = self.now();
        self.run(async {
            let mut tx = self.write_tx().await?;
            let old: Option<String> =
                sqlx::query_scalar("SELECT value FROM sync_state WHERE key = 'account'")
                    .fetch_optional(&mut *tx)
                    .await?;
            let reset = old.is_some_and(|old| old != account);
            if reset {
                sqlx::query(
                    "DELETE FROM sync_state WHERE key IN ('last_pulled_rev', 'resync_in_progress')",
                )
                .execute(&mut *tx)
                .await?;
                sqlx::query("UPDATE notebooks SET rev = NULL")
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("UPDATE notes SET rev = NULL")
                    .execute(&mut *tx)
                    .await?;
                // A notebook only known from its notes: forgotten when it holds
                // none any more, counting none that was purged from the trash
                // (those are swept below), otherwise sent with the time it is
                // sent.
                sqlx::query(
                    "DELETE FROM notebooks
                     WHERE created_at = ''
                       AND NOT EXISTS (SELECT 1 FROM notes
                                       WHERE notebook_id = notebooks.id AND purged = 0)
                       AND id NOT IN (SELECT entity_id FROM outbox WHERE entity = 'notebook')",
                )
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "UPDATE notebooks
                     SET created_at = CASE WHEN created_at = '' THEN ?1 ELSE created_at END,
                         updated_at = CASE WHEN updated_at = '' THEN ?1 ELSE updated_at END
                     WHERE created_at = '' OR updated_at = ''",
                )
                .bind(&now)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
                     SELECT 'notebook', id, '{\"create\":1}', NULL, ? FROM notebooks WHERE true
                     ON CONFLICT (entity, entity_id)
                     DO UPDATE SET fields = json_patch(fields, '{\"create\":1}'), base_rev = NULL,
                                   change_id = NULL, edited_since_sent = 0",
                )
                .bind(&now)
                .execute(&mut *tx)
                .await?;
                sqlx::query(
                    "INSERT INTO outbox (entity, entity_id, fields, base_rev, queued_at)
                     SELECT 'note', id, '{\"create\":1}', NULL, ? FROM notes WHERE true
                     ON CONFLICT (entity, entity_id)
                     DO UPDATE SET fields = json_patch(fields, '{\"create\":1}'), base_rev = NULL,
                                   change_id = NULL, edited_since_sent = 0",
                )
                .bind(&now)
                .execute(&mut *tx)
                .await?;
                crate::trash::sweep(&mut tx).await?;
            }
            for (key, value) in [
                ("server_url", server_url),
                ("account", account.as_str()),
                ("device_id", device_id),
            ] {
                sqlx::query(
                    "INSERT INTO sync_state (key, value) VALUES (?, ?)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                )
                .bind(key)
                .bind(value)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await?;
            Ok(reset)
        })
    }
}
