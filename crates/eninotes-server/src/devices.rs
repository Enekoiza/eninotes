//! Listing and revoking devices (FR-SY-07).

use axum::{
    Json, Router,
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get},
};
use eninotes_proto::DeviceInfo;

use crate::{AppState, auth::Device, error::ApiError};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/v1/devices", get(list))
        .route("/v1/devices/{id}", delete(revoke))
}

async fn list(
    device: Device,
    State(state): State<AppState>,
) -> Result<Json<Vec<DeviceInfo>>, ApiError> {
    let rows: Vec<(String, String, i64, i64, bool)> = sqlx::query_as(
        "SELECT id, name, created_at, last_seen_at, revoked FROM devices
         WHERE user_id = ? ORDER BY id",
    )
    .bind(&device.user)
    .fetch_all(&state.pool)
    .await?;
    let devices = rows
        .into_iter()
        .map(|(id, name, created_at, last_seen_at, revoked)| DeviceInfo {
            current: id == device.id,
            id,
            name,
            created_at,
            last_seen_at,
            revoked,
        })
        .collect();
    Ok(Json(devices))
}

async fn revoke(
    device: Device,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let mut tx = state.pool.begin().await?;
    let known: Option<String> =
        sqlx::query_scalar("SELECT id FROM devices WHERE id = ? AND user_id = ? FOR UPDATE")
            .bind(&id)
            .bind(&device.user)
            .fetch_optional(&mut *tx)
            .await?;
    if known.is_none() {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "No such device"));
    }
    sqlx::query("UPDATE devices SET revoked = TRUE WHERE id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM refresh_tokens WHERE device_id = ?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
