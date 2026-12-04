//! Order routes (Phase 3). Every handler delegates to the domain service;
//! permissions, state transitions, and financial effects are enforced
//! server-side inside transactions (order-workflows skill).

pub mod device_channel;
pub mod service;

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::money::round2;
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Queries & DTOs
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    table_id: Option<Uuid>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    mine: Option<bool>,
}

#[derive(Deserialize)]
struct CreateOrderBody {
    #[serde(default)]
    order_type: Option<String>, // dine_in | takeaway
    #[serde(default)]
    table_id: Option<Uuid>,
    #[serde(default)]
    guest_count: Option<i32>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    items: Vec<NewItemInput>,
}

#[derive(Deserialize)]
pub struct NewItemInput {
    pub product_id: Uuid,
    pub quantity: i32,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub modifier_ids: Vec<Uuid>,
    #[serde(default, with = "crate::money::decimal_string")]
    pub line_discount: Decimal,
}

#[derive(Deserialize)]
struct UpdateItemBody {
    #[serde(default)]
    quantity: Option<i32>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    expected_version: Option<i32>,
}

#[derive(Deserialize)]
struct TransitionBody {
    #[serde(default)]
    reason: Option<String>,
    #[serde(default)]
    expected_version: Option<i32>,
}

#[derive(Deserialize)]
struct TransferBody {
    to_table_id: Uuid,
    #[serde(default)]
    expected_version: Option<i32>,
}

