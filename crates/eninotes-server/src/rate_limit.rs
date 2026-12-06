//! Login is limited to 5 attempts, then one more every 12 seconds, per address (SRS 7.1).
//! Every address together is also limited, so many addresses (an IPv6 block, say)
//! cannot add up to a brute force on the single account.
//!
//! The shared limit cannot be drained by one address, but four or more at full
//! speed can, and then the owner gets 429 on new sign-ins until they stop.
//! Devices already signed in are not affected: refreshing has no limit. That is
//! the price of capping the total attempts a day.
//!
//! The address is the one the reverse proxy reports in `X-Forwarded-For`, so the
//! server must only listen where the proxy can reach it.

use std::{sync::Arc, time::Duration};

use axum::{
    Router,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use tower_governor::{
    GovernorError, GovernorLayer,
    governor::GovernorConfigBuilder,
    key_extractor::{GlobalKeyExtractor, SmartIpKeyExtractor},
};

use crate::error::ApiError;

const BURST: u32 = 5;
const SECONDS_PER_ATTEMPT: u64 = 12;
// Refills faster than one address can use its own allowance (one every
// SECONDS_PER_ATTEMPT), so a single address can never drain the shared one.
const GLOBAL_BURST: u32 = 20;
const GLOBAL_SECONDS_PER_ATTEMPT: u64 = 4;
const _: () = assert!(GLOBAL_SECONDS_PER_ATTEMPT < SECONDS_PER_ATTEMPT && GLOBAL_BURST > BURST);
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
    let layer = GovernorLayer::new(config).error_handler(too_many);
    let everyone = Arc::new(
        GovernorConfigBuilder::default()
            .per_second(GLOBAL_SECONDS_PER_ATTEMPT)
            .burst_size(GLOBAL_BURST)
            .key_extractor(GlobalKeyExtractor)
            .finish()
            .expect("the limits are not zero"),
    );
    let everyone = GovernorLayer::new(everyone).error_handler(too_many);
    // The layer added last runs first: an address over its own limit is turned
    // away before it can use up the shared one.
    router.route_layer(everyone).route_layer(layer)
}

fn too_many(error: GovernorError) -> Response {
    match error {
        GovernorError::TooManyRequests { .. } => {
            ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Too many login attempts").into_response()
        }
        other => ApiError::internal(other).into_response(),
    }
}
