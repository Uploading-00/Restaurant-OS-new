//! Session lifecycle handlers: logout, introspection, revocation and
//! self-service password change.

use axum::extract::{ConnectInfo, Json, State};
use serde_json::json;
use std::net::SocketAddr;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

use super::bodies::ChangePasswordBody;
use super::dto::SessionInfo;
use super::profile::rbac_user_profile;
use super::service;

pub(super) async fn logout(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    // One construction point for the (user, username) fields; the spread
    // adds only the client address this endpoint holds.
    let actor = AuditActor {
        ip: Some(addr.ip().to_string()),
        ..AuditActor::for_user(auth.user_id, &auth.username)
    };
    service::revoke_session(&state.pool, auth.session_id, Some(auth.user_id), "logout").await?;
    state.hub.publish(crate::events::Event::new(
        "devices.disconnected",
        request_id,
        json!({ "session_id": auth.session_id, "user_id": auth.user_id }),
    ));
    record(
        &state.pool,
        request_id,
        &actor,
        "auth.logout",
        "session",
        Some(auth.session_id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "logged_out": true })))
}

pub(super) async fn session_info(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    let user = rbac_user_profile(&state.pool, auth.user_id).await?;
    Ok(ok(
        &request_id.to_string(),
        SessionInfo {
            user,
            permissions: auth.permissions.into_iter().collect(),
            session_id: auth.session_id,
        },
    ))
}

/// Active sessions for the current user (session management, spec 8.1).
pub(super) async fn my_sessions(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    let rows: Vec<(
        Uuid,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
    )> = sqlx::query_as(
        r#"
        SELECT id, ip_address, created_at, expires_at
        FROM sessions
        WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now()
        ORDER BY created_at DESC
        "#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, ip, created, expires)| {
            json!({ "id": id, "ip_address": ip, "created_at": created, "expires_at": expires,
                    "current": id == auth.session_id })
        })
        .collect();
    let total = items.len() as i64;
    Ok(ok(
        &request_id.to_string(),
        Paged {
            items,
            page: 1,
            page_size: total.max(1),
            total,
        },
    ))
}

pub(super) async fn revoke_my_session(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    axum::extract::Path(session_id): axum::extract::Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    let owned: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM sessions WHERE id = $1 AND user_id = $2")
            .bind(session_id)
            .bind(auth.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if owned.is_none() {
        return Err(ApiError::NotFound("session not found".into()));
    }
    service::revoke_session(
        &state.pool,
        session_id,
        Some(auth.user_id),
        "revoked by user",
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "revoked": true })))
}

/// Self-service password change: verifies the current password, enforces the
/// same 10-character minimum as the wizard, clears must_change_password and
/// revokes every OTHER session (the current one keeps working).
pub(super) async fn change_password(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<ChangePasswordBody>,
) -> ApiResult<axum::response::Response> {
    if body.new_password.chars().count() < 10 {
        return Err(ApiError::Validation(
            "new password must be at least 10 characters".into(),
        ));
    }

    let (hash,): (Option<String>,) =
        sqlx::query_as("SELECT password_hash FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(auth.user_id)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

    let Some(hash) = hash else {
        return Err(ApiError::Unprocessable(
            "this account signs in with a PIN only".into(),
        ));
    };
    if !service::verify_secret(&body.current_password, &hash) {
        return Err(ApiError::Unauthorized);
    }

    let new_hash = service::hash_secret(&body.new_password)?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    sqlx::query(
        "UPDATE users SET password_hash = $2, must_change_password = FALSE, updated_at = now() WHERE id = $1",
    )
    .bind(auth.user_id)
    .bind(&new_hash)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoked_reason = 'password changed' WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL",
    )
    .bind(auth.user_id)
    .bind(auth.session_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    let actor = AuditActor::for_user(auth.user_id, &auth.username);
    record(
        &state.pool,
        request_id,
        &actor,
        "auth.password_changed",
        "user",
        Some(auth.user_id),
        json!({ "self_service": true }),
    )
    .await?;

    Ok(ok(&request_id.to_string(), json!({ "changed": true })))
}
