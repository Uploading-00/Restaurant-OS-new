//! Employee records (Phase 7, spec 21.7). An employee MAY be linked to a login
//! account; the authentication identity stays in `users` and is never
//! duplicated here. Split out of `hr`.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::record;
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

use super::common::{audit_actor, clean_optional, require_name};

#[derive(sqlx::FromRow, serde::Serialize)]
struct EmployeeRow {
    id: Uuid,
    employee_number: i64,
    full_name: String,
    phone: Option<String>,
    email: Option<String>,
    position: Option<String>,
    hire_date: Option<chrono::NaiveDate>,
    user_id: Option<Uuid>,
    username: Option<String>,
    notes: Option<String>,
    is_active: bool,
    created_at: chrono::DateTime<chrono::Utc>,
}

const EMPLOYEE_SELECT: &str = r#"
    SELECT e.id, e.employee_number, e.full_name, e.phone, e.email, e.position,
           e.hire_date, e.user_id, u.username, e.notes, e.is_active, e.created_at
    FROM employees e
    LEFT JOIN users u ON u.id = e.user_id
"#;

async fn load_employee(pool: &sqlx::PgPool, id: Uuid) -> ApiResult<EmployeeRow> {
    let sql = format!("{EMPLOYEE_SELECT} WHERE e.id = $1 AND e.deleted_at IS NULL");
    sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("employee not found".into()))
}

#[derive(Deserialize)]
pub(super) struct EmployeeListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
}

pub(super) async fn list_employees(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<EmployeeListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("employees.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);
    let pattern = q.q.as_deref().map(|s| format!("%{}%", s.trim()));

    let sql = format!(
        "{EMPLOYEE_SELECT}
         WHERE e.deleted_at IS NULL
           AND ($1::TEXT IS NULL OR e.full_name ILIKE $1 OR e.phone ILIKE $1 OR e.position ILIKE $1)
         ORDER BY e.employee_number DESC
         LIMIT $2 OFFSET $3"
    );
    let items: Vec<EmployeeRow> = sqlx::query_as(&sql)
        .bind(pattern.clone())
        .bind(page_size)
        .bind((page - 1) * page_size)
        .fetch_all(&state.pool)
        .await
        .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM employees e
        WHERE e.deleted_at IS NULL
          AND ($1::TEXT IS NULL OR e.full_name ILIKE $1 OR e.phone ILIKE $1 OR e.position ILIKE $1)
        "#,
    )
    .bind(pattern)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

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

#[derive(Deserialize)]
pub(super) struct CreateEmployeeBody {
    full_name: String,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    position: Option<String>,
    #[serde(default)]
    hire_date: Option<chrono::NaiveDate>,
    #[serde(default)]
    notes: Option<String>,
    /// Optional link to an existing login account.
    #[serde(default)]
    user_id: Option<Uuid>,
}

pub(super) async fn create_employee(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateEmployeeBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("employees.manage")?;
    let full_name = require_name(&body.full_name, "full_name")?;

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    if let Some(user_id) = body.user_id {
        ensure_linkable_user(&mut tx, user_id).await?;
    }

    let (id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO employees (full_name, phone, email, position, hire_date, notes, user_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING id
        "#,
    )
    .bind(&full_name)
    .bind(clean_optional(body.phone))
    .bind(clean_optional(body.email))
    .bind(clean_optional(body.position))
    .bind(body.hire_date)
    .bind(clean_optional(body.notes))
    .bind(body.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "employee.created",
        "employee",
        Some(id),
        json!({ "full_name": full_name, "user_id": body.user_id }),
    )
    .await?;

    let employee = load_employee(&state.pool, id).await?;
    Ok(crate::response::created(&request_id.to_string(), employee))
}

#[derive(Deserialize)]
pub(super) struct UpdateEmployeeBody {
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    position: Option<String>,
    #[serde(default)]
    hire_date: Option<chrono::NaiveDate>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default)]
    user_id: Option<Uuid>,
    #[serde(default)]
    clear_user: Option<bool>,
}

pub(super) async fn update_employee(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateEmployeeBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("employees.manage")?;

    let full_name = match body.full_name.as_deref() {
        Some(name) => Some(require_name(name, "full_name")?),
        None => None,
    };

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let existing: Option<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, user_id FROM employees WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let Some((_, current_user_id)) = existing else {
        return Err(ApiError::NotFound("employee not found".into()));
    };

    sqlx::query(
        r#"
        UPDATE employees SET
            full_name = COALESCE($2, full_name),
            phone = COALESCE($3, phone),
            email = COALESCE($4, email),
            position = COALESCE($5, position),
            hire_date = COALESCE($6, hire_date),
            notes = COALESCE($7, notes),
            is_active = COALESCE($8, is_active),
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(&full_name)
    .bind(clean_optional(body.phone))
    .bind(clean_optional(body.email))
    .bind(clean_optional(body.position))
    .bind(body.hire_date)
    .bind(clean_optional(body.notes))
    .bind(body.is_active)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    // Account link is a security-adjacent relation: validate + audit it.
    if body.clear_user == Some(true) {
        sqlx::query("UPDATE employees SET user_id = NULL, updated_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    } else if let Some(user_id) = body.user_id {
        if Some(user_id) != current_user_id {
            ensure_linkable_user(&mut tx, user_id).await?;
            sqlx::query("UPDATE employees SET user_id = $2, updated_at = now() WHERE id = $1")
                .bind(id)
                .bind(user_id)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        }
    }

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "employee.updated",
        "employee",
        Some(id),
        json!({ "is_active": body.is_active, "user_id": body.user_id, "clear_user": body.clear_user }),
    )
    .await?;

    let employee = load_employee(&state.pool, id).await?;
    Ok(ok(&request_id.to_string(), employee))
}

pub(super) async fn delete_employee(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("employees.manage")?;
    let result = sqlx::query(
        "UPDATE employees SET deleted_at = now(), is_active = FALSE, updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("employee not found".into()));
    }

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "employee.deleted",
        "employee",
        Some(id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": true })))
}

/// The linked account must exist and must not back another active employee.
async fn ensure_linkable_user(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
) -> ApiResult<()> {
    let user: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
    if user.is_none() {
        return Err(ApiError::Validation("user account not found".into()));
    }
    let linked: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM employees WHERE user_id = $1 AND deleted_at IS NULL")
            .bind(user_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(ApiError::from)?;
    if linked.is_some() {
        return Err(ApiError::Conflict(
            "this account is already linked to an employee".into(),
        ));
    }
    Ok(())
}
