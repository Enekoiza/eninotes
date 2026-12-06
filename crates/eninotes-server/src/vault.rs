//! The few calls the server makes to HashiCorp Vault.
//!
//! No error or debug output of this module carries the token or a secret value.

use std::{fmt, time::Duration};

use reqwest::{StatusCode, Url, redirect};
use serde_json::{Map, Value};

const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Error {
    /// The address is not a URL.
    Address,
    /// Plain HTTP would send the token in clear over the network.
    Insecure,
    Unreachable(String),
    Sealed,
    Refused(StatusCode),
    /// The answer is not the expected JSON.
    Malformed,
    Missing(&'static str),
    Invalid(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address => write!(f, "the Vault address is not a URL"),
            Self::Insecure => write!(f, "Vault must be reached over HTTPS"),
            Self::Unreachable(reason) => write!(f, "Vault is unreachable: {reason}"),
            Self::Sealed => write!(f, "Vault is sealed or unavailable"),
            Self::Refused(status) => write!(f, "Vault refused the request: {status}"),
            Self::Malformed => write!(f, "Vault sent an unexpected answer"),
            Self::Missing(key) => write!(f, "the secret has no `{key}`"),
            Self::Invalid(key) => write!(f, "the secret has an invalid `{key}`"),
        }
    }
}

impl std::error::Error for Error {}

pub struct Client {
    http: reqwest::Client,
    address: Url,
    token: String,
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("address", &self.address.as_str())
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn new(address: &str, token: String) -> Result<Self, Error> {
        let mut address = Url::parse(address).map_err(|_| Error::Address)?;
        let local = matches!(
            address.host_str(),
            Some("127.0.0.1" | "localhost" | "[::1]")
        );
        match address.scheme() {
            "https" => {}
            "http" if local => {}
            _ => return Err(Error::Insecure),
        }
        // Without a trailing slash, joining would drop the last segment of a path prefix.
        if !address.path().ends_with('/') {
            let path = format!("{}/", address.path());
            address.set_path(&path);
        }
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            // A redirect would carry the token to another host.
            .redirect(redirect::Policy::none())
            // A proxy from the environment would see the token; only `VAULT_TOKEN` is read.
            .no_proxy()
            .build()
            .map_err(unreachable)?;
        Ok(Self {
            http,
            address,
            token,
        })
    }

    /// The keys of a KV version 2 secret; `path` is `<mount>/<name>`.
    pub async fn read(&self, path: &str) -> Result<Map<String, Value>, Error> {
        let (mount, name) = path.split_once('/').ok_or(Error::Address)?;
        let url = self.url(&format!("v1/{mount}/data/{name}"))?;
        let response = self
            .http
            .get(url)
            .header("X-Vault-Token", &self.token)
            .send()
            .await
            .map_err(unreachable)?;
        let mut answer: Value = check(response)?
            .json()
            .await
            .map_err(|_| Error::Malformed)?;
        match answer.pointer_mut("/data/data").map(Value::take) {
            Some(Value::Object(keys)) => Ok(keys),
            _ => Err(Error::Malformed),
        }
    }

    pub async fn renew_token(&self) -> Result<(), Error> {
        let url = self.url("v1/auth/token/renew-self")?;
        let response = self
            .http
            .post(url)
            .header("X-Vault-Token", &self.token)
            .send()
            .await
            .map_err(unreachable)?;
        check(response)?;
        Ok(())
    }

    fn url(&self, path: &str) -> Result<Url, Error> {
        self.address.join(path).map_err(|_| Error::Address)
    }
}

fn check(response: reqwest::Response) -> Result<reqwest::Response, Error> {
    match response.status() {
        status if status.is_success() => Ok(response),
        StatusCode::SERVICE_UNAVAILABLE => Err(Error::Sealed),
        status => Err(Error::Refused(status)),
    }
}

fn unreachable(error: reqwest::Error) -> Error {
    Error::Unreachable(error.without_url().to_string())
}

#[cfg(test)]
mod tests {
    use super::Client;

    #[test]
    fn never_sends_requests_through_a_proxy() {
        let client = Client::new("http://127.0.0.1:8200", "token".to_owned()).unwrap();
        let shown = format!("{:?}", client.http);
        assert!(!shown.contains("proxies"), "{shown}");
    }
}
