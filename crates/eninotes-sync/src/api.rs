//! The calls of the sync API the desktop makes (SRS 7.2).

use std::time::Duration;

use eninotes_proto::{
    LoginRequest, PullResponse, PushRequest, PushResponse, RefreshRequest, TokenResponse,
};
use reqwest::{StatusCode, blocking::Client};
use serde::{Deserialize, de::DeserializeOwned};

use crate::{Error, Result};

/// What the engine needs from the server. A trait so that tests can make a
/// call fail in ways a real server will not.
pub trait Api {
    fn login(&self, request: &LoginRequest) -> Result<TokenResponse>;
    fn refresh(&self, refresh_token: &str) -> Result<TokenResponse>;
    fn push(&self, access_token: &str, request: &PushRequest) -> Result<PushResponse>;
    /// `resync` asks for everything again after a `Gone`.
    fn pull(
        &self,
        access_token: &str,
        since: i64,
        limit: u32,
        resync: bool,
    ) -> Result<PullResponse>;
}

/// The server address to use for what the user typed: `https://`, or `http://`
/// only for a server on this same PC, so that a password never crosses a
/// network in the clear. `None` for anything else.
pub fn server_url(input: &str) -> Option<String> {
    let url = reqwest::Url::parse(input.trim()).ok()?;
    let allowed = match url.scheme() {
        "https" => true,
        "http" => matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")),
        _ => false,
    };
    allowed.then(|| url.as_str().trim_end_matches('/').to_owned())
}

pub struct HttpApi {
    base: String,
    client: Client,
}

impl HttpApi {
    pub fn new(server_url: &str) -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("an HTTP client with default settings");
        Self {
            base: server_url.trim_end_matches('/').to_owned(),
            client,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }
}

/// RFC 9457 problem details; only the human text is read.
#[derive(Deserialize)]
struct Problem {
    detail: Option<String>,
}

fn read<T: DeserializeOwned>(
    response: std::result::Result<reqwest::blocking::Response, reqwest::Error>,
) -> Result<T> {
    let response = response.map_err(|error| Error::Offline(error.to_string()))?;
    let status = response.status();
    if status.is_success() {
        return response
            .json()
            .map_err(|error| Error::Offline(error.to_string()));
    }
    match status {
        StatusCode::UNAUTHORIZED => Err(Error::Unauthorized),
        StatusCode::GONE => Err(Error::Gone),
        _ => {
            let detail = response
                .json::<Problem>()
                .ok()
                .and_then(|problem| problem.detail)
                .unwrap_or_default();
            Err(Error::Rejected {
                status: status.as_u16(),
                detail,
            })
        }
    }
}

impl Api for HttpApi {
    fn login(&self, request: &LoginRequest) -> Result<TokenResponse> {
        read(
            self.client
                .post(self.url("/v1/auth/login"))
                .json(request)
                .send(),
        )
    }

    fn refresh(&self, refresh_token: &str) -> Result<TokenResponse> {
        let request = RefreshRequest {
            refresh_token: refresh_token.to_owned(),
        };
        read(
            self.client
                .post(self.url("/v1/auth/refresh"))
                .json(&request)
                .send(),
        )
    }

    fn push(&self, access_token: &str, request: &PushRequest) -> Result<PushResponse> {
        read(
            self.client
                .post(self.url("/v1/sync/push"))
                .bearer_auth(access_token)
                .json(request)
                .send(),
        )
    }

    fn pull(
        &self,
        access_token: &str,
        since: i64,
        limit: u32,
        resync: bool,
    ) -> Result<PullResponse> {
        let mut query = format!("since={since}&limit={limit}");
        if resync {
            query.push_str("&resync=true");
        }
        read(
            self.client
                .get(self.url(&format!("/v1/sync/pull?{query}")))
                .bearer_auth(access_token)
                .send(),
        )
    }
}
