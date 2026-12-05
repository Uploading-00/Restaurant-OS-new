//! Core ledger helpers, shared with purchasing and order consumption.

use rust_decimal::Decimal;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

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
