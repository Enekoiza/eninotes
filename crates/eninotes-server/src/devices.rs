//! Listing and revoking devices (FR-SY-07).

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use eninotes_proto::DeviceInfo;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState,
    auth::Device,
    error::{ApiError, NotFound, Unauthorized},
};

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list))
        .routes(routes!(revoke))
}

/// Every device of the account, revoked ones included.
#[utoipa::path(
    get,
    path = "/v1/devices",
    summary = "List the devices",
    security(("bearer" = [])),
    responses((status = 200, description = "The devices", body = Vec<DeviceInfo>), Unauthorized),
)]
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

/// A revoked device is refused at its next request (FR-SY-07).
#[utoipa::path(
    delete,
    path = "/v1/devices/{id}",
    summary = "Revoke a device",
    security(("bearer" = [])),
    params(("id" = String, Path, description = "The device to revoke")),
    responses((status = 204, description = "Revoked"), Unauthorized, NotFound),
)]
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
