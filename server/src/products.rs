//! Product catalog: categories, products, modifiers (Phase 3).
//! Prices are NUMERIC and always server-sourced; deletion is soft so that
//! historical order items keep their snapshots (financial-integrity skill).

use axum::extract::{Path, Query, State};
use axum::routing::{get, put};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::money::decimal_string_opt;
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Categories
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow, serde::Serialize)]
pub struct Category {
    pub id: Uuid,
    pub name: String,
    pub color: Option<String>,
    pub sort_order: i32,
    pub is_active: bool,
}

#[derive(Deserialize)]
struct CreateCategoryBody {
    name: String,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    sort_order: i32,
}

async fn list_categories(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("products.view")?;
    let rows: Vec<Category> = sqlx::query_as(
        "SELECT id, name, color, sort_order, is_active FROM categories ORDER BY sort_order, name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": rows })))
}

async fn create_category(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateCategoryBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.create")?;
    if body.name.trim().is_empty() {
        return Err(ApiError::Validation("category name required".into()));
    }
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO categories (name, color, sort_order) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(body.name.trim())
    .bind(&body.color)
    .bind(body.sort_order)
    .fetch_one(&state.pool)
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
        "category.created",
        "category",
        Some(id),
        json!({ "name": body.name }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id, "name": body.name }),
    ))
}

#[derive(Deserialize)]
struct UpdateCategoryBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    color: Option<String>,
    #[serde(default)]
    sort_order: Option<i32>,
    #[serde(default)]
    is_active: Option<bool>,
}

async fn update_category(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(category_id): Path<Uuid>,
    Json(body): Json<UpdateCategoryBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.edit")?;
    let result = sqlx::query(
        r#"
        UPDATE categories
        SET name = COALESCE($2, name), color = COALESCE($3, color),
            sort_order = COALESCE($4, sort_order), is_active = COALESCE($5, is_active),
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(category_id)
    .bind(body.name.as_deref().map(str::trim))
    .bind(&body.color)
    .bind(body.sort_order)
    .bind(body.is_active)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("category not found".into()));
    }
    Ok(ok(&request_id.to_string(), json!({ "updated": true })))
}

/// Deactivate (soft) — products keep their historical references.
async fn delete_category(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(category_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.delete")?;
    let result =
        sqlx::query("UPDATE categories SET is_active = FALSE, updated_at = now() WHERE id = $1")
            .bind(category_id)
            .execute(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("category not found".into()));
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
        "category.deactivated",
        "category",
        Some(category_id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deactivated": true })))
}

// ---------------------------------------------------------------------------
// Products
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow, serde::Serialize)]
pub struct Product {
    pub id: Uuid,
    pub category_id: Option<Uuid>,
    pub sku: String,
    pub name: String,
    pub description: Option<String>,
    #[serde(with = "crate::money::decimal_string")]
    pub price: Decimal,
    #[serde(with = "decimal_string_opt")]
    pub tax_rate: Option<Decimal>,
    pub is_active: bool,
    pub image_path: Option<String>,
    pub sort_order: i32,
}

#[derive(Deserialize)]
struct ProductQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    category_id: Option<Uuid>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    include_inactive: Option<bool>,
}

async fn list_products(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ProductQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(100).clamp(1, 200);
    let pattern = q.q.as_deref().map(|s| format!("%{s}%"));

    let rows: Vec<Product> = sqlx::query_as(
        r#"
        SELECT id, category_id, sku, name, description, price, tax_rate, is_active, image_path, sort_order
        FROM products
        WHERE deleted_at IS NULL
          AND ($1::UUID IS NULL OR category_id = $1)
          AND ($2::TEXT IS NULL OR name ILIKE $2 OR sku ILIKE $2)
          AND ($3::BOOLEAN = TRUE OR is_active = TRUE)
        ORDER BY sort_order, name
        LIMIT $4 OFFSET $5
        "#,
    )
    .bind(q.category_id)
    .bind(pattern.clone())
    .bind(q.include_inactive.unwrap_or(false))
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM products
        WHERE deleted_at IS NULL
          AND ($1::UUID IS NULL OR category_id = $1)
          AND ($2::TEXT IS NULL OR name ILIKE $2 OR sku ILIKE $2)
          AND ($3::BOOLEAN = TRUE OR is_active = TRUE)
        "#,
    )
    .bind(q.category_id)
    .bind(pattern)
    .bind(q.include_inactive.unwrap_or(false))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(ok(
        &request_id.to_string(),
        Paged {
            items: rows,
            page,
            page_size,
            total,
        },
    ))
}

