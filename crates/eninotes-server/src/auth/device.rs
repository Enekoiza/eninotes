//! The signed-in device behind a request.

use axum::{extract::FromRequestParts, http::header, http::request::Parts};

use crate::{AppState, error::ApiError};

pub(crate) struct Device {
    pub user: String,
    pub id: String,
}

impl FromRequestParts<AppState> for Device {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(ApiError::unauthorized)?;
        let claims = state
            .keys
            .verify(token)
            .ok_or_else(ApiError::unauthorized)?;
        // Checked on every request, so a revocation does not wait for the token to expire.
        let user: String =
            sqlx::query_scalar("SELECT user_id FROM devices WHERE id = ? AND revoked = FALSE")
                .bind(&claims.dev)
                .fetch_optional(&state.pool)
                .await?
                .ok_or_else(ApiError::unauthorized)?;
        Ok(Self {
            user,
            id: claims.dev,
        })
    }
}
