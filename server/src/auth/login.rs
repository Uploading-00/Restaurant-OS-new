//! Login, PIN login and token-refresh handlers.

use axum::extract::{ConnectInfo, Json, State};
use serde_json::json;
use std::net::{IpAddr, SocketAddr};
use uuid::Uuid;

use crate::audit::{record, record_security, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::bodies::{LoginBody, PinLoginBody, RefreshBody};
use super::profile::rbac_user_profile;
use super::rate_limit::throttle_account;
use super::service;

/// Reject an unknown app type instead of silently falling back to `pos`.
fn validated_app_type(requested: Option<&str>) -> ApiResult<String> {
    match requested {
        None => Ok("pos".to_string()),
        Some(app_type) if service::APP_TYPES.contains(&app_type) => Ok(app_type.to_string()),
        Some(other) => Err(ApiError::Unprocessable(format!(
            "unknown app_type '{other}'; expected one of {:?}",
            service::APP_TYPES
        ))),
    }
}

pub(super) async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    Json(body): Json<LoginBody>,
) -> ApiResult<axum::response::Response> {
    let app_type = validated_app_type(body.app_type.as_deref())?;
    throttle_account(&state.auth_rate, "password", &body.username).await?;
    issue_pair(
        &state,
        addr.ip(),
        request_id,
        body.device_id,
        body.device_token.as_deref(),
        &app_type,
        service::verify_password_login(&state.pool, &body.username, &body.password).await,
        "password",
        &body.username,
    )
    .await
}

pub(super) async fn pin_login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    Json(body): Json<PinLoginBody>,
) -> ApiResult<axum::response::Response> {
    let app_type = validated_app_type(body.app_type.as_deref())?;
    throttle_account(&state.auth_rate, "pin", &body.username).await?;
    issue_pair(
        &state,
        addr.ip(),
        request_id,
        body.device_id,
        body.device_token.as_deref(),
        &app_type,
        service::verify_pin_login(&state.pool, &body.username, &body.pin).await,
        "pin",
        &body.username,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn issue_pair(
    state: &AppState,
    ip: IpAddr,
    request_id: Uuid,
    device_id: Option<Uuid>,
    device_token: Option<&str>,
    app_type: &str,
    verification: ApiResult<service::LoginOutcome>,
    method: &str,
    username: &str,
) -> ApiResult<axum::response::Response> {
    let outcome = verification?;
    let actor = AuditActor {
        user_id: if outcome.user_id.is_nil() {
            None
        } else {
            Some(outcome.user_id)
        },
        username: Some(username.to_string()),
        ip: Some(ip.to_string()),
    };

    if outcome.locked {
        record_security(
            &state.pool,
            request_id,
            &actor,
            "security.login.locked",
            json!({ "method": method }),
        )
        .await?;
        return Err(ApiError::Forbidden(
            "account temporarily locked after repeated failures".into(),
        ));
    }
    if outcome.inactive {
        record_security(
            &state.pool,
            request_id,
            &actor,
            "security.login.inactive",
            json!({ "method": method }),
        )
        .await?;
        return Err(ApiError::Forbidden("account is deactivated".into()));
    }
    if outcome.bad_credentials {
        record_security(
            &state.pool,
            request_id,
            &actor,
            "security.login.failed",
            json!({ "method": method }),
        )
        .await?;
        return Err(ApiError::Unauthorized);
    }

    // Device gate (ADR-004): enforced once an authorized device exists.
    // Bootstrap mode issues a device token that the first client must store.
    let device =
        service::verify_device_gate(&state.pool, device_id, device_token, app_type, username).await;

    let (device_id, issued_device_token, device_app_type) = match device {
        Ok(auth) => (auth.device_id, auth.issued_token, auth.app_type),
        Err(e) => {
            record_security(
                &state.pool,
                request_id,
                &actor,
                "security.login.device_denied",
                json!({ "method": method }),
            )
            .await?;
            return Err(e);
        }
    };

    let session = service::create_session(
        &state.pool,
        &state.config,
        outcome.user_id,
        device_id,
        Some(ip.to_string()),
        None,
    )
    .await?;

    let access_token =
        service::issue_access_token(&state.config, outcome.user_id, session.session_id)?;
    let user = rbac_user_profile(&state.pool, outcome.user_id).await?;

    record(
        &state.pool,
        request_id,
        &actor,
        &format!("auth.login.{method}.success"),
        "session",
        Some(session.session_id),
        json!({ "device_id": device_id, "app_type": device_app_type.clone() }),
    )
    .await?;

    let mut data = json!({
        "access_token": access_token,
        "refresh_token": session.refresh_token,
        "expires_in": state.config.access_ttl_secs,
        "session_id": session.session_id,
        "user": user,
        "device_id": device_id,
        "device_app_type": device_app_type,
    });
    if let Some(token) = issued_device_token {
        data["device_token"] = serde_json::Value::String(token);
    }

    Ok(ok(&request_id.to_string(), data))
}

pub(super) async fn refresh(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    Json(body): Json<RefreshBody>,
) -> ApiResult<axum::response::Response> {
    let rotated = service::rotate_session(&state.pool, &state.config, &body.refresh_token).await?;
    let access_token = service::issue_access_token(
        &state.config,
        rotated_session_user(&state.pool, rotated.session_id).await?,
        rotated.session_id,
    )?;
    let _ = addr;
    Ok(ok(
        &request_id.to_string(),
        json!({
            "access_token": access_token,
            "refresh_token": rotated.refresh_token,
            "expires_in": state.config.access_ttl_secs,
        }),
    ))
}

async fn rotated_session_user(pool: &sqlx::PgPool, session_id: Uuid) -> ApiResult<Uuid> {
    let row: (Uuid,) = sqlx::query_as("SELECT user_id FROM sessions WHERE id = $1")
        .bind(session_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
    Ok(row.0)
}