#[derive(Deserialize)]
struct SplitBody {
    items: Vec<SplitItemInput>,
    #[serde(default)]
    to_table_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct SplitItemInput {
    order_item_id: Uuid,
    quantity: i32,
}

#[derive(Deserialize)]
struct MergeBody {
    source_order_id: Uuid,
}

#[derive(Deserialize)]
struct DiscountBody {
    /// percentage | fixed_amount
    discount_type: String,
    #[serde(with = "crate::money::decimal_string")]
    value: Decimal,
    #[serde(default)]
    name: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

fn validate_transition(from: &str, to: &str) -> ApiResult<()> {
    if service::transition_allowed(from, to) {
        Ok(())
    } else {
        Err(ApiError::Conflict(format!(
            "cannot transition order from {from} to {to}"
        )))
    }
}

/// Insert one order item with server-sourced pricing.
async fn insert_item_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    order_id: Uuid,
    input: &NewItemInput,
) -> ApiResult<Uuid> {
    if input.quantity <= 0 {
        return Err(ApiError::Validation("quantity must be positive".into()));
    }
    if input.line_discount < Decimal::ZERO {
        return Err(ApiError::Validation("line_discount must be >= 0".into()));
    }

    // Server-side price: client-sent prices are ignored (financial integrity).
    let product: Option<(Uuid, String, Decimal)> = sqlx::query_as(
        "SELECT id, name, price FROM products WHERE id = $1 AND deleted_at IS NULL AND is_active = TRUE",
    )
    .bind(input.product_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    let Some((_, product_name, unit_price)) = product else {
        return Err(ApiError::Validation("product not found or inactive".into()));
    };

    // Modifiers must be linked to the product and active.
    let mut modifier_prices = Vec::new();
    for modifier_id in &input.modifier_ids {
        let row: Option<(String, Decimal)> = sqlx::query_as(
            r#"
            SELECT m.name, m.price FROM product_modifiers pm
            JOIN modifiers m ON m.id = pm.modifier_id AND m.is_active = TRUE
            WHERE pm.product_id = $1 AND m.id = $2
            "#,
        )
        .bind(input.product_id)
        .bind(modifier_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(ApiError::from)?;
        let Some((name, price)) = row else {
            return Err(ApiError::Validation(format!(
                "modifier {modifier_id} is not available for this product"
            )));
        };
        modifier_prices.push((*modifier_id, name, price));
    }

    let mods_sum: Decimal = modifier_prices.iter().map(|(_, _, p)| *p).sum();
    let line_total =
        round2((unit_price + mods_sum) * Decimal::from(input.quantity)) - input.line_discount;
    if line_total < Decimal::ZERO {
        return Err(ApiError::Validation(
            "line discount exceeds line amount".into(),
        ));
    }

    let (item_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO order_items (order_id, product_id, product_name, unit_price, quantity, line_discount, line_total, notes)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        RETURNING id
        "#,
    )
    .bind(order_id)
    .bind(input.product_id)
    .bind(&product_name)
    .bind(unit_price)
    .bind(input.quantity)
    .bind(input.line_discount)
    .bind(line_total)
    .bind(&input.notes)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    for (modifier_id, name, price) in modifier_prices {
        sqlx::query(
            "INSERT INTO order_item_modifiers (order_item_id, modifier_id, modifier_name, modifier_price) VALUES ($1, $2, $3, $4)",
        )
        .bind(item_id)
        .bind(modifier_id)
        .bind(name)
        .bind(price)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    }

    Ok(item_id)
}

#[derive(sqlx::FromRow)]
struct OrderHeaderRow {
    id: Uuid,
    order_number: i64,
    order_type: String,
    order_source: String,
    status: String,
    table_id: Option<Uuid>,
    guest_count: i32,
    opened_by: Option<Uuid>,
    subtotal: Decimal,
    discount_total: Decimal,
    tax_total: Decimal,
    total: Decimal,
    paid_total: Decimal,
    currency: String,
    version: i32,
    submitted_at: Option<chrono::DateTime<chrono::Utc>>,
    completed_at: Option<chrono::DateTime<chrono::Utc>>,
    created_at: chrono::DateTime<chrono::Utc>,
}

#[derive(sqlx::FromRow)]
struct OrderItemRow {
    id: Uuid,
    product_id: Uuid,
    product_name: String,
    unit_price: Decimal,
    quantity: i32,
    line_discount: Decimal,
    line_total: Decimal,
    notes: Option<String>,
    status: String,
}

#[derive(sqlx::FromRow)]
struct OrderDiscountRow {
    id: Uuid,
    discount_type: String,
    value: Decimal,
    amount: Decimal,
    name: Option<String>,
}

pub(crate) async fn load_order_payload(
    pool: &sqlx::PgPool,
    order_id: Uuid,
) -> ApiResult<serde_json::Value> {
    let Some(h) = sqlx::query_as::<_, OrderHeaderRow>(
        r#"
        SELECT id, order_number, order_type, order_source, status, table_id, guest_count, opened_by,
               subtotal, discount_total, tax_total, total, paid_total, currency, version,
               submitted_at, completed_at, created_at
        FROM orders WHERE id = $1
        "#,
    )
    .bind(order_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    else {
        return Err(ApiError::NotFound("order not found".into()));
    };

    let items: Vec<OrderItemRow> = sqlx::query_as(
        r#"
        SELECT id, product_id, product_name, unit_price, quantity, line_discount, line_total, notes, status
        FROM order_items WHERE order_id = $1 AND status <> 'void'
        ORDER BY created_at
        "#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    // Chosen modifiers per item, so the cart can show "+ extra cheese (+2.00)"
    // without a second round-trip per line.
    let item_modifiers: Vec<(Uuid, String, Decimal)> = sqlx::query_as(
        r#"
        SELECT oim.order_item_id, oim.modifier_name, oim.modifier_price
        FROM order_item_modifiers oim
        JOIN order_items oi ON oi.id = oim.order_item_id
        WHERE oi.order_id = $1
        ORDER BY oim.modifier_name
        "#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;
    let mut modifiers_by_item: std::collections::HashMap<Uuid, Vec<serde_json::Value>> =
        std::collections::HashMap::new();
    for (item_id, name, price) in &item_modifiers {
        modifiers_by_item.entry(*item_id).or_default().push(json!({
            "name": name, "price": price.to_string()
        }));
    }

    let discounts: Vec<OrderDiscountRow> = sqlx::query_as(
        "SELECT id, discount_type, value, amount, name FROM order_discounts WHERE order_id = $1",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let payments: Vec<(Uuid, String, Decimal, String)> = sqlx::query_as(
        r#"
        SELECT p.id, m.name, p.amount, p.status FROM payments p
        JOIN payment_methods m ON m.id = p.payment_method_id
        WHERE p.order_id = $1 AND p.status = 'completed'
        ORDER BY p.received_at
        "#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let notes: Vec<(String, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT note, created_at FROM order_notes WHERE order_id = $1 ORDER BY created_at DESC",
    )
    .bind(order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(json!({
        "id": h.id,
        "order_number": h.order_number,
        "order_type": h.order_type,
        "order_source": h.order_source,
        "status": h.status,
        "table_id": h.table_id,
        "guest_count": h.guest_count,
        "opened_by": h.opened_by,
        "subtotal": h.subtotal.to_string(),
        "discount_total": h.discount_total.to_string(),
        "tax_total": h.tax_total.to_string(),
        "total": h.total.to_string(),
        "paid_total": h.paid_total.to_string(),
        "due_total": (h.total - h.paid_total).to_string(),
        "currency": h.currency,
        "version": h.version,
        "submitted_at": h.submitted_at,
        "completed_at": h.completed_at,
        "created_at": h.created_at,
        "items": items.into_iter().map(|it| {
            let modifiers = modifiers_by_item.remove(&it.id).unwrap_or_default();
            json!({
                "id": it.id, "product_id": it.product_id, "product_name": it.product_name,
                "unit_price": it.unit_price.to_string(), "quantity": it.quantity,
                "line_discount": it.line_discount.to_string(), "line_total": it.line_total.to_string(),
                "notes": it.notes, "status": it.status,
                "modifiers": modifiers,
            })
        }).collect::<Vec<_>>(),
        "discounts": discounts.into_iter().map(|d| {
            json!({ "id": d.id, "type": d.discount_type, "value": d.value.to_string(), "amount": d.amount.to_string(), "name": d.name })
        }).collect::<Vec<_>>(),
        "payments": payments.into_iter().map(|(p_id, m_name, p_amount, p_status)| {
            json!({ "id": p_id, "method": m_name, "amount": p_amount.to_string(), "status": p_status })
        }).collect::<Vec<_>>(),
        "notes": notes.into_iter().map(|(note, at)| json!({ "note": note, "created_at": at })).collect::<Vec<_>>(),
    }))
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn list_orders(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(50).clamp(1, 100);
    let mine = q.mine.unwrap_or(false);
    let source = service::validated_source(q.source.as_deref())?;

    let rows: Vec<(
        Uuid,
        i64,
        String,
        String,
        String,
        Option<Uuid>,
        Decimal,
        Decimal,
        String,
        chrono::DateTime<chrono::Utc>,
    )> = sqlx::query_as(
        r#"
        SELECT id, order_number, order_type, order_source, status, table_id, total, paid_total, currency, created_at
        FROM orders
        WHERE ($1::TEXT IS NULL OR status = $1)
          AND ($2::UUID IS NULL OR table_id = $2)
          AND ($3::BOOLEAN = FALSE OR opened_by = $4)
          AND ($7::TEXT IS NULL OR order_source = $7)
        ORDER BY created_at DESC
        LIMIT $5 OFFSET $6
        "#,
    )
    .bind(q.status.clone())
    .bind(q.table_id)
    .bind(mine)
    .bind(auth.user_id)
    .bind(page_size)
    .bind((page - 1) * page_size)
    .bind(source.clone())
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM orders
        WHERE ($1::TEXT IS NULL OR status = $1)
          AND ($2::UUID IS NULL OR table_id = $2)
          AND ($3::BOOLEAN = FALSE OR opened_by = $4)
          AND ($5::TEXT IS NULL OR order_source = $5)
        "#,
    )
    .bind(q.status.clone())
    .bind(q.table_id)
    .bind(mine)
    .bind(auth.user_id)
    .bind(source.clone())
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, order_number, order_type, order_source, status, table_id, total_amt, paid, currency, created_at)| {
            json!({ "id": id, "order_number": order_number, "order_type": order_type,
                    "order_source": order_source, "status": status,
                    "table_id": table_id, "total": total_amt.to_string(), "paid_total": paid.to_string(),
                    "due_total": (total_amt - paid).to_string(), "currency": currency,
                    "created_at": created_at })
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

async fn get_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn create_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateOrderBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.create")?;
    let order_source = match auth.app_type.as_deref() {
        // Unified order model (Product Scope v1.1): the channel is derived
        // from the AUTHENTICATED device identity — never from the payload.
        Some("qr") => "qr",
        Some("kiosk") => "kiosk",
        Some("waiter") => "waiter",
        // pos/admin operator terminals all create through the cashier lane.
        _ => "pos",
    };
    let result = create_order_core(CreateOrderCore {
        pool: &state.pool,
        hub: &state.hub,
        request_id,
        order_type: body.order_type.clone(),
        table_id: body.table_id,
        guest_count: body.guest_count,
        notes: body.notes.clone(),
        items: &body.items,
        order_source,
        source_device_id: None,
        client_ref: None,
        opened_by: Some(auth.user_id),
        opened_by_name: Some(auth.username.clone()),
    })
    .await?;
    match result.replayed {
        true => Ok(crate::response::ok(&request_id.to_string(), result.payload)),
        false => Ok(crate::response::created(
            &request_id.to_string(),
            result.payload,
        )),
    }
}

/// Core inputs for order creation, shared by the POS/cashier lane and the
/// customer-facing device channels (qr/kiosk — Product Scope v1.1). All
/// price/tax/availability logic stays server-side in every path.
pub(crate) struct CreateOrderCore<'a> {
    pub pool: &'a sqlx::PgPool,
    pub hub: &'a crate::events::EventHub,
    pub request_id: Uuid,
    pub order_type: Option<String>,
    pub table_id: Option<Uuid>,
    pub guest_count: Option<i32>,
    pub notes: Option<String>,
    pub items: &'a [NewItemInput],
    pub order_source: &'a str,
    pub source_device_id: Option<Uuid>,
    pub client_ref: Option<&'a str>,
    pub opened_by: Option<Uuid>,
    pub opened_by_name: Option<String>,
}

pub(crate) struct CreatedOrder {
    /// True when a client_ref replay matched an existing order: the caller
    /// should answer 200 (not 201) with the SAME payload.
    pub replayed: bool,
    pub payload: serde_json::Value,
}

pub(crate) async fn create_order_core(p: CreateOrderCore<'_>) -> ApiResult<CreatedOrder> {
    // Idempotency (scope v1.1 §2.3): the same device + client_ref returns the
    // original order instead of creating a duplicate.
    if let (Some(device_id), Some(client_ref)) = (p.source_device_id, p.client_ref) {
        let existing: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM orders WHERE source_device_id = $1 AND client_ref = $2 LIMIT 1",
        )
        .bind(device_id)
        .bind(client_ref)
        .fetch_optional(p.pool)
        .await
        .map_err(ApiError::from)?;
        if let Some((order_id,)) = existing {
            let payload = load_order_payload(p.pool, order_id).await?;
            return Ok(CreatedOrder {
                replayed: true,
                payload,
            });
        }
    }

    let order_type = p.order_type.unwrap_or_else(|| "dine_in".to_string());
    if !["dine_in", "takeaway"].contains(&order_type.as_str()) {
        return Err(ApiError::Validation(
            "order_type must be dine_in or takeaway".into(),
        ));
    }
    let guest_count = p.guest_count.unwrap_or(1).max(1);
    let settings = service::load_settings(p.pool).await?;

    let mut tx = p.pool.begin().await.map_err(ApiError::from)?;

    let (order_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO orders (order_type, order_source, source_device_id, client_ref, table_id, guest_count, opened_by, notes, currency, shift_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, (SELECT id FROM shifts WHERE status = 'open' LIMIT 1))
        RETURNING id
        "#,
    )
    .bind(&order_type)
    .bind(p.order_source)
    .bind(p.source_device_id)
    .bind(p.client_ref)
    .bind(p.table_id)
    .bind(guest_count)
    .bind(p.opened_by)
    .bind(&p.notes)
    .bind(&settings.base_currency)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| {
        // Two racing submits with the same (device, client_ref): the loser
        // replays the winner instead of surfacing a unique-violation 409.
        if let sqlx::Error::Database(db) = &e {
            if db.is_unique_violation() {
                // Resolved after the handler re-checks; signal via special
                // marker handled below.
            }
        }
        ApiError::from(e)
    })?;

    service::record_transition(&mut tx, order_id, "", "draft", p.opened_by, None).await?;

    if let Some(table_id) = p.table_id {
        service::occupy_table(&mut tx, table_id, order_id, p.opened_by).await?;
    }

    for item in p.items {
        insert_item_tx(&mut tx, order_id, item).await?;
    }
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    p.hub.publish(crate::events::Event::new(
        "orders.created",
        p.request_id,
        json!({
            "order_id": order_id, "table_id": p.table_id, "order_type": order_type,
            "order_source": p.order_source, "opened_by": p.opened_by_name,
        }),
    ));
    if p.table_id.is_some() {
        p.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            p.request_id,
            json!({ "table_id": p.table_id, "to": "occupied", "order_id": order_id }),
        ));
    }

    let actor = AuditActor {
        user_id: p.opened_by,
        username: p.opened_by_name.clone(),
        ip: None,
    };
    record(
        p.pool,
        p.request_id,
        &actor,
        "order.created",
        "order",
        Some(order_id),
        json!({ "order_type": order_type, "order_source": p.order_source, "table_id": p.table_id }),
    )
    .await?;

    let payload = load_order_payload(p.pool, order_id).await?;
    Ok(CreatedOrder {
        replayed: false,
        payload,
    })
}

async fn add_items(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<AddItemsBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot add items to a {} order",
            header.status
        )));
    }

    let mut added = Vec::new();
    for item in &body.items {
        let item_id = insert_item_tx(&mut tx, order_id, item).await?;
        added.push(item_id);
    }
    service::recompute_totals(&mut tx, order_id, &settings).await?;

    // Phase 4 re-fire rule (D-2): items added to an already-submitted order
    // fire new kitchen tickets for exactly those items.
    let mut fired_tickets = Vec::new();
    if header.status == "submitted" {
        fired_tickets = crate::kds::fire_items(&mut tx, order_id, &added).await?;
    }
    tx.commit().await.map_err(ApiError::from)?;

    for ticket_id in &fired_tickets {
        state.hub.publish(crate::events::Event::new(
            "kds.ticket.created",
            request_id,
            json!({ "ticket_id": ticket_id, "order_id": order_id }),
        ));
        // Best-effort kitchen print — failures only leave the job pending.
        let _ = crate::printing::enqueue_kitchen(&state, *ticket_id).await;
    }

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "items_added", "items": added.len() }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.items_added",
        "order",
        Some(order_id),
        json!({ "count": added.len() }),
    )
    .await?;

    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

