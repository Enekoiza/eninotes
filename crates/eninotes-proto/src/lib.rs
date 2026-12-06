//! Request and response bodies shared by the desktop app and the server (SRS 7).

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
    pub device_name: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct RefreshRequest {
    pub refresh_token: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TokenResponse {
    pub device_id: String,
    pub access_token: String,
    /// Lifetime of the access token, in seconds.
    pub expires_in: i64,
    pub refresh_token: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    /// Unix seconds.
    pub created_at: i64,
    /// Unix seconds of the last sign-in or token refresh.
    pub last_seen_at: i64,
    pub revoked: bool,
    /// Whether this is the device asking.
    pub current: bool,
}
