//! Purchasing (Phase 5): suppliers + purchase orders with partial receiving.
//!
//! Receiving posts `in` stock movements (inventory::post_movement), refreshes
//! the item's last unit cost (D-12), and closes the PO when every line has
//! received its full quantity. Totals are recomputed server-side from the
//! stored `unit_cost` — never trusted from the client.

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::catalog::inventory::{post_movement_in, resolve_warehouse};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

fn actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

// ---------------------------------------------------------------------------
// Suppliers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct SupplierBody {
    name: String,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    notes: Option<String>,
}

async fn create_supplier(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<SupplierBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.manage")?;
    if body.name.trim().is_empty() {
        return Err(ApiError::Validation("supplier name is required".into()));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO suppliers (name, phone, email, notes) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(body.name.trim())
    .bind(&body.phone)
    .bind(&body.email)
    .bind(&body.notes)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "purchasing.supplier_created",
        "supplier",
        Some(id),
        json!({ "name": body.name.trim() }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id }),
    ))
}

async fn list_suppliers(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.view")?;
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        name: String,
        phone: Option<String>,
        email: Option<String>,
        notes: Option<String>,
        is_active: bool,
    }
    let items: Vec<Row> = sqlx::query_as(
        "SELECT id, name, phone, email, notes, is_active FROM suppliers ORDER BY name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

// ---------------------------------------------------------------------------
// Purchase orders
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct PoItemInput {
    inventory_item_id: Uuid,
    #[serde(with = "crate::money::decimal_string")]
    quantity: Decimal,
    #[serde(default, with = "crate::money::decimal_string")]
    unit_cost: Decimal,
}

#[derive(Deserialize)]
struct PoBody {
    supplier_id: Uuid,
    /// Receiving warehouse; omitted → the default warehouse.
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    expected_at: Option<chrono::NaiveDate>,
    #[serde(default)]
    notes: Option<String>,
    items: Vec<PoItemInput>,
}

#[derive(Deserialize)]
struct PoListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    status: Option<String>,
}

async fn create_po(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<PoBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.manage")?;
    if body.items.is_empty() {
        return Err(ApiError::Validation(
            "at least one PO line is required".into(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let warehouse_id = resolve_warehouse(&mut tx, body.warehouse_id).await?;
    let id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO purchase_orders (supplier_id, warehouse_id, expected_at, notes, created_by)
        VALUES ($1, $2, $3, $4, $5) RETURNING id
        "#,
    )
    .bind(body.supplier_id)
    .bind(warehouse_id)
    .bind(body.expected_at)
    .bind(&body.notes)
    .bind(auth.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    for item in &body.items {
        if item.quantity <= Decimal::ZERO {
            return Err(ApiError::Validation(
                "PO line quantity must be positive".into(),
            ));
        }
        sqlx::query(
            "INSERT INTO purchase_order_items (po_id, inventory_item_id, quantity, unit_cost) VALUES ($1, $2, $3, $4)",
        )
        .bind(id)
        .bind(item.inventory_item_id)
        .bind(item.quantity)
        .bind(item.unit_cost)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }
    recompute_po_total(&mut tx, id).await?;
    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "purchasing.po_created",
        "purchase_order",
        Some(id),
        json!({ "lines": body.items.len(), "warehouse_id": warehouse_id }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id }),
    ))
}

async fn recompute_po_total(tx: &mut sqlx::PgConnection, po_id: Uuid) -> ApiResult<()> {
    sqlx::query(
        r#"
        UPDATE purchase_orders po SET total = COALESCE((
            SELECT SUM(oi.quantity * oi.unit_cost)
            FROM purchase_order_items oi WHERE oi.po_id = po.id
        ), 0)
        WHERE po.id = $1
        "#,
    )
    .bind(po_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    Ok(())
}

async fn list_pos(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<PoListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(25).clamp(1, 100);

    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM purchase_orders WHERE ($1::text IS NULL OR status = $1)",
    )
    .bind(&q.status)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        po_number: i64,
        supplier_id: Uuid,
        supplier_name: String,
        warehouse_id: Uuid,
        warehouse_name: String,
        status: String,
        expected_at: Option<chrono::NaiveDate>,
        received_at: Option<chrono::DateTime<chrono::Utc>>,
        total: Decimal,
        notes: Option<String>,
        created_at: chrono::DateTime<chrono::Utc>,
    }
    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT po.id, po.po_number, po.supplier_id, s.name AS supplier_name,
               po.warehouse_id, w.name AS warehouse_name, po.status,
               po.expected_at, po.received_at, po.total, po.notes, po.created_at
        FROM purchase_orders po
        JOIN suppliers s ON s.id = po.supplier_id
        JOIN warehouses w ON w.id = po.warehouse_id
        WHERE ($1::text IS NULL OR po.status = $1)
        ORDER BY po.created_at DESC LIMIT $2 OFFSET $3
        "#,
    )
    .bind(&q.status)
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

