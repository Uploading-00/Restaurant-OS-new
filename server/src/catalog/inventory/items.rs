//! Inventory items: create, update, recount, waste and the item list.

use axum::extract::{Path, Query, State};
use axum::Json;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::record;
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

use super::actor;
use super::ledger::{post_movement_in, resolve_warehouse};

#[derive(Deserialize)]
pub(super) struct ItemBody {
    sku: String,
    name: String,
    unit: String,
    #[serde(default, with = "crate::money::decimal_string")]
    reorder_level: Decimal,
    #[serde(default, with = "crate::money::decimal_string")]
    cost_per_unit: Decimal,
    #[serde(default, with = "crate::money::decimal_string")]
    opening_qty: Decimal,
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    is_active: Option<bool>,
}

#[derive(Deserialize)]
pub(super) struct AdjustBody {
    /// Absolute counted quantity in the warehouse — the ledger records the
    /// signed delta against that warehouse's level.
    counted_qty: Decimal,
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    low_only: Option<bool>,
}

pub(super) async fn create_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<ItemBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.manage")?;
    if !["g", "kg", "ml", "l", "pcs"].contains(&body.unit.as_str()) {
        return Err(ApiError::Validation("unit must be g|kg|ml|l|pcs".into()));
    }
    if body.sku.trim().is_empty() || body.name.trim().is_empty() {
        return Err(ApiError::Validation("sku and name are required".into()));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let warehouse_id = resolve_warehouse(&mut tx, body.warehouse_id).await?;
    let id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO inventory_items (sku, name, unit, reorder_level, cost_per_unit, current_qty, is_active)
        VALUES ($1, $2, $3, $4, $5, 0, COALESCE($6, TRUE))
        RETURNING id
        "#,
    )
    .bind(body.sku.trim())
    .bind(body.name.trim())
    .bind(&body.unit)
    .bind(body.reorder_level)
    .bind(body.cost_per_unit)
    .bind(body.is_active)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    if body.opening_qty != Decimal::ZERO {
        post_movement_in(
            &mut tx,
            warehouse_id,
            id,
            "in",
            body.opening_qty,
            Some(body.cost_per_unit),
            "manual",
            None,
            Some("opening balance"),
            Some(auth.user_id),
        )
        .await?;
    }
    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "inventory.item_created",
        "inventory_item",
        Some(id),
        json!({ "sku": body.sku, "unit": body.unit, "warehouse_id": warehouse_id }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "inventory.updated",
        request_id,
        json!({ "item_id": id }),
    ));
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id }),
    ))
}

#[derive(Deserialize)]
pub(super) struct UpdateBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, with = "crate::money::decimal_string_opt")]
    reorder_level: Option<Decimal>,
    #[serde(default, with = "crate::money::decimal_string_opt")]
    cost_per_unit: Option<Decimal>,
    #[serde(default)]
    is_active: Option<bool>,
}

pub(super) async fn update_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(item_id): Path<Uuid>,
    Json(body): Json<UpdateBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.manage")?;

    let result = sqlx::query(
        r#"
        UPDATE inventory_items SET
            name = COALESCE($2, name),
            reorder_level = COALESCE($3, reorder_level),
            cost_per_unit = COALESCE($4, cost_per_unit),
            is_active = COALESCE($5, is_active),
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(item_id)
    .bind(&body.name)
    .bind(body.reorder_level)
    .bind(body.cost_per_unit)
    .bind(body.is_active)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("inventory item not found".into()));
    }

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "inventory.item_updated",
        "inventory_item",
        Some(item_id),
        json!({ "name": body.name }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "inventory.updated",
        request_id,
        json!({ "item_id": item_id }),
    ));
    Ok(ok(&request_id.to_string(), json!({ "id": item_id })))
}