#[derive(Deserialize)]
struct CreateProductBody {
    #[serde(default)]
    category_id: Option<Uuid>,
    sku: String,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(with = "crate::money::decimal_string")]
    price: Decimal,
    #[serde(default, with = "decimal_string_opt")]
    tax_rate: Option<Decimal>,
    #[serde(default)]
    sort_order: i32,
}

async fn create_product(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateProductBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.create")?;
    if body.price < Decimal::ZERO {
        return Err(ApiError::Validation("price must be >= 0".into()));
    }
    if body.name.trim().is_empty() || body.sku.trim().is_empty() {
        return Err(ApiError::Validation("sku and name are required".into()));
    }
    if let Some(rate) = body.tax_rate {
        if rate < Decimal::ZERO || rate > Decimal::ONE {
            return Err(ApiError::Validation(
                "tax_rate must be between 0 and 1".into(),
            ));
        }
    }
    let (id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO products (category_id, sku, name, description, price, tax_rate, sort_order)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        RETURNING id
        "#,
    )
    .bind(body.category_id)
    .bind(body.sku.trim())
    .bind(body.name.trim())
    .bind(&body.description)
    .bind(body.price)
    .bind(body.tax_rate)
    .bind(body.sort_order)
    .fetch_one(&state.pool)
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
        "product.created",
        "product",
        Some(id),
        json!({ "sku": body.sku, "price": body.price.to_string() }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id }),
    ))
}

async fn get_product(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(product_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.view")?;
    let product: Product = sqlx::query_as(
        r#"
        SELECT id, category_id, sku, name, description, price, tax_rate, is_active, image_path, sort_order
        FROM products WHERE id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(product_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("product not found".into()))?;

    let modifiers: Vec<(Uuid, String, Decimal, bool)> = sqlx::query_as(
        r#"
        SELECT m.id, m.name, m.price, m.is_active FROM product_modifiers pm
        JOIN modifiers m ON m.id = pm.modifier_id AND m.is_active = TRUE
        WHERE pm.product_id = $1
        ORDER BY pm.sort_order
        "#,
    )
    .bind(product_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let mods: Vec<serde_json::Value> = modifiers
        .into_iter()
        .map(|(id, name, price, is_active)| {
            json!({ "id": id, "name": name, "price": price.to_string(), "is_active": is_active })
        })
        .collect();

    Ok(ok(
        &request_id.to_string(),
        json!({ "product": product, "modifiers": mods }),
    ))
}

#[derive(Deserialize)]
struct UpdateProductBody {
    #[serde(default)]
    category_id: Option<Option<Uuid>>,
    #[serde(default)]
    sku: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, with = "decimal_string_opt")]
    price: Option<Decimal>,
    #[serde(default, with = "decimal_string_opt")]
    tax_rate: Option<Decimal>,
    #[serde(default)]
    is_active: Option<bool>,
    #[serde(default)]
    sort_order: Option<i32>,
}

async fn update_product(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(product_id): Path<Uuid>,
    Json(body): Json<UpdateProductBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.edit")?;
    if let Some(price) = body.price {
        if price < Decimal::ZERO {
            return Err(ApiError::Validation("price must be >= 0".into()));
        }
    }
    let result = sqlx::query(
        r#"
        UPDATE products SET
            category_id = COALESCE($2, category_id),
            sku = COALESCE($3, sku),
            name = COALESCE($4, name),
            description = COALESCE($5, description),
            price = COALESCE($6, price),
            tax_rate = COALESCE($7, tax_rate),
            is_active = COALESCE($8, is_active),
            sort_order = COALESCE($9, sort_order),
            updated_at = now()
        WHERE id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(product_id)
    .bind(body.category_id.flatten())
    .bind(body.sku.as_deref().map(str::trim))
    .bind(body.name.as_deref().map(str::trim))
    .bind(&body.description)
    .bind(body.price)
    .bind(body.tax_rate)
    .bind(body.is_active)
    .bind(body.sort_order)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("product not found".into()));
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
        "product.updated",
        "product",
        Some(product_id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "updated": true })))
}