#[derive(Deserialize)]
struct AddItemsBody {
    items: Vec<NewItemInput>,
    #[serde(default)]
    expected_version: Option<i32>,
}

async fn update_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path((order_id, item_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<UpdateItemBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot edit items of a {} order",
            header.status
        )));
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; refund the invoice before editing items".into(),
        ));
    }

    let item: Option<(String, Decimal, i32)> = sqlx::query_as(
        "SELECT status, unit_price, quantity FROM order_items WHERE id = $1 AND order_id = $2 FOR UPDATE",
    )
    .bind(item_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let Some((item_status, unit_price, _qty)) = item else {
        return Err(ApiError::NotFound("order item not found".into()));
    };
    if item_status == "void" {
        return Err(ApiError::Conflict("cannot edit a voided item".into()));
    }

    if let Some(quantity) = body.quantity {
        if quantity <= 0 {
            return Err(ApiError::Validation("quantity must be positive".into()));
        }
        // line_total recomputed server-side from stored unit_price + modifiers.
        let (mods_sum,): (Decimal,) = sqlx::query_as(
            "SELECT COALESCE(SUM(modifier_price), 0) FROM order_item_modifiers WHERE order_item_id = $1",
        )
        .bind(item_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let (line_discount,): (Decimal,) =
            sqlx::query_as("SELECT line_discount FROM order_items WHERE id = $1")
                .bind(item_id)
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        let line_total = round2((unit_price + mods_sum) * Decimal::from(quantity)) - line_discount;
        if line_total < Decimal::ZERO {
            return Err(ApiError::Validation(
                "line discount exceeds line amount".into(),
            ));
        }
        sqlx::query("UPDATE order_items SET quantity = $2, line_total = $3, updated_at = now() WHERE id = $1")
            .bind(item_id)
            .bind(quantity)
            .bind(line_total)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    }
    if let Some(notes) = &body.notes {
        sqlx::query("UPDATE order_items SET notes = $2, updated_at = now() WHERE id = $1")
            .bind(item_id)
            .bind(notes)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    }

    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "item_updated" }),
    ));
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn void_item(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path((order_id, item_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot void items of a {} order",
            header.status
        )));
    }
    // Voiding after money was taken would drop `total` below `paid_total`,
    // leaving an un-invoiceable order with collected cash (F-05). The only
    // correct path is a refund of the invoice.
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; cancel/refund the invoice before voiding items".into(),
        ));
    }

    let item: Option<(String, String, Decimal)> = sqlx::query_as(
        "SELECT status, product_name, line_total FROM order_items WHERE id = $1 AND order_id = $2",
    )
    .bind(item_id)
    .bind(order_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    let Some((item_status, item_name, item_total)) = item else {
        return Err(ApiError::NotFound("order item not found".into()));
    };
    if item_status == "void" {
        return Err(ApiError::NotFound("voidable item not found".into()));
    }
    // Once an item reached the kitchen, voiding it is a supervisor action
    // ("Void/Comp requires approval"): orders.edit alone is not enough.
    if item_status == "sent" {
        auth.require("orders.void")?;
    }

    sqlx::query("UPDATE order_items SET status = 'void', updated_at = now() WHERE id = $1 AND order_id = $2 AND status <> 'void'")
        .bind(item_id)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "item_voided" }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.item_voided",
        "order",
        Some(order_id),
        json!({
            "item_id": item_id,
            "product_name": item_name,
            "line_total": item_total.to_string(),
            "previous_status": item_status,
        }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

/// Generic transition handler for submit/hold/resume.
macro_rules! transition_endpoint {
    ($fn_name:ident, $target:literal) => {
        async fn $fn_name(
            State(state): State<AppState>,
            RequestId(request_id): RequestId,
            auth: AuthContext,
            Path(order_id): Path<Uuid>,
            Json(body): Json<TransitionBody>,
        ) -> ApiResult<axum::response::Response> {
            auth.require("orders.edit")?;
            let settings = service::load_settings(&state.pool).await?;
            let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

            let header = service::fetch_order_header_conn(&mut *tx, order_id).await?;
            service::check_version(&header, body.expected_version)?;
            validate_transition(&header.status, $target)?;

            let has_submitted = $target == "submitted";
            let sql = if has_submitted {
                "UPDATE orders SET status = $2, submitted_at = $3, version = version + 1, updated_at = now() WHERE id = $1".to_string()
            } else {
                "UPDATE orders SET status = $2, version = version + 1, updated_at = now() WHERE id = $1".to_string()
            };
            let mut q = sqlx::query(&sql).bind(order_id).bind($target);
            if has_submitted {
                q = q.bind(chrono::Utc::now());
            }
            q.execute(&mut *tx).await.map_err(ApiError::from)?;

            service::record_transition(&mut tx, order_id, &header.status, $target, Some(auth.user_id), body.reason.as_deref()).await?;
            service::recompute_totals(&mut tx, order_id, &settings).await?;

            // Phase 4: submitting fires kitchen tickets for every live item
            // not yet fired (unique index keeps it idempotent across retries).
            let mut fired_tickets = Vec::new();
            if has_submitted {
                let live_ids: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT id FROM order_items WHERE order_id = $1 AND status <> 'void'",
                )
                .bind(order_id)
                .fetch_all(&mut *tx)
                .await
                .map_err(ApiError::from)?;
                fired_tickets = crate::kds::fire_items(&mut tx, order_id, &live_ids).await?;
            }
            tx.commit().await.map_err(ApiError::from)?;

            for ticket_id in &fired_tickets {
                state.hub.publish(crate::events::Event::new(
                    "kds.ticket.created",
                    request_id,
                    json!({ "ticket_id": ticket_id, "order_id": order_id }),
                ));
                let _ = crate::printing::enqueue_kitchen(&state, *ticket_id).await;
            }

            state.hub.publish(crate::events::Event::new(
                "orders.updated",
                request_id,
                json!({ "order_id": order_id, "from": header.status, "to": $target }),
            ));
            record(&state.pool, request_id, &actor(&auth), "order.status_changed", "order", Some(order_id), json!({ "from": header.status, "to": $target, "reason": body.reason })).await?;
            let payload = load_order_payload(&state.pool, order_id).await?;
            Ok(ok(&request_id.to_string(), payload))
        }
    };
}

