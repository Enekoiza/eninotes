//! The MCP server claude.ai reaches (SRS 8.1): Streamable HTTP at `/mcp`,
//! without sessions. Only the connector's key opens it; the key of the PCs is
//! refused here. The tools are those of `eninotes-mcp`, which call the
//! resource endpoints of this same server with the key of the request, so the
//! permissions and limits are decided in one place.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{FromRequestParts, Request, State},
    http::{HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::any,
};
use eninotes_mcp::{Connection, Server};
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::never::NeverSessionManager,
};

use super::{
    BODY_LIMIT,
    key::{self, KeyKind, McpClient},
};
use crate::{AppState, error::ApiError};

/// How the tools reach this server.
#[derive(Clone)]
pub(crate) struct Loopback {
    url: String,
    client: reqwest::Client,
}

impl Loopback {
    /// `listen` is the address the server is bound to.
    pub(crate) fn new(listen: SocketAddr) -> Self {
        let ip = match listen.ip() {
            IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            ip => ip,
        };
        let client = reqwest::Client::builder()
            // The key must not leave the machine through a proxy.
            .no_proxy()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("an HTTP client with default settings");
        Self {
            url: format!("http://{}", SocketAddr::new(ip, listen.port())),
            client,
        }
    }
}

/// Outside the OpenAPI document: it speaks MCP, not REST.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/mcp", any(serve))
}

async fn serve(State(state): State<AppState>, request: Request) -> Response {
    let Some(loopback) = state.loopback.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (mut parts, body) = request.into_parts();
    let accepted = McpClient::from_request_parts(&mut parts, &state)
        .await
        .and_then(|client| match client.kind {
            // The local key is for the PCs; claude.ai has its own, so that
            // revoking it cuts claude.ai off.
            KeyKind::Remote => key::bearer(&parts.headers)
                .map(str::to_owned)
                .ok_or_else(ApiError::unauthorized),
            KeyKind::Local => Err(ApiError::unauthorized()),
        });
    let api_key = match accepted {
        Ok(api_key) => api_key,
        Err(refused) => {
            let mut response = refused.into_response();
            if response.status() == StatusCode::UNAUTHORIZED {
                response
                    .headers_mut()
                    .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
            }
            return response;
        }
    };
    let connection = Connection {
        server_url: loopback.url,
        api_key,
    };
    let client = loopback.client;
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        // Its default admits only localhost names. A page that rebinds DNS
        // cannot get past the key, which every request needs.
        .disable_allowed_hosts()
        .with_max_request_body_bytes(BODY_LIMIT);
    let service = StreamableHttpService::new(
        move || {
            let connection = connection.clone();
            Ok(Server::with_client(
                move || Ok(Some(connection.clone())),
                client.clone(),
            ))
        },
        Arc::new(NeverSessionManager::default()),
        config,
    );
    service
        .handle(Request::from_parts(parts, body))
        .await
        .map(Body::new)
}
