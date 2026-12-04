//! Inventory (Phase 5): items, ingredient links, stock movements.
//!
//! Every balance change is a ledger row (`stock_movements`); `current_qty`
//! is maintained transactionally. Order completion deducts ingredients in
//! the same transaction (order-workflows + inventory skills); a shortfall
//! does NOT block service (D-11) — the balance may go negative and an
//! `inventory.low_stock` event warns the UI.
//!
//! Stock is warehouse-scoped (migration 0012): each movement names the
//! warehouse it happened in and updates that warehouse's `stock_levels` row.
//! `inventory_items.current_qty` remains the global total so existing
//! reports and low-stock alerts keep working; the invariant
//! `current_qty = SUM(stock_levels.quantity)` is maintained in the same
//! transaction as every movement.

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Core ledger helpers (shared with purchasing + orders consumption)
// ---------------------------------------------------------------------------

/// The default warehouse (`warehouses.is_default`).
pub async fn default_warehouse_id(tx: &mut sqlx::PgConnection) -> ApiResult<Uuid> {
    sqlx::query_scalar("SELECT id FROM warehouses WHERE is_default LIMIT 1")
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)
}

/// Resolve an optional client-supplied warehouse: `None` means the default,
/// an explicit id must exist and be active.
pub async fn resolve_warehouse(
    tx: &mut sqlx::PgConnection,
    requested: Option<Uuid>,
) -> ApiResult<Uuid> {
    match requested {
        None => default_warehouse_id(tx).await,
        Some(id) => {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM warehouses WHERE id = $1 AND is_active)",
            )
            .bind(id)
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::from)?;
            if !exists {
                return Err(ApiError::Validation("unknown or inactive warehouse".into()));
            }
            Ok(id)
        }
    }
}

/// Signed delta: `in` positive, `out` negative, `adjust` as given, booked
/// into the default warehouse (callers that know the warehouse use
/// [`post_movement_in`]).
pub async fn post_movement(
    tx: &mut sqlx::PgConnection,
    item_id: Uuid,
    direction: &str,
    quantity: Decimal,
    unit_cost: Option<Decimal>,
    ref_type: &str,
    ref_id: Option<Uuid>,
    note: Option<&str>,
    user_id: Option<Uuid>,
) -> ApiResult<()> {
    let warehouse_id = default_warehouse_id(&mut *tx).await?;
    post_movement_in(
        tx,
        warehouse_id,
        item_id,
        direction,
        quantity,
        unit_cost,
        ref_type,
        ref_id,
        note,
        user_id,
    )
    .await
}

