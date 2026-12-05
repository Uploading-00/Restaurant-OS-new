//! Customer profiles (Phase 7, spec 21.7): a basic record only — loyalty
//! points are out of scope (spec 24), so no balance/points field exists.
//! Split out of `hr`.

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
struct CustomerRow {
    id: Uuid,
    full_name: String,
    phone: Option<String>,
    email: Option<String>,
    notes: Option<String>,
    is_active: bool,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
}

const CUSTOMER_SELECT: &str = r#"
    SELECT id, full_name, phone, email, notes, is_active, created_at, updated_at
    FROM customers
"#;

async fn load_customer(pool: &sqlx::PgPool, id: Uuid) -> ApiResult<CustomerRow> {
    let sql = format!("{CUSTOMER_SELECT} WHERE id = $1 AND deleted_at IS NULL");
    sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("customer not found".into()))
}

#[derive(Deserialize)]
pub(super) struct CustomerListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
}

pub(super) async fn list_customers(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<CustomerListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("customers.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);
    let pattern = q.q.as_deref().map(|s| format!("%{}%", s.trim()));

    let sql = format!(
        "{CUSTOMER_SELECT}
         WHERE deleted_at IS NULL
           AND ($1::TEXT IS NULL OR full_name ILIKE $1 OR phone ILIKE $1 OR email ILIKE $1)
         ORDER BY created_at DESC
         LIMIT $2 OFFSET $3"
    );
    let items: Vec<CustomerRow> = sqlx::query_as(&sql)
        .bind(pattern.clone())
        .bind(page_size)
        .bind((page - 1) * page_size)
        .fetch_all(&state.pool)
        .await
        .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM customers
        WHERE deleted_at IS NULL
          AND ($1::TEXT IS NULL OR full_name ILIKE $1 OR phone ILIKE $1 OR email ILIKE $1)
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

pub(super) async fn get_customer(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("customers.view")?;
    let customer = load_customer(&state.pool, id).await?;
    Ok(ok(&request_id.to_string(), customer))
}

#[derive(Deserialize)]
pub(super) struct CreateCustomerBody {
    full_name: String,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    notes: Option<String>,
}

pub(super) async fn create_customer(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateCustomerBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("customers.manage")?;
    let full_name = require_name(&body.full_name, "full_name")?;
    let phone = clean_optional(body.phone);
    ensure_phone_free(&state.pool, phone.as_deref(), None).await?;

    let (id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO customers (full_name, phone, email, notes)
        VALUES ($1, $2, $3, $4)
        RETURNING id
        "#,
    )
    .bind(&full_name)
    .bind(&phone)
    .bind(clean_optional(body.email))
    .bind(clean_optional(body.notes))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "customer.created",
        "customer",
        Some(id),
        json!({ "full_name": full_name }),
    )
    .await?;

    let customer = load_customer(&state.pool, id).await?;
    Ok(crate::response::created(&request_id.to_string(), customer))
}

#[derive(Deserialize)]
pub(super) struct UpdateCustomerBody {
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    is_active: Option<bool>,
}

pub(super) async fn update_customer(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateCustomerBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("customers.manage")?;

    let full_name = match body.full_name.as_deref() {
        Some(name) => Some(require_name(name, "full_name")?),
        None => None,
    };
    let phone = clean_optional(body.phone);
    if phone.is_some() {
        ensure_phone_free(&state.pool, phone.as_deref(), Some(id)).await?;
    }

    let result = sqlx::query(
        r#"
        UPDATE customers SET
            full_name = COALESCE($2, full_name),
            phone = COALESCE($3, phone),
            email = COALESCE($4, email),
            notes = COALESCE($5, notes),
            is_active = COALESCE($6, is_active),
            updated_at = now()
        WHERE id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(id)
    .bind(&full_name)
    .bind(&phone)
    .bind(clean_optional(body.email))
    .bind(clean_optional(body.notes))
    .bind(body.is_active)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("customer not found".into()));
    }

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "customer.updated",
        "customer",
        Some(id),
        json!({ "is_active": body.is_active }),
    )
    .await?;

    let customer = load_customer(&state.pool, id).await?;
    Ok(ok(&request_id.to_string(), customer))
}

pub(super) async fn delete_customer(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("customers.manage")?;
    let result = sqlx::query(
        "UPDATE customers SET deleted_at = now(), is_active = FALSE, updated_at = now() WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("customer not found".into()));
    }

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "customer.deleted",
        "customer",
        Some(id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": true })))
}

async fn ensure_phone_free(
    pool: &sqlx::PgPool,
    phone: Option<&str>,
    exclude: Option<Uuid>,
) -> ApiResult<()> {
    let Some(phone) = phone else { return Ok(()) };
    let existing: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM customers WHERE lower(phone) = lower($1) AND deleted_at IS NULL AND ($2::UUID IS NULL OR id <> $2)",
    )
    .bind(phone)
    .bind(exclude)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;
    if existing.is_some() {
        return Err(ApiError::Conflict(
            "a customer with this phone already exists".into(),
        ));
    }
    Ok(())
}
