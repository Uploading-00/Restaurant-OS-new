//! Users, roles, permissions and audit-log routes (Phase 2).
//! All authorization is enforced server-side here; clients cannot grant
//! themselves anything through crafted requests.

pub mod app_type;
pub mod devices;
pub mod middleware;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};
use middleware::AuthContext;

// ---------------------------------------------------------------------------
// Users
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct UserListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
}

#[derive(Deserialize)]
struct CreateUserBody {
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
struct UpdateUserBody {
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

async fn list_users(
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

async fn get_user(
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

async fn create_user(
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

async fn update_user(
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
async fn delete_user(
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
struct SetRolesBody {
    role_ids: Vec<Uuid>,
}

/// Replace the user's role assignments atomically.
async fn set_user_roles(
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
async fn revoke_user_sessions(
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

/// Authorization cannot exceed the actor's own permission set: an account with
/// `users.manage`/`roles.manage` must not be able to mint an Owner (F-25).
async fn assert_can_grant(
    _conn: &mut sqlx::PgConnection,
    auth: &AuthContext,
    codes: &[String],
) -> ApiResult<()> {
    let missing: Vec<&str> = codes
        .iter()
        .map(String::as_str)
        .filter(|code| !auth.has(code))
        .collect();
    if !missing.is_empty() {
        return Err(ApiError::Forbidden(format!(
            "cannot grant permissions not held by the actor: {}",
            missing.join(", ")
        )));
    }
    Ok(())
}

/// Refuse an operation that would leave the installation with no active Owner.
async fn assert_not_last_owner(conn: &mut sqlx::PgConnection, user_id: Uuid) -> ApiResult<()> {
    let (target_is_owner,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM user_roles ur JOIN roles r ON r.id = ur.role_id
        WHERE ur.user_id = $1 AND r.name = 'Owner'
        "#,
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;
    if target_is_owner == 0 {
        return Ok(());
    }
    let (other_owners,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM users u
        JOIN user_roles ur ON ur.user_id = u.id
        JOIN roles r ON r.id = ur.role_id
        WHERE r.name = 'Owner' AND u.is_active AND u.deleted_at IS NULL AND u.id <> $1
        "#,
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;
    if other_owners == 0 {
        return Err(ApiError::Conflict(
            "cannot remove, deactivate or delete the last active Owner".into(),
        ));
    }
    Ok(())
}

fn validate_pin(pin: &str) -> ApiResult<()> {
    if pin.len() < 4 || pin.len() > 6 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err(ApiError::Validation("PIN must be 4-6 digits".into()));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Roles & permissions
// ---------------------------------------------------------------------------

async fn list_roles(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("roles.view")?;
    let roles: Vec<(Uuid, String, Option<String>, bool)> =
        sqlx::query_as("SELECT id, name, description, is_system FROM roles ORDER BY name")
            .fetch_all(&state.pool)
            .await
            .map_err(ApiError::from)?;

    let perms: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT rp.role_id, p.code FROM role_permissions rp
        JOIN permissions p ON p.id = rp.permission_id
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let mut by_role: std::collections::HashMap<Uuid, Vec<String>> =
        std::collections::HashMap::new();
    for (role_id, code) in perms {
        by_role.entry(role_id).or_default().push(code);
    }

    let items: Vec<serde_json::Value> = roles
        .into_iter()
        .map(|(id, name, description, is_system)| {
            let mut codes = by_role.remove(&id).unwrap_or_default();
            codes.sort();
            json!({ "id": id, "name": name, "description": description,
                    "is_system": is_system, "permissions": codes })
        })
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
struct CreateRoleBody {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    permission_codes: Vec<String>,
}

async fn create_role(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateRoleBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("roles.manage")?;
    if body.name.trim().is_empty() {
        return Err(ApiError::Validation("role name required".into()));
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    assert_can_grant(&mut tx, &auth, &body.permission_codes).await?;
    let (role_id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO roles (name, description, is_system) VALUES ($1, $2, FALSE) RETURNING id",
    )
    .bind(body.name.trim())
    .bind(&body.description)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    assign_permissions_tx(&mut tx, role_id, &body.permission_codes).await?;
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
        "role.created",
        "role",
        Some(role_id),
        json!({ "name": body.name }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": role_id, "name": body.name }),
    ))
}

#[derive(Deserialize)]
struct UpdateRoleBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    permission_codes: Option<Vec<String>>,
}

async fn update_role(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(role_id): Path<Uuid>,
    Json(body): Json<UpdateRoleBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("roles.manage")?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let existing: Option<(Uuid, bool)> =
        sqlx::query_as("SELECT id, is_system FROM roles WHERE id = $1")
            .bind(role_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    let Some((_, is_system)) = existing else {
        return Err(ApiError::NotFound("role not found".into()));
    };
    let (role_name,): (String,) = sqlx::query_as("SELECT name FROM roles WHERE id = $1")
        .bind(role_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    if is_system && body.name.is_some() && body.name.as_deref().unwrap() != "" {
        // Seeded roles may change permission sets, not their names.
        return Err(ApiError::Validation(
            "system role names cannot be changed".into(),
        ));
    }
    // The Owner role is the root of trust: its permission set is immutable.
    if role_name == "Owner" && body.permission_codes.is_some() {
        return Err(ApiError::Forbidden(
            "the Owner role's permissions cannot be modified".into(),
        ));
    }
    if let Some(codes) = &body.permission_codes {
        assert_can_grant(&mut tx, &auth, codes).await?;
    }

    sqlx::query("UPDATE roles SET name = COALESCE($2, name), description = COALESCE($3, description), updated_at = now() WHERE id = $1")
        .bind(role_id)
        .bind(body.name.as_deref().map(str::trim))
        .bind(&body.description)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    if let Some(codes) = &body.permission_codes {
        sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
            .bind(role_id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        assign_permissions_tx(&mut tx, role_id, codes).await?;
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
        "role.updated",
        "role",
        Some(role_id),
        json!({
            "role": role_name,
            "permissions": body.permission_codes,
            "name_changed": body.name,
        }),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "updated": true })))
}

async fn delete_role(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(role_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("roles.manage")?;
    let role: Option<(bool,)> = sqlx::query_as("SELECT is_system FROM roles WHERE id = $1")
        .bind(role_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let Some((is_system,)) = role else {
        return Err(ApiError::NotFound("role not found".into()));
    };
    if is_system {
        return Err(ApiError::Conflict("system roles cannot be deleted".into()));
    }
    sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(role_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "role.deleted",
        "role",
        Some(role_id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": true })))
}

async fn assign_permissions_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    role_id: Uuid,
    codes: &[String],
) -> ApiResult<()> {
    for code in codes {
        let (perm_id,): (Uuid,) = sqlx::query_as("SELECT id FROM permissions WHERE code = $1")
            .bind(code)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::Validation(format!("unknown permission {code}")))?;
        sqlx::query("INSERT INTO role_permissions (role_id, permission_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(role_id)
            .bind(perm_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
    }
    Ok(())
}

async fn list_permissions(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("roles.view")?;
    let perms: Vec<(Uuid, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, code, module, action, description FROM permissions ORDER BY module, action",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = perms
        .into_iter()
        .map(|(id, code, module, action, description)| {
            json!({ "id": id, "code": code, "module": module, "action": action, "description": description })
        })
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

// ---------------------------------------------------------------------------
// Audit log viewer (spec 14.2: searchable by user/date/source)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct AuditQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    user_id: Option<Uuid>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    since: Option<String>,
    #[serde(default)]
    until: Option<String>,
}

async fn list_audit_logs(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<AuditQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.logs")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);
    let action_pattern = q.action.as_deref().map(|s| format!("{s}%"));

    let rows: Vec<(
        Uuid,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<Uuid>,
        Option<String>,
        String,
        Option<String>,
        Option<Uuid>,
        Option<serde_json::Value>,
    )> = sqlx::query_as(
        r#"
            SELECT id, occurred_at, user_id, username, action, entity_type, entity_id, details
            FROM audit_logs
            WHERE ($1::UUID IS NULL OR user_id = $1)
              AND ($2::TEXT IS NULL OR action ILIKE $2)
              AND ($3::TIMESTAMPTZ IS NULL OR occurred_at >= $3)
              AND ($4::TIMESTAMPTZ IS NULL OR occurred_at <= $4)
            ORDER BY occurred_at DESC
            LIMIT $5 OFFSET $6
            "#,
    )
    .bind(q.user_id)
    .bind(action_pattern)
    .bind(q.since.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .bind(q.until.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM audit_logs
        WHERE ($1::UUID IS NULL OR user_id = $1)
          AND ($2::TEXT IS NULL OR action ILIKE $2)
          AND ($3::TIMESTAMPTZ IS NULL OR occurred_at >= $3)
          AND ($4::TIMESTAMPTZ IS NULL OR occurred_at <= $4)
        "#,
    )
    .bind(q.user_id)
    .bind(q.action.as_deref().map(|s| format!("{s}%")))
    .bind(q.since.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .bind(q.until.as_deref().and_then(|s| {
        chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.with_timezone(&chrono::Utc))
    }))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, occurred_at, user_id, username, action, entity_type, entity_id, details)| {
            json!({ "id": id, "occurred_at": occurred_at, "user_id": user_id, "username": username,
                    "action": action, "entity_type": entity_type, "entity_id": entity_id, "details": details })
        })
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

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users", get(list_users).post(create_user))
        .route(
            "/users/{id}",
            get(get_user).patch(update_user).delete(delete_user),
        )
        .route("/users/{id}/roles", put(set_user_roles))
        .route(
            "/users/{id}/permission-overrides",
            get(list_permission_overrides).put(set_permission_overrides),
        )
        .route("/users/{id}/revoke-sessions", post(revoke_user_sessions))
        .route("/roles", get(list_roles).post(create_role))
        .route(
            "/roles/{id}",
            axum::routing::patch(update_role).delete(delete_role),
        )
        .route("/permissions", get(list_permissions))
        .route("/audit-logs", get(list_audit_logs))
        .merge(devices::protected_router())
}

#[derive(Deserialize)]
struct OverrideEntry {
    code: String,
    granted: bool,
}

#[derive(Deserialize)]
struct SetOverridesBody {
    overrides: Vec<OverrideEntry>,
}

/// Effective per-user overrides (granted = TRUE adds, FALSE denies —
/// migration 0002). Read: users.manage or the user themself.
async fn list_permission_overrides(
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
async fn set_permission_overrides(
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

/// Device pairing route — merged into the rate-limited public router.
pub fn public_router() -> Router<AppState> {
    devices::public_router()
}
