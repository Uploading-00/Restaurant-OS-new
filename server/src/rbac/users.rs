//! User administration routes (list/detail/create/update/delete, roles, sessions).

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::guards::{assert_can_grant, assert_not_last_owner, validate_pin};
use super::middleware::{self, AuthContext};
use crate::audit::{record, AuditActor};
use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
pub(super) struct UserListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct CreateUserBody {
    username: String,
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    password: String,
    #[serde(default)]
    pin: Option<String>,
    #[serde(default)]
    role_ids: Vec<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct UpdateUserBody {
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    password: Option<String>,
    #[serde(default)]
    pin: Option<String>,
    #[serde(default)]
    pin_clear: Option<bool>,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default)]
    locale: Option<String>,
}

pub(super) async fn list_users(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<UserListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("users.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);
    let pattern = q.q.as_deref().map(|s| format!("%{s}%"));

    let rows: Vec<(
        Uuid,
        String,
        Option<String>,
        Option<String>,
        bool,
        String,
        chrono::DateTime<chrono::Utc>,
    )> = sqlx::query_as(
        r#"
            SELECT id, username, full_name, email, is_active, locale, created_at
            FROM users
            WHERE deleted_at IS NULL AND ($1::TEXT IS NULL OR username ILIKE $1)
            ORDER BY created_at DESC
            LIMIT $2 OFFSET $3
            "#,
    )
    .bind(pattern.clone())
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM users WHERE deleted_at IS NULL AND ($1::TEXT IS NULL OR username ILIKE $1)",
    )
    .bind(pattern.clone())
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    // Roles are part of the list contract: the Users screen renders them per row
    // (their absence crashed the screen with `u.roles.map` of undefined).
    let ids: Vec<Uuid> = rows.iter().map(|row| row.0).collect();
    let role_rows: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        r#"
        SELECT ur.user_id, r.id, r.name
        FROM user_roles ur JOIN roles r ON r.id = ur.role_id
        WHERE ur.user_id = ANY($1)
        ORDER BY r.name
        "#,
    )
    .bind(&ids)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let mut roles_by_user: std::collections::HashMap<Uuid, Vec<serde_json::Value>> =
        std::collections::HashMap::new();
    for (user_id, role_id, name) in role_rows {
        roles_by_user
            .entry(user_id)
            .or_default()
            .push(json!({ "id": role_id, "name": name }));
    }

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(
            |(id, username, full_name, email, is_active, locale, created_at)| {
                json!({ "id": id, "username": username, "full_name": full_name,
                    "email": email, "is_active": is_active, "locale": locale,
                    "created_at": created_at,
                    "roles": roles_by_user.remove(&id).unwrap_or_default() })
            },
        )
        .collect();

    Ok(ok(
        &request_id.to_string(),
        Paged {
            items,
            page,
            page_size,
            total,
        },
    ))
}

