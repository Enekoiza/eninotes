//! Eninotes sync service (SRS 6 and 7).

pub mod auth;
pub mod bootstrap;
pub mod cli;
mod clock;
pub mod config;
pub mod db;
mod devices;
pub mod error;
mod mcp;
mod rate_limit;
pub mod startup;
pub mod sync;
pub mod vault;

use std::{net::SocketAddr, sync::Arc};

use axum::{Json, Router, http::StatusCode, routing::get};
use sqlx::MySqlPool;
use tokio::net::TcpListener;
use utoipa::{
    Modify, OpenApi,
    openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme},
};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::error::ApiError;

const PASSWORD_CHECKS_AT_ONCE: usize = 3;

#[derive(Clone)]
pub struct AppState {
    pub(crate) pool: MySqlPool,
    pub(crate) keys: auth::Keys,
    pub(crate) hashing: Arc<auth::Gate>,
    /// Set when `/mcp` is served.
    pub(crate) loopback: Option<mcp::remote::Loopback>,
}

impl AppState {
    pub fn new(pool: MySqlPool, jwt_secret: &str) -> Self {
        Self {
            pool,
            keys: auth::Keys::new(jwt_secret),
            hashing: Arc::new(auth::Gate::new(PASSWORD_CHECKS_AT_ONCE)),
            loopback: None,
        }
    }

    /// Serves the remote MCP server too. `listen` is the address the app will
    /// be served on, where its tools call back.
    pub fn with_remote_mcp(mut self, listen: SocketAddr) -> Self {
        self.loopback = Some(mcp::remote::Loopback::new(listen));
        self
    }
}

/// The API as it describes itself (SRS 7.1).
#[derive(OpenApi)]
#[openapi(
    info(title = "Eninotes sync API", description = "Sign-in, devices, push, pull and the MCP integration."),
    modifiers(&BearerAuth)
)]
struct ApiDoc;

/// Declares the schemes the secured operations name: a device's access token
/// (`bearer`) and the MCP key (`api_key`).
struct BearerAuth;

impl Modify for BearerAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let scheme = SecurityScheme::Http(
            HttpBuilder::new()
                .scheme(HttpAuthScheme::Bearer)
                .bearer_format("JWT")
                .build(),
        );
        let key = SecurityScheme::Http(HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build());
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme("bearer", scheme);
        components.add_security_scheme("api_key", key);
    }
}

/// Is the service up?
#[utoipa::path(
    get,
    path = "/health",
    summary = "Health check",
    responses((status = 200, description = "The service is up", body = String)),
)]
async fn health() -> &'static str {
    "ok"
}

/// Must be called inside a Tokio runtime.
pub fn app(state: AppState) -> Router {
    let (router, mut api) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(health))
        .merge(devices::routes())
        .merge(sync::routes())
        .merge(mcp::routes())
        .split_for_parts();
    let (auth, auth_api) = auth::routes();
    api.merge(auth_api);
    let document = Json(api);
    router
        .merge(auth)
        .merge(mcp::remote::routes())
        .route("/v1/openapi.json", get(move || async move { document }))
        .fallback(async || ApiError::new(StatusCode::NOT_FOUND, "No such route"))
        .method_not_allowed_fallback(async || {
            ApiError::new(
                StatusCode::METHOD_NOT_ALLOWED,
                "This route does not take that method",
            )
        })
        .with_state(state)
}

pub async fn serve(listener: TcpListener, app: Router) -> std::io::Result<()> {
    serve_until(listener, app, std::future::pending()).await
}

/// Serves until `stop` completes, then finishes the requests in progress.
pub async fn serve_until(
    listener: TcpListener,
    app: Router,
    stop: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    axum::serve(
        listener,
        // The rate limit falls back to the peer address.
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stop)
    .await
}
