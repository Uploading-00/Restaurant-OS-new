//! Device registration & authorization (spec 2.3/8, security-rbac skill).
//! Devices on the LAN are not trusted by network position alone: each
//! desktop client registers, an administrator authorizes it, and logins
//! require the device token once an authorized device exists (ADR-004).

use axum::extract::{Path, State};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
pub struct RegisterDeviceBody {
    name: String,
    /// one of: pos, kds, waiter, admin, reports, customer_display
    app_type: String,
    #[serde(default)]
    hardware_info: Option<serde_json::Value>,
}

/// Unauthenticated registration: creates a pending device and returns the
/// device token exactly once (stored hashed).
async fn register(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    Json(body): Json<RegisterDeviceBody>,
) -> ApiResult<axum::response::Response> {
    if ![
        "pos",
        "kds",
        "waiter",
        "admin",
        "reports",
        "customer_display",
        // Customer-facing order channels (Product Scope v1.1): order
        // creation only — payment stays at the cashier lane.
        "qr",
        "kiosk",
    ]
    .contains(&body.app_type.as_str())
    {
        return Err(ApiError::Validation(
            "app_type must be pos|kds|waiter|admin|reports|customer_display|qr|kiosk".into(),
        ));
    }
    if body.name.trim().is_empty() {
        return Err(ApiError::Validation("device name required".into()));
    }

    let token = service::random_token();
    let (device_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO devices (name, app_type, hardware_info, device_token_hash, status)
        VALUES ($1, $2, $3, $4, 'pending')
        RETURNING id
        "#,
    )
    .bind(body.name.trim())
    .bind(&body.app_type)
    .bind(&body.hardware_info)
    .bind(service::sha256_hex(&token))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(crate::response::created(
        &request_id.to_string(),
        json!({
            "device_id": device_id,
            "device_token": token,
            "status": "pending",
            "note": "an administrator must authorize this device before it can log in"
        }),
    ))
}

async fn list(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("devices.view")?;
    let rows: Vec<(
        Uuid,
        String,
        String,
        String,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
    )> = sqlx::query_as(
        r#"
            SELECT id, name, app_type, status, authorized_at, last_seen_at
            FROM devices ORDER BY created_at DESC
            "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(
            |(id, name, app_type, status, authorized_at, last_seen_at)| {
                json!({ "id": id, "name": name, "app_type": app_type, "status": status,
                    "authorized_at": authorized_at, "last_seen_at": last_seen_at })
            },
        )
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

async fn authorize(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(device_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("devices.manage")?;
    let result = sqlx::query(
        r#"
        UPDATE devices
        SET status = 'authorized', authorized_at = now(), authorized_by = $2, updated_at = now()
        WHERE id = $1 AND status = 'pending'
        "#,
    )
    .bind(device_id)
    .bind(auth.user_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("pending device not found".into()));
    }

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "device.authorized",
        "device",
        Some(device_id),
        json!({}),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "devices.connected",
        request_id,
        json!({ "device_id": device_id, "status": "authorized" }),
    ));
    Ok(ok(&request_id.to_string(), json!({ "authorized": true })))
}

async fn revoke(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(device_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("devices.manage")?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let device_info: Option<(String, String)> =
        sqlx::query_as("SELECT name, app_type FROM devices WHERE id = $1")
            .bind(device_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    // Clear the bearer secret on revoke: a revoked device must not keep a
    // usable token hash, and the audit trail must show who/when (F-30).
    let result = sqlx::query(
        "UPDATE devices SET status = 'revoked', device_token_hash = NULL, revoked_at = now(), revoked_by = $2, updated_at = now() WHERE id = $1 AND status <> 'pending'",
    )
    .bind(device_id)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    // Revoking a device cuts its live sessions immediately.
    sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoked_reason = 'device revoked' WHERE device_id = $1 AND revoked_at IS NULL",
    )
    .bind(device_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("device not found".into()));
    }

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "device.revoked",
        "device",
        Some(device_id),
        json!({
            "name": device_info.as_ref().map(|d| d.0.clone()),
            "app_type": device_info.as_ref().map(|d| d.1.clone()),
        }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "devices.disconnected",
        request_id,
        json!({ "device_id": device_id, "status": "revoked" }),
    ));
    Ok(ok(&request_id.to_string(), json!({ "revoked": true })))
}

#[derive(Deserialize)]
pub struct RenameDeviceBody {
    name: String,
}

async fn rename(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(device_id): Path<Uuid>,
    Json(body): Json<RenameDeviceBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("devices.manage")?;
    let name = body.name.trim();
    if name.is_empty() || name.len() > 120 {
        return Err(ApiError::Validation(
            "device name must be 1-120 characters".into(),
        ));
    }
    let result = sqlx::query("UPDATE devices SET name = $2, updated_at = now() WHERE id = $1")
        .bind(device_id)
        .bind(name)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("device not found".into()));
    }
    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "device.renamed",
        "device",
        Some(device_id),
        json!({ "name": name }),
    )
    .await?;
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": device_id, "name": name }),
    ))
}

/// Issue a fresh device token (device re-install). The previous token stops
/// working and every live session of that device is revoked.
async fn rotate_token(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(device_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("devices.manage")?;
    let token = service::random_token();
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let result = sqlx::query(
        "UPDATE devices SET device_token_hash = $2, status = CASE WHEN status = 'pending' THEN status ELSE 'authorized' END, updated_at = now() WHERE id = $1",
    )
    .bind(device_id)
    .bind(service::sha256_hex(&token))
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("device not found".into()));
    }
    sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoked_reason = 'device token rotated' WHERE device_id = $1 AND revoked_at IS NULL",
    )
    .bind(device_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "device.token_rotated",
        "device",
        Some(device_id),
        json!({}),
    )
    .await?;
    Ok(ok(
        &request_id.to_string(),
        json!({ "device_id": device_id, "device_token": token }),
    ))
}

async fn remove(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(device_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("devices.manage")?;
    // Removing the device this session came from would cut the operator's own
    // access mid-action: revoke it first, then delete from another console.
    let current_device: Option<Uuid> =
        sqlx::query_scalar("SELECT device_id FROM sessions WHERE id = $1")
            .bind(auth.session_id)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if current_device == Some(device_id) {
        return Err(ApiError::Conflict(
            "cannot delete the device of the current session; revoke it instead".into(),
        ));
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let info: Option<(String, String)> =
        sqlx::query_as("SELECT name, app_type FROM devices WHERE id = $1")
            .bind(device_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    let Some((name, app_type)) = info else {
        return Err(ApiError::NotFound("device not found".into()));
    };
    sqlx::query("DELETE FROM devices WHERE id = $1")
        .bind(device_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "device.deleted",
        "device",
        Some(device_id),
        json!({ "name": name, "app_type": app_type }),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": true })))
}

/// Protected routes: device management (requires permissions).
pub fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/devices", get(list))
        .route("/devices/{id}", patch(rename).delete(remove))
        .route("/devices/{id}/authorize", post(authorize))
        .route("/devices/{id}/revoke", post(revoke))
        .route("/devices/{id}/rotate-token", post(rotate_token))
}

/// Public route: device pairing (unauthenticated but rate-limited at the
/// router level; the device only gets a pending status + one-time token).
pub fn public_router() -> Router<AppState> {
    Router::new().route("/devices/register", post(register))
}
