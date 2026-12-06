//! Login is limited to 5 attempts, then one more every 12 seconds, per address (SRS 7.1).
//!
//! The address is the one the reverse proxy reports in `X-Forwarded-For`, so the
//! server must only listen where the proxy can reach it.

use std::{sync::Arc, time::Duration};

use axum::{Router, http::StatusCode, response::IntoResponse};
use tower_governor::{
    GovernorError, GovernorLayer, governor::GovernorConfigBuilder,
    key_extractor::SmartIpKeyExtractor,
};

use crate::error::ApiError;

const BURST: u32 = 5;
const SECONDS_PER_ATTEMPT: u64 = 12;
const CLEANUP: Duration = Duration::from_secs(60);

/// Applies the limit to every route already in `router`.
pub(crate) fn limit_logins<S>(router: Router<S>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    let config = Arc::new(
        GovernorConfigBuilder::default()
            .per_second(SECONDS_PER_ATTEMPT)
            .burst_size(BURST)
            .key_extractor(SmartIpKeyExtractor)
            .finish()
            .expect("the limits are not zero"),
    );
    // Forget addresses that are back to a full allowance.
    let limiter = config.limiter().clone();
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(CLEANUP).await;
            limiter.retain_recent();
        }
    });
    let layer = GovernorLayer::new(config).error_handler(|error| match error {
        GovernorError::TooManyRequests { .. } => {
            ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Too many login attempts").into_response()
        }
        other => ApiError::internal(other).into_response(),
    });
    router.route_layer(layer)
}
