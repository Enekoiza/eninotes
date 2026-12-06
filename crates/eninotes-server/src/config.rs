//! What the server needs from its Vault secret.

use std::fmt;

use serde_json::{Map, Value};

use crate::vault::{Client, Error};

/// HS256 wants a key at least as long as its 256-bit output.
const MIN_JWT_SECRET_BYTES: usize = 32;

pub struct ServerSecrets {
    pub database_url: String,
    pub jwt_secret: String,
    /// Only needed until the account exists.
    pub account: Option<AccountSecret>,
}

pub struct AccountSecret {
    pub email: String,
    pub password: String,
}

impl fmt::Debug for ServerSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerSecrets").finish_non_exhaustive()
    }
}

impl ServerSecrets {
    pub async fn load(vault: &Client, path: &str) -> Result<Self, Error> {
        let mut keys = vault.read(path).await?;
        let database_url = required(&mut keys, "database_url")?;
        let jwt_secret = required(&mut keys, "jwt_secret")?;
        if jwt_secret.len() < MIN_JWT_SECRET_BYTES {
            return Err(Error::Invalid("jwt_secret"));
        }
        let email = optional(&mut keys, "account_email")?;
        let password = optional(&mut keys, "account_password")?;
        let account = match (email, password) {
            (Some(email), Some(password)) => Some(AccountSecret { email, password }),
            _ => None,
        };
        Ok(Self {
            database_url,
            jwt_secret,
            account,
        })
    }
}

fn optional(keys: &mut Map<String, Value>, key: &'static str) -> Result<Option<String>, Error> {
    match keys.remove(key) {
        None => Ok(None),
        Some(Value::String(value)) if !value.is_empty() => Ok(Some(value)),
        Some(_) => Err(Error::Invalid(key)),
    }
}

fn required(keys: &mut Map<String, Value>, key: &'static str) -> Result<String, Error> {
    optional(keys, key)?.ok_or(Error::Missing(key))
}
