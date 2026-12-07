//! Everything between reading the Vault secret and listening.

use std::{error::Error, time::Duration};

use axum::Router;

use sqlx::MySqlPool;

use crate::{AppState, bootstrap, cli::Options, clock, config::ServerSecrets, db, sync, vault};

const TOKEN_RENEWAL: Duration = Duration::from_secs(24 * 3600);
const PURGE_EVERY: Duration = Duration::from_secs(3600);

pub async fn prepare(options: &Options, vault_token: String) -> Result<Router, Box<dyn Error>> {
    let vault = vault::Client::new(&options.vault_addr, vault_token)?;
    let secrets = ServerSecrets::load(&vault, &options.vault_path).await?;
    let pool = db::connect(&secrets.database_url).await?;
    db::migrate(&pool).await?;
    bootstrap::ensure_account(&pool, secrets.account.as_ref()).await?;
    keep_token_alive(vault);
    purge_regularly(pool.clone());
    let state = AppState::new(pool, &secrets.jwt_secret).with_remote_mcp(options.listen);
    Ok(crate::app(state))
}

/// Renews now and then daily, so a periodic token is still valid at the next restart.
fn keep_token_alive(vault: vault::Client) {
    tokio::spawn(async move {
        loop {
            if let Err(error) = vault.renew_token().await {
                tracing::warn!(%error, "could not renew the Vault token");
            }
            tokio::time::sleep(TOKEN_RENEWAL).await;
        }
    });
}

/// Purges at start and then every hour (SRS 6.5).
fn purge_regularly(pool: MySqlPool) {
    tokio::spawn(async move {
        loop {
            match sync::purge_expired(&pool, clock::now()).await {
                Ok(purged) => tracing::info!(?purged, "purged expired data"),
                Err(error) => tracing::warn!(%error, "could not purge expired data"),
            }
            tokio::time::sleep(PURGE_EVERY).await;
        }
    });
}
