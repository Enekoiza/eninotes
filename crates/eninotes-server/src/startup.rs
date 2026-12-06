//! Everything between reading the Vault secret and listening.

use std::{error::Error, time::Duration};

use axum::Router;

use crate::{AppState, bootstrap, cli::Options, config::ServerSecrets, db, vault};

const TOKEN_RENEWAL: Duration = Duration::from_secs(24 * 3600);

pub async fn prepare(options: &Options, vault_token: String) -> Result<Router, Box<dyn Error>> {
    let vault = vault::Client::new(&options.vault_addr, vault_token)?;
    let secrets = ServerSecrets::load(&vault, &options.vault_path).await?;
    let pool = db::connect(&secrets.database_url).await?;
    db::migrate(&pool).await?;
    bootstrap::ensure_account(&pool, secrets.account.as_ref()).await?;
    keep_token_alive(vault);
    Ok(crate::app(AppState::new(pool, &secrets.jwt_secret)))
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
