//! Errors as RFC 9457 problem details.

use axum::{
    Json,
    extract::{FromRequest, Request, rejection::JsonRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::json;
use utoipa::{IntoResponses, ToSchema};

/// The body of every error response (RFC 9457).
#[derive(Serialize, ToSchema)]
#[allow(dead_code)]
pub struct Problem {
    /// Always `about:blank`.
    r#type: String,
    title: String,
    status: u16,
    detail: String,
}

macro_rules! problem_response {
    ($name:ident, $status:literal, $description:literal) => {
        #[derive(IntoResponses)]
        #[response(status = $status, description = $description, content_type = "application/problem+json")]
        #[allow(dead_code)]
        pub struct $name(#[to_schema] Problem);
    };
}

problem_response!(BadRequest, 400, "The request is not valid");
problem_response!(Unauthorized, 401, "Missing, invalid or revoked credentials");
problem_response!(NotFound, 404, "No such row or device");
problem_response!(Forbidden, 403, "The key may not do this");
problem_response!(Conflict, 409, "A row with this id already exists");
problem_response!(
    Gone,
    410,
    "Deletions this device has not seen were purged; pull again with `resync=true`"
);
problem_response!(
    TooLarge,
    413,
    "A note body is larger than 1 MiB or the request is too big"
);
problem_response!(TooManyRequests, 429, "Too many sign-ins or writes");

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    detail: String,
}

impl ApiError {
    pub fn new(status: StatusCode, detail: impl Into<String>) -> Self {
        Self {
            status,
            detail: detail.into(),
        }
    }

    pub fn unauthorized() -> Self {
        Self::new(StatusCode::UNAUTHORIZED, "Invalid or expired credentials")
    }

    /// Logs the cause and tells the client nothing about it.
    pub fn internal(cause: impl std::fmt::Display) -> Self {
        tracing::error!(%cause, "request failed");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "Something went wrong")
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(error: sqlx::Error) -> Self {
        Self::internal(error)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let problem = json!({
            "type": "about:blank",
            "title": self.status.canonical_reason().unwrap_or("Error"),
            "status": self.status.as_u16(),
            "detail": self.detail,
        });
        (
            self.status,
            [(header::CONTENT_TYPE, "application/problem+json")],
            problem.to_string(),
        )
            .into_response()
    }
}

/// `Json` whose rejections are problem details too.
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(request, state).await {
            Ok(Json(value)) => Ok(Self(value)),
            Err(rejection) => Err(rejected(rejection)),
        }
    }
}

fn rejected(rejection: JsonRejection) -> ApiError {
    // A body that is valid JSON of the wrong shape is a bad request, not 422.
    let status = match rejection.status() {
        StatusCode::UNPROCESSABLE_ENTITY => StatusCode::BAD_REQUEST,
        status => status,
    };
    ApiError::new(status, "The request body is not valid")
}
