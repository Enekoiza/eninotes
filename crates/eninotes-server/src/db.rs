//! The MySQL pool and its schema.

use sqlx::{MySqlPool, mysql::MySqlPoolOptions};

const MAX_CONNECTIONS: u32 = 5;

pub async fn connect(url: &str) -> Result<MySqlPool, sqlx::Error> {
    MySqlPoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .connect(url)
        .await
}

/// Migrations this binary does not know are tolerated, so that a deployment can
/// be rolled back. Each migration must therefore work with the previous release.
pub async fn migrate(pool: &MySqlPool) -> Result<(), sqlx::migrate::MigrateError> {
    let mut migrator = sqlx::migrate!("./migrations");
    migrator.set_ignore_missing(true);
    migrator.run(pool).await
}