async fn get_po(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(po_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.view")?;
    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Header {
        id: Uuid,
        po_number: i64,
        supplier_id: Uuid,
        supplier_name: String,
        warehouse_id: Uuid,
        warehouse_name: String,
        status: String,
        expected_at: Option<chrono::NaiveDate>,
        received_at: Option<chrono::DateTime<chrono::Utc>>,
        total: Decimal,
        notes: Option<String>,
        created_at: chrono::DateTime<chrono::Utc>,
    }
    let header: Header = sqlx::query_as(
        r#"
        SELECT po.id, po.po_number, po.supplier_id, s.name AS supplier_name,
               po.warehouse_id, w.name AS warehouse_name, po.status,
               po.expected_at, po.received_at, po.total, po.notes, po.created_at
        FROM purchase_orders po
        JOIN suppliers s ON s.id = po.supplier_id
        JOIN warehouses w ON w.id = po.warehouse_id
        WHERE po.id = $1
        "#,
    )
    .bind(po_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("purchase order not found".into()))?;

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Line {
        id: Uuid,
        inventory_item_id: Uuid,
        item_name: String,
        unit: String,
        quantity: Decimal,
        unit_cost: Decimal,
        received_quantity: Decimal,
    }
    let lines: Vec<Line> = sqlx::query_as(
        r#"
        SELECT oi.id, oi.inventory_item_id, ii.name AS item_name, ii.unit,
               oi.quantity, oi.unit_cost, oi.received_quantity
        FROM purchase_order_items oi
        JOIN inventory_items ii ON ii.id = oi.inventory_item_id
        WHERE oi.po_id = $1 ORDER BY ii.name
        "#,
    )
    .bind(po_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(ok(
        &request_id.to_string(),
        json!({ "order": header, "lines": lines }),
    ))
}

#[derive(Deserialize)]
struct CancelBody {
    #[serde(default)]
    reason: Option<String>,
}

async fn send_po(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(po_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.manage")?;
    let result =
        sqlx::query("UPDATE purchase_orders SET status = 'sent', updated_at = now() WHERE id = $1 AND status = 'draft'")
            .bind(po_id)
            .execute(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "only draft purchase orders can be sent".into(),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "purchasing.po_sent",
        "purchase_order",
        Some(po_id),
        json!({}),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "purchasing.updated",
        request_id,
        json!({ "po_id": po_id, "status": "sent" }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": po_id, "status": "sent" }),
    ))
}

async fn cancel_po(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(po_id): Path<Uuid>,
    Json(body): Json<CancelBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.manage")?;

    let result = sqlx::query(
        r#"
        UPDATE purchase_orders SET status = 'cancelled', updated_at = now()
        WHERE id = $1 AND status IN ('draft', 'sent')
        "#,
    )
    .bind(po_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::Conflict(
            "only draft/sent purchase orders can be cancelled".into(),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "purchasing.po_cancelled",
        "purchase_order",
        Some(po_id),
        json!({ "reason": body.reason }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "purchasing.updated",
        request_id,
        json!({ "po_id": po_id, "status": "cancelled" }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": po_id, "status": "cancelled" }),
    ))
}

#[derive(Deserialize)]
struct ReceiveLine {
    po_item_id: Uuid,
    #[serde(with = "crate::money::decimal_string")]
    quantity: Decimal,
}

#[derive(Deserialize)]
struct ReceiveBody {
    lines: Vec<ReceiveLine>,
}

/// Partial receiving: post `in` movements for the received quantities,
/// refresh each item's last cost (D-12), and close the PO when fully
/// received. Receiving a cancelled/draft PO is refused.
async fn receive_po(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(po_id): Path<Uuid>,
    Json(body): Json<ReceiveBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("purchasing.manage")?;
    if body.lines.is_empty() {
        return Err(ApiError::Validation(
            "at least one received line is required".into(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let (status, po_number, warehouse_id): (String, i64, Uuid) = sqlx::query_as(
        "SELECT status, po_number, warehouse_id FROM purchase_orders WHERE id = $1 FOR UPDATE",
    )
    .bind(po_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("purchase order not found".into()))?;
    if status != "sent" {
        return Err(ApiError::Conflict(format!(
            "only sent purchase orders can be received (status: {status})"
        )));
    }

    // Ledger (D-16): the delivered value (received qty × latest unit cost)
    // becomes inventory plus a supplier payable; partial receipts post one
    // entry each, so the subledger always matches the movements.
    let mut received_value = Decimal::ZERO;

    for line in &body.lines {
        if line.quantity <= Decimal::ZERO {
            return Err(ApiError::Validation(
                "received quantity must be positive".into(),
            ));
        }

        #[derive(sqlx::FromRow)]
        struct PoItem {
            inventory_item_id: Uuid,
            quantity: Decimal,
            unit_cost: Decimal,
            received_quantity: Decimal,
        }
        let po_item: PoItem = sqlx::query_as(
            r#"
            SELECT inventory_item_id, quantity, unit_cost, received_quantity
            FROM purchase_order_items WHERE id = $1 AND po_id = $2 FOR UPDATE
            "#,
        )
        .bind(line.po_item_id)
        .bind(po_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("PO line not found".into()))?;

        let already = po_item.received_quantity;
        let new_total = already + line.quantity;
        if new_total > po_item.quantity {
            return Err(ApiError::Validation(format!(
                "received {} exceeds ordered {} for the line",
                new_total, po_item.quantity
            )));
        }

        sqlx::query("UPDATE purchase_order_items SET received_quantity = $2 WHERE id = $1")
            .bind(line.po_item_id)
            .bind(new_total)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;

        post_movement_in(
            &mut tx,
            warehouse_id,
            po_item.inventory_item_id,
            "in",
            line.quantity,
            Some(po_item.unit_cost),
            "purchase",
            Some(po_id),
            Some("PO receiving"),
            Some(auth.user_id),
        )
        .await?;

        received_value += line.quantity * po_item.unit_cost;

        // D-12: the item's unit cost tracks the latest receipt.
        sqlx::query(
            "UPDATE inventory_items SET cost_per_unit = $2, updated_at = now() WHERE id = $1",
        )
        .bind(po_item.inventory_item_id)
        .bind(po_item.unit_cost)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }

    // Fully received? Every line at its ordered quantity → close the PO.
    let complete: bool = sqlx::query_scalar(
        r#"
        SELECT NOT EXISTS (
            SELECT 1 FROM purchase_order_items
            WHERE po_id = $1 AND received_quantity < quantity
        )
        "#,
    )
    .bind(po_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    crate::ledger::post_purchase_receipt(&mut tx, po_id, po_number, received_value).await?;

    if complete {
        sqlx::query(
            "UPDATE purchase_orders SET status = 'received', received_at = now(), received_by = $2, updated_at = now() WHERE id = $1",
        )
        .bind(po_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        if complete {
            "purchasing.po_received_full"
        } else {
            "purchasing.po_received_partial"
        },
        "purchase_order",
        Some(po_id),
        json!({ "lines": body.lines.len() }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "purchasing.updated",
        request_id,
        json!({ "po_id": po_id, "status": if complete { "received" } else { "sent" } }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": po_id, "status": if complete { "received" } else { "sent" } }),
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/suppliers", post(create_supplier).get(list_suppliers))
        .route("/purchase-orders", post(create_po).get(list_pos))
        .route("/purchase-orders/{id}", get(get_po))
        .route("/purchase-orders/{id}/send", post(send_po))
        .route("/purchase-orders/{id}/receive", post(receive_po))
        .route("/purchase-orders/{id}/cancel", post(cancel_po))
}
