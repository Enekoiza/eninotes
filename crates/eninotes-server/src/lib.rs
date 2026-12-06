//! Eninotes sync service (SRS 6 and 7).

pub mod auth;
pub mod bootstrap;
pub mod cli;
mod clock;
pub mod config;
pub mod db;
mod devices;
pub mod error;
mod rate_limit;
pub mod startup;
pub mod vault;

use std::{net::SocketAddr, sync::Arc};

use axum::{Router, routing::get};
use sqlx::MySqlPool;
use tokio::net::TcpListener;

const PASSWORD_CHECKS_AT_ONCE: usize = 3;

#[derive(Clone)]
pub struct AppState {
    pub(crate) pool: MySqlPool,
    pub(crate) keys: auth::Keys,
    pub(crate) hashing: Arc<auth::Gate>,
}

impl AppState {
    pub fn new(pool: MySqlPool, jwt_secret: &str) -> Self {
        Self {
            pool,
            keys: auth::Keys::new(jwt_secret),
            hashing: Arc::new(auth::Gate::new(PASSWORD_CHECKS_AT_ONCE)),
        }
    }
}

/// Must be called inside a Tokio runtime.
pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .merge(auth::routes())
        .merge(devices::routes())
        .with_state(state)
}

pub async fn serve(listener: TcpListener, app: Router) -> std::io::Result<()> {
    axum::serve(
        listener,
        // The rate limit falls back to the peer address.
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
}