/// Count reconciliation: post the signed delta to bring the balance to the
/// counted quantity (ref_type `recount`).
pub(super) async fn adjust_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(item_id): Path<Uuid>,
    Json(body): Json<AdjustBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.manage")?;
    if body.counted_qty < Decimal::ZERO {
        return Err(ApiError::Validation(
            "counted_qty cannot be negative".into(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM inventory_items WHERE id = $1)")
            .bind(item_id)
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if !exists {
        return Err(ApiError::NotFound("inventory item not found".into()));
    }
    let warehouse_id = resolve_warehouse(&mut tx, body.warehouse_id).await?;
    let current: Decimal = sqlx::query_scalar(
        "SELECT quantity FROM stock_levels WHERE warehouse_id = $1 AND inventory_item_id = $2 FOR UPDATE",
    )
    .bind(warehouse_id)
    .bind(item_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?
    .unwrap_or(Decimal::ZERO);

    let delta = body.counted_qty - current;
    post_movement_in(
        &mut tx,
        warehouse_id,
        item_id,
        "adjust",
        delta,
        None,
        "recount",
        None,
        body.note.as_deref(),
        Some(auth.user_id),
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "inventory.recount",
        "inventory_item",
        Some(item_id),
        json!({
            "from": current.to_string(),
            "to": body.counted_qty.to_string(),
            "warehouse_id": warehouse_id
        }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "inventory.updated",
        request_id,
        json!({ "item_id": item_id }),
    ));
    if delta != Decimal::ZERO {
        state.hub.publish(crate::events::Event::new(
            "inventory.low_stock",
            request_id,
            json!({ "item_id": item_id, "delta": delta.to_string() }),
        ));
    }
    Ok(ok(
        &request_id.to_string(),
        json!({
            "id": item_id,
            "delta": delta.to_string(),
            "warehouse_id": warehouse_id
        }),
    ))
}

#[derive(Deserialize)]
pub(super) struct WasteBody {
    quantity: Decimal,
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    note: Option<String>,
}

/// Write-off / waste: an `out` movement that never references an order.
pub(super) async fn waste_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(item_id): Path<Uuid>,
    Json(body): Json<WasteBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.manage")?;
    if body.quantity <= Decimal::ZERO {
        return Err(ApiError::Validation("quantity must be positive".into()));
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let warehouse_id = resolve_warehouse(&mut tx, body.warehouse_id).await?;
    post_movement_in(
        &mut tx,
        warehouse_id,
        item_id,
        "out",
        body.quantity,
        None,
        "waste",
        None,
        body.note.as_deref(),
        Some(auth.user_id),
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "inventory.waste",
        "inventory_item",
        Some(item_id),
        json!({ "qty": body.quantity.to_string(), "warehouse_id": warehouse_id }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "inventory.updated",
        request_id,
        json!({ "item_id": item_id }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": item_id, "wasted": body.quantity.to_string() }),
    ))
}

pub(super) async fn list_items(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);
    let pattern = q.q.as_deref().map(|s| format!("%{}%", s.trim()));

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*) FROM inventory_items
        WHERE ($1::text IS NULL OR name ILIKE $1 OR sku ILIKE $1)
          AND ($2::bool IS NULL OR ($2 AND current_qty <= reorder_level))
        "#,
    )
    .bind(&pattern)
    .bind(q.low_only)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        sku: String,
        name: String,
        unit: String,
        current_qty: Decimal,
        reorder_level: Decimal,
        cost_per_unit: Decimal,
        is_active: bool,
        updated_at: chrono::DateTime<chrono::Utc>,
    }
    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT id, sku, name, unit, current_qty, reorder_level, cost_per_unit, is_active, updated_at
        FROM inventory_items
        WHERE ($1::text IS NULL OR name ILIKE $1 OR sku ILIKE $1)
          AND ($2::bool IS NULL OR ($2 AND current_qty <= reorder_level))
        ORDER BY name LIMIT $3 OFFSET $4
        "#,
    )
    .bind(&pattern)
    .bind(q.low_only)
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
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