/// Warehouse-scoped movement: writes the ledger row, the warehouse level and
/// the item's global total together.
#[allow(clippy::too_many_arguments)]
pub async fn post_movement_in(
    tx: &mut sqlx::PgConnection,
    warehouse_id: Uuid,
    item_id: Uuid,
    direction: &str,
    quantity: Decimal,
    unit_cost: Option<Decimal>,
    ref_type: &str,
    ref_id: Option<Uuid>,
    note: Option<&str>,
    user_id: Option<Uuid>,
) -> ApiResult<()> {
    let signed = match direction {
        "in" => quantity,
        "out" => -quantity,
        _ => quantity, // adjust: caller passes the signed delta
    };
    if signed == Decimal::ZERO {
        return Ok(());
    }

    sqlx::query(
        r#"
        INSERT INTO stock_movements
            (warehouse_id, inventory_item_id, direction, quantity, unit_cost, ref_type, ref_id, note, user_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        "#,
    )
    .bind(warehouse_id)
    .bind(item_id)
    .bind(direction)
    .bind(signed)
    .bind(unit_cost)
    .bind(ref_type)
    .bind(ref_id)
    .bind(note)
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    sqlx::query("UPDATE inventory_items SET current_qty = current_qty + $2, updated_at = now() WHERE id = $1")
        .bind(item_id)
        .bind(signed)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    sqlx::query(
        r#"
        INSERT INTO stock_levels (warehouse_id, inventory_item_id, quantity)
        VALUES ($1, $2, $3)
        ON CONFLICT (warehouse_id, inventory_item_id)
        DO UPDATE SET quantity = stock_levels.quantity + EXCLUDED.quantity, updated_at = now()
        "#,
    )
    .bind(warehouse_id)
    .bind(item_id)
    .bind(signed)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    Ok(())
}

/// Reverse every ingredient movement previously booked for an order. Used
/// when an invoice is cancelled: a refunded sale must not keep consuming
/// stock (F-18). Idempotent — a second reversal finds a net of zero.
pub async fn reverse_for_order(
    tx: &mut sqlx::PgConnection,
    order_id: Uuid,
    user_id: Uuid,
) -> ApiResult<()> {
    let rows: Vec<(Uuid, Decimal)> = sqlx::query_as(
        r#"
        SELECT inventory_item_id, COALESCE(SUM(quantity), 0) AS net
        FROM stock_movements
        WHERE ref_type = 'order' AND ref_id = $1
        GROUP BY inventory_item_id
        "#,
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    for (item_id, net) in rows {
        if net < Decimal::ZERO {
            post_movement(
                tx,
                item_id,
                "in",
                -net,
                None,
                "order",
                Some(order_id),
                Some("invoice cancellation"),
                Some(user_id),
            )
            .await?;
        }
    }
    Ok(())
}

/// Consume the ingredients of completed order items. Runs inside the
/// caller's transaction (same tx as the order completion). Returns the
/// items that fell below zero (low-stock warnings, D-11).
pub async fn consume_for_order(
    tx: &mut sqlx::PgConnection,
    order_id: Uuid,
    user_id: Uuid,
) -> ApiResult<Vec<String>> {
    #[derive(sqlx::FromRow)]
    struct Need {
        inventory_item_id: Uuid,
        item_name: String,
        total_qty: Decimal,
    }
    let needs: Vec<Need> = sqlx::query_as(
        r#"
        SELECT pi.inventory_item_id, ii.name AS item_name,
               SUM(pi.quantity * oi.quantity) AS total_qty
        FROM order_items oi
        JOIN product_ingredients pi ON pi.product_id = oi.product_id
        JOIN inventory_items ii ON ii.id = pi.inventory_item_id
        WHERE oi.order_id = $1 AND oi.status <> 'void'
        GROUP BY pi.inventory_item_id, ii.name
        "#,
    )
    .bind(order_id)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    let mut low: Vec<String> = Vec::new();
    for need in needs {
        let before: Decimal =
            sqlx::query_scalar("SELECT current_qty FROM inventory_items WHERE id = $1")
                .bind(need.inventory_item_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::from)?;

        post_movement(
            tx,
            need.inventory_item_id,
            "out",
            need.total_qty,
            None,
            "order",
            Some(order_id),
            Some("order completion"),
            Some(user_id),
        )
        .await?;

        if before - need.total_qty <= Decimal::ZERO {
            low.push(need.item_name);
        }
    }
    Ok(low)
}

// ---------------------------------------------------------------------------
// Handlers — items
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ItemBody {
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
struct AdjustBody {
    /// Absolute counted quantity in the warehouse — the ledger records the
    /// signed delta against that warehouse's level.
    counted_qty: Decimal,
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    note: Option<String>,
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    q: Option<String>,
    #[serde(default)]
    low_only: Option<bool>,
}

async fn create_item(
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
struct UpdateBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, with = "crate::money::decimal_string_opt")]
    reorder_level: Option<Decimal>,
    #[serde(default, with = "crate::money::decimal_string_opt")]
    cost_per_unit: Option<Decimal>,
    #[serde(default)]
    is_active: Option<bool>,
}

async fn update_item(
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
async fn adjust_item(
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
struct WasteBody {
    quantity: Decimal,
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    note: Option<String>,
}

/// Write-off / waste: an `out` movement that never references an order.
async fn waste_item(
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

fn actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

async fn list_items(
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

#[derive(Deserialize)]
struct MovementsQuery {
    #[serde(default)]
    item_id: Option<Uuid>,
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

async fn list_movements(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<MovementsQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);

    let total: i64 = sqlx::query_scalar(
        r#"
        SELECT count(*) FROM stock_movements
        WHERE ($1::uuid IS NULL OR inventory_item_id = $1)
          AND ($2::uuid IS NULL OR warehouse_id = $2)
        "#,
    )
    .bind(q.item_id)
    .bind(q.warehouse_id)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        warehouse_id: Uuid,
        inventory_item_id: Uuid,
        direction: String,
        quantity: Decimal,
        unit_cost: Option<Decimal>,
        ref_type: String,
        ref_id: Option<Uuid>,
        note: Option<String>,
        created_at: chrono::DateTime<chrono::Utc>,
    }
    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT id, warehouse_id, inventory_item_id, direction, quantity, unit_cost,
               ref_type, ref_id, note, created_at
        FROM stock_movements
        WHERE ($1::uuid IS NULL OR inventory_item_id = $1)
          AND ($2::uuid IS NULL OR warehouse_id = $2)
        ORDER BY created_at DESC LIMIT $3 OFFSET $4
        "#,
    )
    .bind(q.item_id)
    .bind(q.warehouse_id)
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

// ---------------------------------------------------------------------------
// Handlers — product ingredient links
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct IngredientLink {
    inventory_item_id: Uuid,
    quantity: Decimal,
}

#[derive(Deserialize)]
struct IngredientsBody {
    links: Vec<IngredientLink>,
}

async fn set_product_ingredients(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(product_id): Path<Uuid>,
    Json(body): Json<IngredientsBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.manage")?;

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    sqlx::query("DELETE FROM product_ingredients WHERE product_id = $1")
        .bind(product_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    for link in &body.links {
        if link.quantity <= Decimal::ZERO {
            return Err(ApiError::Validation(
                "ingredient quantity must be positive".into(),
            ));
        }
        sqlx::query(
            "INSERT INTO product_ingredients (product_id, inventory_item_id, quantity) VALUES ($1, $2, $3)",
        )
        .bind(product_id)
        .bind(link.inventory_item_id)
        .bind(link.quantity)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }
    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "inventory.ingredients_set",
        "product",
        Some(product_id),
        json!({ "count": body.links.len() }),
    )
    .await?;
    Ok(ok(
        &request_id.to_string(),
        json!({ "product_id": product_id, "count": body.links.len() }),
    ))
}

async fn get_product_ingredients(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(product_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.view")?;
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        inventory_item_id: Uuid,
        item_name: String,
        unit: String,
        quantity: Decimal,
    }
    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT pi.inventory_item_id, ii.name AS item_name, ii.unit, pi.quantity
        FROM product_ingredients pi
        JOIN inventory_items ii ON ii.id = pi.inventory_item_id
        WHERE pi.product_id = $1
        ORDER BY ii.name
        "#,
    )
    .bind(product_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

// ---------------------------------------------------------------------------
// Handlers — warehouses and transfers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct WarehouseBody {
    code: String,
    name: String,
}

async fn list_warehouses(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.view")?;
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        code: String,
        name: String,
        is_default: bool,
        is_active: bool,
        item_count: i64,
    }
    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT w.id, w.code, w.name, w.is_default, w.is_active,
               (SELECT count(*) FROM stock_levels sl
                WHERE sl.warehouse_id = w.id AND sl.quantity <> 0)::bigint AS item_count
        FROM warehouses w
        ORDER BY w.is_default DESC, w.name
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

async fn create_warehouse(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<WarehouseBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.manage")?;
    let code = body.code.trim().to_uppercase();
    let name = body.name.trim().to_string();
    if code.is_empty() || name.is_empty() {
        return Err(ApiError::Validation("code and name are required".into()));
    }

    let id: Uuid =
        sqlx::query_scalar("INSERT INTO warehouses (code, name) VALUES ($1, $2) RETURNING id")
            .bind(&code)
            .bind(&name)
            .fetch_one(&state.pool)
            .await
            .map_err(|e| match &e {
                sqlx::Error::Database(db) if db.is_unique_violation() => {
                    ApiError::Conflict(format!("warehouse code {code} already exists"))
                }
                _ => ApiError::from(e),
            })?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "inventory.warehouse_created",
        "warehouse",
        Some(id),
        json!({ "code": code, "name": name }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id, "code": code, "name": name }),
    ))
}

/// Per-warehouse balance for one item (the global total is `current_qty`).
async fn item_stock(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(item_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.view")?;
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        warehouse_id: Uuid,
        code: String,
        name: String,
        is_default: bool,
        /// Text keeps the NUMERIC(14,3) scale even for zero balances.
        quantity: String,
    }
    let levels: Vec<Row> = sqlx::query_as(
        r#"
        SELECT w.id AS warehouse_id, w.code, w.name, w.is_default,
               COALESCE(sl.quantity, 0::numeric(14, 3))::text AS quantity
        FROM warehouses w
        LEFT JOIN stock_levels sl
               ON sl.warehouse_id = w.id AND sl.inventory_item_id = $1
        ORDER BY w.is_default DESC, w.name
        "#,
    )
    .bind(item_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let total: String =
        sqlx::query_scalar("SELECT current_qty::text FROM inventory_items WHERE id = $1")
            .bind(item_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::NotFound("inventory item not found".into()))?;
    Ok(ok(
        &request_id.to_string(),
        json!({ "total": total, "warehouses": levels }),
    ))
}

#[derive(Deserialize)]
struct TransferBody {
    inventory_item_id: Uuid,
    from_warehouse_id: Uuid,
    to_warehouse_id: Uuid,
    #[serde(with = "crate::money::decimal_string")]
    quantity: Decimal,
    #[serde(default)]
    note: Option<String>,
}

/// Move stock between warehouses. Two movements share one `ref_id`, so the
/// pair is traceable as a single transfer. Unlike a sale (D-11), a transfer
/// cannot ship stock the source warehouse does not hold.
async fn transfer_stock(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<TransferBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("inventory.manage")?;
    if body.from_warehouse_id == body.to_warehouse_id {
        return Err(ApiError::Validation(
            "source and destination warehouses must differ".into(),
        ));
    }
    if body.quantity <= Decimal::ZERO {
        return Err(ApiError::Validation("quantity must be positive".into()));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    for warehouse_id in [body.from_warehouse_id, body.to_warehouse_id] {
        let active: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM warehouses WHERE id = $1 AND is_active)",
        )
        .bind(warehouse_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        if !active {
            return Err(ApiError::Validation("unknown or inactive warehouse".into()));
        }
    }

    let available: Decimal = sqlx::query_scalar(
        "SELECT quantity FROM stock_levels WHERE warehouse_id = $1 AND inventory_item_id = $2 FOR UPDATE",
    )
    .bind(body.from_warehouse_id)
    .bind(body.inventory_item_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?
    .unwrap_or(Decimal::ZERO);
    if available < body.quantity {
        return Err(ApiError::Validation(format!(
            "insufficient stock in the source warehouse: available {available}"
        )));
    }

    let transfer_id = Uuid::new_v4();
    let note = body.note.as_deref().unwrap_or("warehouse transfer");
    post_movement_in(
        &mut tx,
        body.from_warehouse_id,
        body.inventory_item_id,
        "out",
        body.quantity,
        None,
        "transfer",
        Some(transfer_id),
        Some(note),
        Some(auth.user_id),
    )
    .await?;
    post_movement_in(
        &mut tx,
        body.to_warehouse_id,
        body.inventory_item_id,
        "in",
        body.quantity,
        None,
        "transfer",
        Some(transfer_id),
        Some(note),
        Some(auth.user_id),
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "inventory.transferred",
        "inventory_item",
        Some(body.inventory_item_id),
        json!({
            "transfer_id": transfer_id,
            "from": body.from_warehouse_id,
            "to": body.to_warehouse_id,
            "qty": body.quantity.to_string()
        }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "inventory.updated",
        request_id,
        json!({ "item_id": body.inventory_item_id }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({
            "transfer_id": transfer_id,
            "quantity": body.quantity.to_string()
        }),
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/inventory", post(create_item).get(list_items))
        .route("/inventory/{id}", axum::routing::patch(update_item))
        .route("/inventory/{id}/adjust", post(adjust_item))
        .route("/inventory/{id}/waste", post(waste_item))
        .route("/inventory/{id}/stock", get(item_stock))
        .route("/inventory/movements", get(list_movements))
        .route("/inventory/transfers", post(transfer_stock))
        .route("/warehouses", post(create_warehouse).get(list_warehouses))
        .route(
            "/products/{id}/ingredients",
            get(get_product_ingredients).put(set_product_ingredients),
        )
}