pub(super) async fn get_user(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(user_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require_any(&["users.view", "users.manage"])?;
    let profile = crate::auth::rbac_user_profile(&state.pool, user_id).await?;

    // Effective permissions for the detail view.
    let perms = middleware::load_permissions(&state.pool, user_id).await?;
    let mut perms: Vec<String> = perms.into_iter().collect();
    perms.sort();

    let body = json!({
        "user": profile,
        "permissions": perms,
    });
    Ok(ok(&request_id.to_string(), body))
}

pub(super) async fn create_user(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateUserBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("users.manage")?;

    if !body
        .username
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
        || body.username.len() < 3
    {
        return Err(ApiError::Validation(
            "username must be 3+ chars of [a-zA-Z0-9._-]".into(),
        ));
    }
    if body.password.chars().count() < 10 {
        return Err(ApiError::Validation(
            "password must be at least 10 characters".into(),
        ));
    }
    if let Some(pin) = &body.pin {
        validate_pin(pin)?;
    }

    let password_hash = service::hash_secret(&body.password)?;
    let pin_hash = match &body.pin {
        Some(pin) => Some(service::hash_secret(pin)?),
        None => None,
    };

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let (user_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO users (username, full_name, email, password_hash, pin_hash)
        VALUES ($1, $2, $3, $4, $5)
        RETURNING id
        "#,
    )
    .bind(&body.username)
    .bind(&body.full_name)
    .bind(&body.email)
    .bind(&password_hash)
    .bind(pin_hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    for role_id in &body.role_ids {
        sqlx::query("INSERT INTO user_roles (user_id, role_id, granted_by) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING")
            .bind(user_id)
            .bind(role_id)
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
        "user.created",
        "user",
        Some(user_id),
        json!({
            "username": body.username, "roles": body.role_ids
        }),
    )
    .await?;

    let profile = crate::auth::rbac_user_profile(&state.pool, user_id).await?;
    Ok(crate::response::created(&request_id.to_string(), profile))
}

pub(super) async fn update_user(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(user_id): Path<Uuid>,
    Json(body): Json<UpdateUserBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("users.manage")?;

    if let Some(pin) = &body.pin {
        validate_pin(pin)?;
    }
    if let Some(password) = &body.password {
        if password.chars().count() < 10 {
            return Err(ApiError::Validation(
                "password must be at least 10 characters".into(),
            ));
        }
    }
    if let Some(locale) = &body.locale {
        if !["ar", "en", "fr"].contains(&locale.as_str()) {
            return Err(ApiError::Validation("locale must be ar, en or fr".into()));
        }
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let existing: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if existing.is_none() {
        return Err(ApiError::NotFound("user not found".into()));
    }

    if body.is_active == Some(false) {
        assert_not_last_owner(&mut tx, user_id).await?;
    }

    // Resetting another account's password is an account-takeover primitive:
    // an Owner account may only be reset by another Owner (F-26). Setting or
    // clearing a PIN is equivalent — pin-login accepts the PIN alone.
    let credential_change =
        body.password.is_some() || body.pin.is_some() || body.pin_clear == Some(true);
    if credential_change && user_id != auth.user_id {
        let (target_is_owner,): (i64,) = sqlx::query_as(
            r#"
            SELECT count(*) FROM user_roles ur JOIN roles r ON r.id = ur.role_id
            WHERE ur.user_id = $1 AND r.name = 'Owner'
            "#,
        )
        .bind(user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if target_is_owner > 0 {
            let (actor_is_owner,): (i64,) = sqlx::query_as(
                r#"
                SELECT count(*) FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                WHERE ur.user_id = $1 AND r.name = 'Owner'
                "#,
            )
            .bind(auth.user_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::from)?;
            if actor_is_owner == 0 {
                return Err(ApiError::Forbidden(
                    "only an Owner may reset another Owner's password or PIN".into(),
                ));
            }
        }
    }

    sqlx::query(
        r#"
        UPDATE users SET
            full_name = COALESCE($2, full_name),
            email = COALESCE($3, email),
            is_active = COALESCE($4, is_active),
            locale = COALESCE($5, locale),
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(user_id)
    .bind(&body.full_name)
    .bind(&body.email)
    .bind(body.is_active)
    .bind(&body.locale)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    // Password change revokes all sessions (security-rbac skill).
    if let Some(password) = &body.password {
        let hash = service::hash_secret(password)?;
        sqlx::query(
            "UPDATE users SET password_hash = $2, must_change_password = FALSE WHERE id = $1",
        )
        .bind(user_id)
        .bind(hash)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        sqlx::query(
            "UPDATE sessions SET revoked_at = now(), revoked_reason = 'password changed' WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }

    // A PIN is a full login credential (pin-login); changing it revokes the
    // target's live sessions, exactly like a password change does above.
    if let Some(pin) = &body.pin {
        let hash = service::hash_secret(pin)?;
        sqlx::query("UPDATE users SET pin_hash = $2 WHERE id = $1")
            .bind(user_id)
            .bind(hash)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        sqlx::query(
            "UPDATE sessions SET revoked_at = now(), revoked_reason = 'pin changed' WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    } else if body.pin_clear == Some(true) {
        sqlx::query("UPDATE users SET pin_hash = NULL WHERE id = $1")
            .bind(user_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        sqlx::query(
            "UPDATE sessions SET revoked_at = now(), revoked_reason = 'pin removed' WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }

    // Deactivation also revokes sessions.
    if body.is_active == Some(false) {
        sqlx::query(
            "UPDATE sessions SET revoked_at = now(), revoked_reason = 'user deactivated' WHERE user_id = $1 AND revoked_at IS NULL",
        )
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }

    tx.commit().await.map_err(ApiError::from)?;

    let changed_fields: Vec<&str> = [
        ("full_name", body.full_name.is_some()),
        ("email", body.email.is_some()),
        ("password", body.password.is_some()),
        ("pin", body.pin.is_some() || body.pin_clear == Some(true)),
        ("is_active", body.is_active.is_some()),
        ("locale", body.locale.is_some()),
    ]
    .iter()
    .filter(|(_, changed)| *changed)
    .map(|(name, _)| *name)
    .collect();

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "user.updated",
        "user",
        Some(user_id),
        json!({ "changed": changed_fields }),
    )
    .await?;

    let profile = crate::auth::rbac_user_profile(&state.pool, user_id).await?;
    Ok(ok(&request_id.to_string(), profile))
}

/// Soft-delete (spec: order/invoice references must survive).
pub(super) async fn delete_user(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(user_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("users.manage")?;
    if user_id == auth.user_id {
        return Err(ApiError::Validation(
            "cannot delete your own account".into(),
        ));
    }
    let mut conn = state.pool.acquire().await.map_err(ApiError::from)?;
    assert_not_last_owner(&mut conn, user_id).await?;
    drop(conn);
    let result = sqlx::query("UPDATE users SET deleted_at = now(), is_active = FALSE WHERE id = $1 AND deleted_at IS NULL")
        .bind(user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("user not found".into()));
    }
    service::revoke_all_user_sessions(&state.pool, user_id, Some(auth.user_id)).await?;

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "user.deleted",
        "user",
        Some(user_id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": true })))
}

#[derive(Deserialize)]
pub(super) struct SetRolesBody {
    role_ids: Vec<Uuid>,
}

/// Replace the user's role assignments atomically.
pub(super) async fn set_user_roles(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(user_id): Path<Uuid>,
    Json(body): Json<SetRolesBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("users.manage")?;
    if user_id == auth.user_id {
        return Err(ApiError::Validation(
            "cannot change your own role assignments".into(),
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

    // No account may grant itself (or anyone) permissions it does not hold.
    let granted_codes: Vec<(String,)> = sqlx::query_as(
        r#"
        SELECT DISTINCT p.code FROM roles r
        JOIN role_permissions rp ON rp.role_id = r.id
        JOIN permissions p ON p.id = rp.permission_id
        WHERE r.id = ANY($1)
        "#,
    )
    .bind(&body.role_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let codes: Vec<String> = granted_codes.into_iter().map(|(c,)| c).collect();
    assert_can_grant(&mut tx, &auth, &codes).await?;

    // Removing the Owner role must not orphan the installation.
    let (keeps_owner,): (bool,) =
        sqlx::query_as("SELECT EXISTS(SELECT 1 FROM roles WHERE id = ANY($1) AND name = 'Owner')")
            .bind(&body.role_ids)
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if !keeps_owner {
        assert_not_last_owner(&mut tx, user_id).await?;
    }

    sqlx::query("DELETE FROM user_roles WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    for role_id in &body.role_ids {
        let valid: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM roles WHERE id = $1")
            .bind(role_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        if valid.is_none() {
            return Err(ApiError::Validation(format!("unknown role {role_id}")));
        }
        sqlx::query("INSERT INTO user_roles (user_id, role_id, granted_by) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING")
            .bind(user_id)
            .bind(role_id)
            .bind(auth.user_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    }
    tx.commit().await.map_err(ApiError::from)?;

    let profile = crate::auth::rbac_user_profile(&state.pool, user_id).await?;
    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "user.roles_changed",
        "user",
        Some(user_id),
        json!({ "roles": body.role_ids }),
    )
    .await?;
    Ok(ok(&request_id.to_string(), profile))
}

/// Administrator revoke-all-sessions for a user.
pub(super) async fn revoke_user_sessions(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(user_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("users.manage")?;
    let n = service::revoke_all_user_sessions(&state.pool, user_id, Some(auth.user_id)).await?;
    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "user.sessions_revoked",
        "user",
        Some(user_id),
        json!({ "count": n }),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "revoked": n })))
}