async fn delete_product(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(product_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.delete")?;
    let result = sqlx::query("UPDATE products SET deleted_at = now(), is_active = FALSE, updated_at = now() WHERE id = $1 AND deleted_at IS NULL")
        .bind(product_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("product not found".into()));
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
        "product.deleted",
        "product",
        Some(product_id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "deleted": true })))
}

// ---------------------------------------------------------------------------
// Modifiers
// ---------------------------------------------------------------------------

async fn list_modifiers(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("products.view")?;
    let rows: Vec<(Uuid, String, Decimal, bool)> =
        sqlx::query_as("SELECT id, name, price, is_active FROM modifiers ORDER BY name")
            .fetch_all(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, name, price, is_active)| json!({ "id": id, "name": name, "price": price.to_string(), "is_active": is_active }))
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
struct CreateModifierBody {
    name: String,
    #[serde(default, with = "crate::money::decimal_string")]
    price: Decimal,
}

async fn create_modifier(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateModifierBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.create")?;
    if body.name.trim().is_empty() {
        return Err(ApiError::Validation("modifier name required".into()));
    }
    let (id,): (Uuid,) =
        sqlx::query_as("INSERT INTO modifiers (name, price) VALUES ($1, $2) RETURNING id")
            .bind(body.name.trim())
            .bind(body.price)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id }),
    ))
}

#[derive(Deserialize)]
struct SetProductModifiersBody {
    modifier_ids: Vec<Uuid>,
}

async fn set_product_modifiers(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(product_id): Path<Uuid>,
    Json(body): Json<SetProductModifiersBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.edit")?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    sqlx::query("DELETE FROM product_modifiers WHERE product_id = $1")
        .bind(product_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    for (i, modifier_id) in body.modifier_ids.iter().enumerate() {
        sqlx::query("INSERT INTO product_modifiers (product_id, modifier_id, sort_order) VALUES ($1, $2, $3)")
            .bind(product_id)
            .bind(modifier_id)
            .bind(i as i32)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    }
    tx.commit().await.map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "updated": true })))
}

async fn update_modifier(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(modifier_id): Path<Uuid>,
    Json(body): Json<CreateModifierBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.edit")?;
    let result =
        sqlx::query("UPDATE modifiers SET name = $2, price = $3, updated_at = now() WHERE id = $1")
            .bind(modifier_id)
            .bind(body.name.trim())
            .bind(body.price)
            .execute(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("modifier not found".into()));
    }
    Ok(ok(&request_id.to_string(), json!({ "updated": true })))
}

async fn delete_modifier(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(modifier_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("products.edit")?;
    let result =
        sqlx::query("UPDATE modifiers SET is_active = FALSE, updated_at = now() WHERE id = $1")
            .bind(modifier_id)
            .execute(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("modifier not found".into()));
    }
    Ok(ok(&request_id.to_string(), json!({ "deactivated": true })))
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/categories", get(list_categories).post(create_category))
        .route(
            "/categories/{id}",
            axum::routing::patch(update_category).delete(delete_category),
        )
        .route("/products", get(list_products).post(create_product))
        .route(
            "/products/{id}",
            get(get_product)
                .patch(update_product)
                .delete(delete_product),
        )
        .route("/products/{id}/modifiers", put(set_product_modifiers))
        .route("/modifiers", get(list_modifiers).post(create_modifier))
        .route(
            "/modifiers/{id}",
            axum::routing::patch(update_modifier).delete(delete_modifier),
        )
}
