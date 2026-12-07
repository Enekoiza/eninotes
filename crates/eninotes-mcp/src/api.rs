//! Calls to the Eninotes server with the MCP key.

use std::time::Duration;

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Connection;

/// A request: the segments of its path and what goes with them.
pub(crate) enum Method<'a> {
    Get(&'a [&'a str], Vec<(&'static str, String)>),
    Post(&'a [&'a str], Value),
    Patch(&'a [&'a str], Value),
}

impl<'a> Method<'a> {
    pub fn post(path: &'a [&'a str], body: &impl Serialize) -> Self {
        Self::Post(path, serde_json::to_value(body).expect("a plain struct"))
    }

    pub fn patch(path: &'a [&'a str], body: &impl Serialize) -> Self {
        Self::Patch(path, serde_json::to_value(body).expect("a plain struct"))
    }
}

/// RFC 9457 problem details; only the human text is read.
#[derive(Deserialize)]
struct Problem {
    detail: String,
}

#[derive(Clone)]
pub(crate) struct Api(Client);

impl Api {
    pub fn new() -> Self {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            .build()
            .expect("an HTTP client with default settings");
        Self(client)
    }

    pub fn with_client(client: Client) -> Self {
        Self(client)
    }

    /// The body of a successful answer, or why there is none.
    pub async fn send(
        &self,
        connection: &Connection,
        method: Method<'_>,
    ) -> Result<String, String> {
        let url = |segments: &[&str]| -> Result<Url, String> {
            let mut url = Url::parse(&connection.server_url)
                .map_err(|_| "The server address is not valid".to_owned())?;
            url.path_segments_mut()
                .map_err(|_| "The server address is not valid".to_owned())?
                .pop_if_empty()
                .extend(segments);
            Ok(url)
        };
        let request = match method {
            Method::Get(path, query) => {
                let mut url = url(path)?;
                if !query.is_empty() {
                    url.query_pairs_mut().extend_pairs(query);
                }
                self.0.get(url)
            }
            Method::Post(path, body) => self.0.post(url(path)?).json(&body),
            Method::Patch(path, body) => self.0.patch(url(path)?).json(&body),
        };
        let unreachable = |_| "Cannot reach the Eninotes server".to_owned();
        let response = request
            .bearer_auth(&connection.api_key)
            .send()
            .await
            .map_err(unreachable)?;
        let status = response.status();
        if status == StatusCode::UNAUTHORIZED {
            return Err(
                "Eninotes no longer accepts the key on this PC. Generate or paste it \
                        again in \"Integración con Claude\"."
                    .to_owned(),
            );
        }
        let text = response.text().await.map_err(unreachable)?;
        if status.is_success() {
            return Ok(text);
        }
        Err(serde_json::from_str::<Problem>(&text).map_or_else(
            |_| format!("The Eninotes server answered {status}"),
            |problem| problem.detail,
        ))
    }
}
