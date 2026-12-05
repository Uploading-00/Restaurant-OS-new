//! Per-user permission overrides (migration 0002).

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::guards::assert_can_grant;
use super::middleware::AuthContext;
use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::response::ok;
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
struct OverrideEntry {
    code: String,
    granted: bool,
}

#[derive(Deserialize)]
pub(super) struct SetOverridesBody {
    overrides: Vec<OverrideEntry>,
}

/// Effective per-user overrides (granted = TRUE adds, FALSE denies —
/// migration 0002). Read: users.manage or the user themself.
pub(super) async fn list_permission_overrides(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(user_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    if user_id != auth.user_id {
        auth.require("users.manage")?;
    }
    let rows: Vec<(String, bool)> = sqlx::query_as(
        r#"
        SELECT p.code, up.granted
        FROM user_permissions up
        JOIN permissions p ON p.id = up.permission_id
        WHERE up.user_id = $1
        ORDER BY p.code
        "#,
    )
    .bind(user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(code, granted)| json!({ "code": code, "granted": granted }))
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

/// Replace the user's override set. Grants are bounded by assert_can_grant:
/// no admin may hand out permissions they do not hold themselves. Because
/// permissions are recomputed per request, changes take effect immediately.
pub(super) async fn set_permission_overrides(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(user_id): Path<Uuid>,
    Json(body): Json<SetOverridesBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("users.manage")?;
    if user_id == auth.user_id {
        return Err(ApiError::Validation(
            "cannot change your own permission overrides".into(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let exists: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if exists.is_none() {
        return Err(ApiError::NotFound("user not found".into()));
    }

    let grant_codes: Vec<String> = body
        .overrides
        .iter()
        .filter(|o| o.granted)
        .map(|o| o.code.clone())
        .collect();
    assert_can_grant(&mut tx, &auth, &grant_codes).await?;

    // Every referenced code must exist; unknown codes are refused instead of
    // silently becoming dead rows.
    for code in body.overrides.iter().map(|o| &o.code) {
        let valid: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM permissions WHERE code = $1")
            .bind(code)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        if valid.is_none() {
            return Err(ApiError::Validation(format!("unknown permission {code}")));
        }
    }

    sqlx::query("DELETE FROM user_permissions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    for o in &body.overrides {
        sqlx::query(
            r#"
            INSERT INTO user_permissions (user_id, permission_id, granted, granted_by)
            VALUES ($1, (SELECT id FROM permissions WHERE code = $2), $3, $4)
            ON CONFLICT (user_id, permission_id) DO UPDATE SET granted = EXCLUDED.granted, granted_by = EXCLUDED.granted_by
            "#,
        )
        .bind(user_id)
        .bind(&o.code)
        .bind(o.granted)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }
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
        "user.overrides_changed",
        "user",
        Some(user_id),
        json!({ "count": body.overrides.len() }),
    )
    .await?;

    let profile = crate::auth::rbac_user_profile(&state.pool, user_id).await?;
    Ok(ok(&request_id.to_string(), profile))
}
