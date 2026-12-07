//! Push and pull (SRS 6.2, 6.3).

mod change;
mod edit;
mod pull;
mod purge;
mod push;

use axum::extract::DefaultBodyLimit;
use sqlx::MySqlConnection;
use utoipa_axum::{router::OpenApiRouter, routes};

pub use purge::{Purged, purge_expired};

use crate::AppState;

/// A push may carry many notes of up to 1 MiB each, more than axum's default.
const PUSH_BODY_LIMIT: usize = 8 * 1024 * 1024;

/// Tombstones are kept this long before they are purged (SRS 6.5).
pub(crate) const TOMBSTONE_SECONDS: i64 = 30 * 24 * 60 * 60;

/// The account's last revision. Holding its row serialises everything that
/// writes notes, so revisions never repeat.
pub(crate) async fn lock_rev(tx: &mut MySqlConnection, user: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT rev FROM rev_counter WHERE user_id = ? FOR UPDATE")
        .bind(user)
        .fetch_one(tx)
        .await
}

pub(crate) async fn save_rev(
    tx: &mut MySqlConnection,
    user: &str,
    rev: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE rev_counter SET rev = ? WHERE user_id = ?")
        .bind(rev)
        .bind(user)
        .execute(tx)
        .await?;
    Ok(())
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(push::push))
        .layer(DefaultBodyLimit::max(PUSH_BODY_LIMIT))
        .routes(routes!(pull::pull))
}
