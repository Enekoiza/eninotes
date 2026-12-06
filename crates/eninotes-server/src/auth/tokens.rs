//! Access tokens (JWT, 15 minutes) and refresh tokens (90 days, stored hashed).

use eninotes_proto::TokenResponse;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::MySqlConnection;

use crate::{clock, error::ApiError};

const ACCESS_SECONDS: i64 = 15 * 60;
const REFRESH_SECONDS: i64 = 90 * 24 * 3600;

#[derive(Serialize, Deserialize)]
pub(crate) struct Claims {
    pub sub: String,
    pub dev: String,
    pub iat: i64,
    pub exp: i64,
}

#[derive(Clone)]
pub struct Keys {
    encoding: EncodingKey,
    decoding: DecodingKey,
}

impl Keys {
    pub fn new(secret: &str) -> Self {
        const CHECKED: &str = "the secret's length was checked when it was loaded";
        Self {
            encoding: EncodingKey::from_secret(secret.as_bytes()).expect(CHECKED),
            decoding: DecodingKey::from_secret(secret.as_bytes()).expect(CHECKED),
        }
    }

    /// The claims of an access token that is ours and still valid.
    pub(crate) fn verify(&self, token: &str) -> Option<Claims> {
        decode::<Claims>(token, &self.decoding, &Validation::new(Algorithm::HS256))
            .ok()
            .map(|data| data.claims)
    }

    /// A new pair for a device; the refresh token is recorded on `connection`.
    pub(crate) async fn issue(
        &self,
        connection: &mut MySqlConnection,
        user: &str,
        device: String,
    ) -> Result<TokenResponse, ApiError> {
        let now = clock::now();
        let claims = Claims {
            sub: user.to_owned(),
            dev: device.clone(),
            iat: now,
            exp: now + ACCESS_SECONDS,
        };
        let access_token =
            encode(&Header::default(), &claims, &self.encoding).map_err(ApiError::internal)?;
        let refresh_token: String = rand::random::<[u8; 32]>()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        sqlx::query(
            "INSERT INTO refresh_tokens (token_hash, device_id, expires_at) VALUES (?, ?, ?)",
        )
        .bind(hash(&refresh_token).as_slice())
        .bind(&device)
        .bind(now + REFRESH_SECONDS)
        .execute(connection)
        .await?;
        Ok(TokenResponse {
            device_id: device,
            access_token,
            expires_in: ACCESS_SECONDS,
            refresh_token,
        })
    }
}

pub(crate) fn hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}