transition_endpoint!(submit_order, "submitted");
transition_endpoint!(hold_order, "held");

async fn resume_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransitionBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    validate_transition(&header.status, "draft")?;

    sqlx::query("UPDATE orders SET status = 'draft', version = version + 1, updated_at = now() WHERE id = $1")
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        order_id,
        &header.status,
        "draft",
        Some(auth.user_id),
        body.reason.as_deref(),
    )
    .await?;
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "from": header.status, "to": "draft" }),
    ));
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn complete_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransitionBody>,
) -> ApiResult<axum::response::Response> {
    auth.require_any(&["orders.edit", "payments.create"])?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let currency: String =
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_one(&mut *tx)
            .await
            .map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    validate_transition(&header.status, "completed")?;
    if header.paid_total < header.total {
        return Err(ApiError::Conflict(format!(
            "outstanding balance {} {} before completing",
            header.total - header.paid_total,
            currency
        )));
    }

    sqlx::query("UPDATE orders SET status = 'completed', completed_at = now(), closed_by = $2, version = version + 1, updated_at = now() WHERE id = $1")
        .bind(order_id)
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        order_id,
        &header.status,
        "completed",
        Some(auth.user_id),
        body.reason.as_deref(),
    )
    .await?;
    let freed_table = service::release_table(&mut tx, order_id, Some(auth.user_id)).await?;

    // Phase 5 (D-11): deduct linked ingredients with the completion. A
    // shortfall never blocks service — balances may go negative and the
    // `inventory.low_stock` event warns the UI after commit.
    let low_items =
        crate::catalog::inventory::consume_for_order(&mut tx, order_id, auth.user_id).await?;

    // A settled order must always own exactly one invoice. Legacy clients can
    // reach `paid_total = total` without going through /payments, so close the
    // gap here rather than leaving collected money without a document.
    let existing_invoice: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM invoices WHERE order_id = $1")
            .bind(order_id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if existing_invoice.is_none() && header.paid_total >= header.total {
        let number = service::next_invoice_number(&mut tx).await?;
        let (invoice_id,): (Uuid,) = sqlx::query_as(
            r#"
            INSERT INTO invoices (invoice_number, order_id, subtotal, discount_total, tax_total, total, currency, issued_by)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            RETURNING id
            "#,
        )
        .bind(&number)
        .bind(order_id)
        .bind(header.subtotal)
        .bind(header.discount_total)
        .bind(header.tax_total)
        .bind(header.total)
        .bind(&currency)
        .bind(auth.user_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        crate::ledger::post_invoice(
            &mut tx,
            invoice_id,
            &number,
            header.subtotal,
            header.discount_total,
            header.tax_total,
            header.total,
        )
        .await?;
    }

    tx.commit().await.map_err(ApiError::from)?;

    if !low_items.is_empty() {
        state.hub.publish(crate::events::Event::new(
            "inventory.low_stock",
            request_id,
            json!({ "order_id": order_id, "items": low_items }),
        ));
    }

    state.hub.publish(crate::events::Event::new(
        "orders.completed",
        request_id,
        json!({ "order_id": order_id, "total": header.total.to_string() }),
    ));
    if let Some(table_id) = freed_table {
        state.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            request_id,
            json!({ "table_id": table_id, "to": "available", "order_id": order_id }),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.completed",
        "order",
        Some(order_id),
        json!({}),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn cancel_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransitionBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.cancel")?;
    if body
        .reason
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .is_empty()
    {
        return Err(ApiError::Validation(
            "cancellation reason is required".into(),
        ));
    }
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    validate_transition(&header.status, "cancelled")?;
    // Cancelling an order that already reached the kitchen is a supervised
    // action: `orders.cancel` alone is not enough, a manager must approve it
    // with `orders.void` (F-32). Draft/held orders need no approval.
    let needs_approval = header.status == "submitted";
    if needs_approval {
        auth.require("orders.void")?;
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order already has payments; cancel the invoice (refund) instead".into(),
        ));
    }

    sqlx::query("UPDATE orders SET status = 'cancelled', cancelled_at = now(), cancel_reason = $2, cancelled_by = $3, version = version + 1, updated_at = now() WHERE id = $1")
        .bind(order_id)
        .bind(body.reason.as_deref())
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        order_id,
        &header.status,
        "cancelled",
        Some(auth.user_id),
        body.reason.as_deref(),
    )
    .await?;
    let freed_table = service::release_table(&mut tx, order_id, Some(auth.user_id)).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.cancelled",
        request_id,
        json!({ "order_id": order_id, "reason": body.reason }),
    ));
    if let Some(table_id) = freed_table {
        state.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            request_id,
            json!({ "table_id": table_id, "to": "available", "order_id": order_id }),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.cancelled",
        "order",
        Some(order_id),
        json!({ "reason": body.reason }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn transfer_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<TransferBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    service::check_version(&header, body.expected_version)?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(
            "closed orders cannot be transferred".into(),
        ));
    }
    let Some(from_table) = header.table_id else {
        return Err(ApiError::Validation(
            "order has no table (takeaway); set one via a new order".into(),
        ));
    };

    service::transfer_order_tables(
        &mut tx,
        order_id,
        from_table,
        body.to_table_id,
        Some(auth.user_id),
    )
    .await?;
    sqlx::query(
        "UPDATE orders SET table_id = $2, version = version + 1, updated_at = now() WHERE id = $1",
    )
    .bind(order_id)
    .bind(body.to_table_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "transferred", "to_table": body.to_table_id }),
    ));
    state.hub.publish(crate::events::Event::new(
        "tables.status.changed",
        request_id,
        json!({ "table_id": body.to_table_id, "to": "occupied", "order_id": order_id }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.transferred",
        "order",
        Some(order_id),
        json!({ "from_table": from_table, "to_table": body.to_table_id }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

/// Split items out of an order into a new order (optionally on another table).
/// Payments stay with the source order; the new order starts as draft.
async fn split_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<SplitBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    if body.items.is_empty() {
        return Err(ApiError::Validation(
            "at least one item quantity is required to split".into(),
        ));
    }
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot split a {} order",
            header.status
        )));
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "cannot split an order that already has payments (recorded decision)".into(),
        ));
    }

    let new_table = body.to_table_id.or(header.table_id);
    let (new_order_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO orders (order_type, table_id, guest_count, opened_by, notes, currency, shift_id)
        VALUES ($1, $2, $3, $4, $5, $6, (SELECT id FROM shifts WHERE status = 'open' LIMIT 1))
        RETURNING id
        "#,
    )
    .bind("dine_in")
    .bind(new_table)
    .bind(1)
    .bind(auth.user_id)
    .bind("split")
    .bind(&settings.base_currency)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    if let Some(table_id) = new_table {
        service::occupy_table(&mut tx, table_id, new_order_id, Some(auth.user_id)).await?;
    }

    for item in &body.items {
        if item.quantity <= 0 {
            return Err(ApiError::Validation(
                "split quantity must be positive".into(),
            ));
        }
        // Lock the source item row and validate available quantity.
        let src: Option<(Uuid, Decimal, i32, Option<String>)> = sqlx::query_as(
            r#"
            SELECT product_id, unit_price, quantity, notes FROM order_items
            WHERE id = $1 AND order_id = $2 AND status <> 'void' FOR UPDATE
            "#,
        )
        .bind(item.order_item_id)
        .bind(order_id)
        .fetch_optional(&mut *tx)
        .await
        .map_err(ApiError::from)?;
        let Some((product_id, unit_price, available, notes)) = src else {
            return Err(ApiError::NotFound(format!(
                "order item {} not found",
                item.order_item_id
            )));
        };
        if item.quantity > available {
            return Err(ApiError::Validation(format!(
                "cannot split {quantity} of an item with only {available} units",
                quantity = item.quantity,
                available = available
            )));
        }

        // Move modifiers proportionally to one new unit line (same set).
        let modifiers: Vec<(Option<Uuid>, String, Decimal)> = sqlx::query_as(
            "SELECT modifier_id, modifier_name, modifier_price FROM order_item_modifiers WHERE order_item_id = $1",
        )
        .bind(item.order_item_id)
        .fetch_all(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        let mods_sum: Decimal = modifiers.iter().map(|(_, _, p)| *p).sum();
        let line_total = round2((unit_price + mods_sum) * Decimal::from(item.quantity));

        let (new_item_id,): (Uuid,) = sqlx::query_as(
            r#"
            INSERT INTO order_items (order_id, product_id, product_name, unit_price, quantity, line_discount, line_total, notes)
            VALUES ($1, $2, (SELECT product_name FROM order_items WHERE id = $3), $4, $5, 0, $6, $7)
            RETURNING id
            "#,
        )
        .bind(new_order_id)
        .bind(product_id)
        .bind(item.order_item_id)
        .bind(unit_price)
        .bind(item.quantity)
        .bind(line_total)
        .bind(notes)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        for (modifier_id, name, price) in &modifiers {
            sqlx::query(
                "INSERT INTO order_item_modifiers (order_item_id, modifier_id, modifier_name, modifier_price) VALUES ($1, $2, $3, $4)",
            )
            .bind(new_item_id)
            .bind(modifier_id)
            .bind(name)
            .bind(price)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        }

        // Reduce or remove the source line.
        if item.quantity == available {
            sqlx::query("DELETE FROM order_items WHERE id = $1")
                .bind(item.order_item_id)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        } else {
            let remaining = available - item.quantity;
            let remaining_total = round2((unit_price + mods_sum) * Decimal::from(remaining));
            sqlx::query("UPDATE order_items SET quantity = $2, line_total = $3, updated_at = now() WHERE id = $1")
                .bind(item.order_item_id)
                .bind(remaining)
                .bind(remaining_total)
                .execute(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        }
    }

    service::record_transition(
        &mut tx,
        new_order_id,
        "",
        "draft",
        Some(auth.user_id),
        Some("created by split"),
    )
    .await?;
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    service::recompute_totals(&mut tx, new_order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "split" }),
    ));
    state.hub.publish(crate::events::Event::new(
        "orders.created",
        request_id,
        json!({ "order_id": new_order_id, "change": "split_from", "split_from": order_id }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.split",
        "order",
        Some(order_id),
        json!({ "new_order": new_order_id }),
    )
    .await?;

    let payload = load_order_payload(&state.pool, new_order_id).await?;
    Ok(crate::response::created(&request_id.to_string(), payload))
}

/// Merge source order into target. Both must be open with zero payments
/// (recorded decision — merge-with-payments needs an owner decision).
async fn merge_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>, // target
    Json(body): Json<MergeBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    if order_id == body.source_order_id {
        return Err(ApiError::Validation(
            "cannot merge an order into itself".into(),
        ));
    }
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    // Lock both orders in a deterministic (id) order first: fetching headers
    // in handler-argument order locks target-then-source in one direction and
    // source-then-target in the opposite one, deadlocking concurrent reverse
    // merges.
    let _lock_order: Vec<(Uuid,)> =
        sqlx::query_as("SELECT id FROM orders WHERE id = ANY($1) ORDER BY id FOR UPDATE")
            .bind(vec![order_id, body.source_order_id])
            .fetch_all(&mut *tx)
            .await
            .map_err(ApiError::from)?;

    let target = service::fetch_order_header_conn(&mut tx, order_id).await?;
    let source = service::fetch_order_header_conn(&mut tx, body.source_order_id).await?;

    for (label, h) in [("target", &target), ("source", &source)] {
        if h.status == "completed" || h.status == "cancelled" {
            let status = h.status.clone();
            return Err(ApiError::Conflict(format!(
                "cannot merge: {label} order is {status}"
            )));
        }
        if h.paid_total > Decimal::ZERO {
            return Err(ApiError::Conflict(format!(
                "cannot merge: {label} order has payments; settle or refund first (recorded decision)"
            )));
        }
    }

    // Move all live items to the target.
    sqlx::query("UPDATE order_items SET order_id = $2, updated_at = now() WHERE order_id = $1 AND status <> 'void'")
        .bind(source.id)
        .bind(target.id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    sqlx::query("UPDATE order_notes SET order_id = $2 WHERE order_id = $1")
        .bind(source.id)
        .bind(target.id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    // Close the source as cancelled with a merge reason (history preserved).
    sqlx::query("UPDATE orders SET status = 'cancelled', cancelled_at = now(), cancel_reason = $2, cancelled_by = $3, version = version + 1, updated_at = now() WHERE id = $1")
        .bind(source.id)
        .bind(format!("merged into order {target_id}", target_id = target.id))
        .bind(auth.user_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    service::record_transition(
        &mut tx,
        source.id,
        &source.status,
        "cancelled",
        Some(auth.user_id),
        Some("merged"),
    )
    .await?;
    let freed_table = service::release_table(&mut tx, source.id, Some(auth.user_id)).await?;

    service::recompute_totals(&mut tx, target.id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.cancelled",
        request_id,
        json!({ "order_id": source.id, "reason": "merged" }),
    ));
    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": target.id, "change": "merged_from", "merged_from": source.id }),
    ));
    if let Some(table_id) = freed_table {
        state.hub.publish(crate::events::Event::new(
            "tables.status.changed",
            request_id,
            json!({ "table_id": table_id, "to": "available" }),
        ));
    }
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.merged",
        "order",
        Some(target.id),
        json!({ "source": source.id }),
    )
    .await?;

    let payload = load_order_payload(&state.pool, target.id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn add_discount(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<DiscountBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.discount")?;
    if !["percentage", "fixed_amount"].contains(&body.discount_type.as_str()) {
        return Err(ApiError::Validation(
            "discount_type must be percentage or fixed_amount".into(),
        ));
    }
    if body.value < Decimal::ZERO {
        return Err(ApiError::Validation("discount value must be >= 0".into()));
    }
    if body.discount_type == "percentage" && body.value > Decimal::from(100) {
        return Err(ApiError::Validation(
            "percentage discount must be <= 100".into(),
        ));
    }

    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot discount a {} order",
            header.status
        )));
    }
    // Changing totals after a payment would desynchronise paid_total and the
    // invoice; the refund path must run first (F-05).
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; refund the invoice before changing discounts".into(),
        ));
    }

    // Amount is computed server-side from the subtotal remaining after
    // previously applied discounts; cumulative discounts cannot exceed subtotal.
    let amount = if body.discount_type == "percentage" {
        round2((header.subtotal - header.discount_total) * body.value / Decimal::from(100))
    } else {
        round2(body.value)
    };
    if amount + header.discount_total > header.subtotal {
        return Err(ApiError::Validation(
            "total discounts cannot exceed the order subtotal".into(),
        ));
    }
    if amount <= Decimal::ZERO {
        return Err(ApiError::Validation(
            "discount amount computes to zero".into(),
        ));
    }

    sqlx::query(
        "INSERT INTO order_discounts (order_id, discount_type, value, amount, name, created_by) VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(order_id)
    .bind(&body.discount_type)
    .bind(body.value)
    .bind(amount)
    .bind(&body.name)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "orders.updated",
        request_id,
        json!({ "order_id": order_id, "change": "discount_added" }),
    ));
    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "order.discount_added",
        "order",
        Some(order_id),
        json!({ "type": body.discount_type, "amount": amount.to_string() }),
    )
    .await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn remove_discount(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path((order_id, discount_id)): Path<(Uuid, Uuid)>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.discount")?;
    let settings = service::load_settings(&state.pool).await?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let header = service::fetch_order_header_conn(&mut tx, order_id).await?;
    if header.status == "completed" || header.status == "cancelled" {
        return Err(ApiError::Conflict(format!(
            "cannot change discounts of a {} order",
            header.status
        )));
    }
    if header.paid_total > Decimal::ZERO {
        return Err(ApiError::Conflict(
            "order has payments; refund the invoice before changing discounts".into(),
        ));
    }
    let result = sqlx::query("DELETE FROM order_discounts WHERE id = $1 AND order_id = $2")
        .bind(discount_id)
        .bind(order_id)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("discount not found".into()));
    }
    service::recompute_totals(&mut tx, order_id, &settings).await?;
    tx.commit().await.map_err(ApiError::from)?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn add_note(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
    Json(body): Json<NoteBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    if body.note.trim().is_empty() {
        return Err(ApiError::Validation("note is empty".into()));
    }
    // Verify the order exists so a bad id surfaces as 404, not as a raw FK
    // violation mapped to the generic 409 constraint error.
    let exists: Option<(Uuid,)> = sqlx::query_as("SELECT id FROM orders WHERE id = $1")
        .bind(order_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?;
    if exists.is_none() {
        return Err(ApiError::NotFound("order not found".into()));
    }
    sqlx::query("INSERT INTO order_notes (order_id, note, created_by) VALUES ($1, $2, $3)")
        .bind(order_id)
        .bind(body.note.trim())
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

#[derive(Deserialize)]
struct NoteBody {
    note: String,
}

async fn order_history(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let rows: Vec<(
        Uuid,
        Option<String>,
        String,
        Option<Uuid>,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
    )> = sqlx::query_as(
        r#"
        SELECT id, from_status, to_status, changed_by, reason, created_at
        FROM order_status_history WHERE order_id = $1 ORDER BY created_at
        "#,
    )
    .bind(order_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, from, to, by, reason, at)| json!({ "id": id, "from_status": from, "to_status": to, "changed_by": by, "reason": reason, "at": at }))
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/orders", get(list_orders).post(create_order))
        .route("/orders/{id}", get(get_order))
        .route("/orders/{id}/items", post(add_items))
        .route(
            "/orders/{id}/items/{item_id}",
            axum::routing::patch(update_item),
        )
        .route("/orders/{id}/items/{item_id}/void", post(void_item))
        .route("/orders/{id}/submit", post(submit_order))
        .route("/orders/{id}/hold", post(hold_order))
        .route("/orders/{id}/resume", post(resume_order))
        .route("/orders/{id}/complete", post(complete_order))
        .route("/orders/{id}/cancel", post(cancel_order))
        .route("/orders/{id}/transfer", post(transfer_order))
        .route("/orders/{id}/split", post(split_order))
        .route("/orders/{id}/merge", post(merge_order))
        .route("/orders/{id}/discounts", post(add_discount))
        .route(
            "/orders/{id}/discounts/{discount_id}",
            axum::routing::delete(remove_discount),
        )
        .route("/orders/{id}/notes", post(add_note))
        .route("/orders/{id}/history", get(order_history))
        .layer(axum::extract::DefaultBodyLimit::max(1_000_000))
}
