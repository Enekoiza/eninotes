//! Forgetting what is old enough (SRS 6.5).

use sqlx::MySqlPool;

/// Change ids are kept this long, so a retried push is still a no-op.
const CHANGE_ID_SECONDS: i64 = 7 * 24 * 60 * 60;
/// The MCP activity log goes this far back (FR-MCP-09).
const ACTIVITY_SECONDS: i64 = 90 * 24 * 60 * 60;

/// What a purge removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub notes: u64,
    pub notebooks: u64,
    pub change_ids: u64,
}

/// Removes tombstones whose time has come and the change ids that are no longer
/// needed, as of `now` (Unix seconds).
///
/// The highest revision removed is kept in `purged_rev`: a client that last
/// pulled before it may have missed a deletion, so pulls refuse it (410).
pub async fn purge_expired(pool: &MySqlPool, now: i64) -> Result<Purged, sqlx::Error> {
    let users: Vec<String> = sqlx::query_scalar("SELECT user_id FROM rev_counter")
        .fetch_all(pool)
        .await?;
    let mut purged = Purged::default();
    for user in users {
        let mut tx = pool.begin().await?;
        // The same lock a push takes first, so the two never wait on each other in a loop.
        sqlx::query("SELECT rev FROM rev_counter WHERE user_id = ? FOR UPDATE")
            .bind(&user)
            .fetch_one(&mut *tx)
            .await?;
        let top_note: Option<i64> =
            sqlx::query_scalar("SELECT MAX(rev) FROM notes WHERE user_id = ? AND purge_at <= ?")
                .bind(&user)
                .bind(now)
                .fetch_one(&mut *tx)
                .await?;
        purged.notes += sqlx::query("DELETE FROM notes WHERE user_id = ? AND purge_at <= ?")
            .bind(&user)
            .bind(now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        // A notebook still holding a note, live or not, stays: the note decides.
        let empty = "user_id = ? AND purge_at <= ?
             AND NOT EXISTS (SELECT 1 FROM notes WHERE notes.notebook_id = notebooks.id)";
        let top_notebook: Option<i64> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT MAX(rev) FROM notebooks WHERE {empty}"
        )))
        .bind(&user)
        .bind(now)
        .fetch_one(&mut *tx)
        .await?;
        purged.notebooks += sqlx::query(sqlx::AssertSqlSafe(format!(
            "DELETE FROM notebooks WHERE {empty}"
        )))
        .bind(&user)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if let Some(top) = top_note.into_iter().chain(top_notebook).max() {
            sqlx::query(
                "UPDATE rev_counter SET purged_rev = GREATEST(purged_rev, ?) WHERE user_id = ?",
            )
            .bind(top)
            .bind(&user)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
    }
    purged.change_ids = sqlx::query("DELETE FROM processed_changes WHERE processed_at < ?")
        .bind(now - CHANGE_ID_SECONDS)
        .execute(pool)
        .await?
        .rows_affected();
    sqlx::query("DELETE FROM mcp_activity WHERE at < ?")
        .bind(now - ACTIVITY_SECONDS)
        .execute(pool)
        .await?;
    Ok(purged)
}
