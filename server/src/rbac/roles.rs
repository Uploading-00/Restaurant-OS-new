//! Role and permission-catalog routes.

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

pub(super) async fn list_roles(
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
pub(super) struct CreateRoleBody {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    permission_codes: Vec<String>,
}

pub(super) async fn create_role(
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
pub(super) struct UpdateRoleBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    permission_codes: Option<Vec<String>>,
}

pub(super) async fn update_role(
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

pub(super) async fn delete_role(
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

pub(super) async fn list_permissions(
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
