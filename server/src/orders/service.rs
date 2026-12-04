//! Order domain service (Phase 3 POS core, order-workflows + financial-integrity
//! skills). All rules are enforced here inside PostgreSQL transactions — never
//! in API handlers, never in the client.
//!
//! State machine (documented in docs/DECISIONS.md):
//!   draft → held | submitted | cancelled
//!   held  → draft | submitted | cancelled
//!   submitted → completed (full payment) | cancelled (only when paid_total = 0)
//!   completed/cancelled are terminal.

use chrono::Utc;
use rust_decimal::Decimal;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::money::round2;

pub const VALID_TRANSITIONS: &[(&str, &str)] = &[
    ("draft", "held"),
    ("draft", "submitted"),
    ("draft", "cancelled"),
    ("held", "draft"),
    ("held", "submitted"),
    ("held", "cancelled"),
    ("submitted", "completed"),
    ("submitted", "cancelled"),
];

pub fn transition_allowed(from: &str, to: &str) -> bool {
    VALID_TRANSITIONS
        .iter()
        .any(|(f, t)| *f == from && *t == to)
}

/// Fetch restaurant settings needed for totals (single active tax rate model
/// for Phase 3; the full tax module lands with accounting in Phase 6).
pub struct Settings {
    pub tax_rate: Decimal,
    pub tax_inclusive: bool,
    pub base_currency: String,
}

pub const ORDER_SOURCES: [&str; 5] = ["pos", "qr", "kiosk", "waiter", "delivery"];

/// Validate an `order_source` filter/report parameter. POST bodies never
/// carry it — the channel is derived from the authenticated device identity.
pub fn validated_source(raw: Option<&str>) -> ApiResult<Option<String>> {
    match raw {
        None | Some("") => Ok(None),
        Some(v) if ORDER_SOURCES.contains(&v) => Ok(Some(v.to_string())),
        Some(other) => Err(ApiError::Validation(format!(
            "unknown order source '{other}'; expected one of {ORDER_SOURCES:?}"
        ))),
    }
}

pub async fn load_settings(pool: &PgPool) -> ApiResult<Settings> {
    let row: Option<(Decimal, bool, String)> = sqlx::query_as(
        "SELECT tax_rate, tax_inclusive, base_currency_code FROM restaurant_settings LIMIT 1",
    )
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;
    let Some((tax_rate, tax_inclusive, base_currency)) = row else {
        return Err(ApiError::internal(
            "restaurant_settings row missing — database not initialized",
        ));
    };
    Ok(Settings {
        tax_rate,
        tax_inclusive,
        base_currency,
    })
}

/// Recompute order totals from items + discounts and persist them atomically.
/// This is the ONLY path that mutates order money columns, so reports can
/// trust orders.* columns as a cache of the line-level truth.
///
/// tax model (exclusive default): net = subtotal - discounts (>= 0);
/// tax = round2(net * rate); total = net + tax.
/// inclusive model: total = net; tax = round2(net * rate / (1 + rate)).
#[allow(clippy::too_many_arguments)]
pub async fn recompute_totals(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    settings: &Settings,
) -> ApiResult<(Decimal, Decimal, Decimal, Decimal, Decimal)> {
    let (subtotal,): (Decimal,) = sqlx::query_as(
        "SELECT COALESCE(SUM(line_total), 0) FROM order_items WHERE order_id = $1 AND status <> 'void'",
    )
    .bind(order_id)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    let (discount_total,): (Decimal,) =
        sqlx::query_as("SELECT COALESCE(SUM(amount), 0) FROM order_discounts WHERE order_id = $1")
            .bind(order_id)
            .fetch_one(&mut **tx)
            .await
            .map_err(ApiError::from)?;

    let net = subtotal - discount_total;
    if net < Decimal::ZERO {
        return Err(ApiError::Conflict("discounts exceed subtotal".into()));
    }

    // net_total is the taxable base; `total = net_total + tax` holds for both
    // models, which is exactly what `orders_totals_check` enforces now.
    let (tax_total, net_total, total) = if settings.tax_inclusive {
        let total = net;
        let tax = round2(total * settings.tax_rate / (Decimal::ONE + settings.tax_rate));
        (tax, total - tax, total)
    } else {
        let tax = round2(net * settings.tax_rate);
        (tax, net, net + tax)
    };

    sqlx::query(
        r#"
        UPDATE orders
        SET subtotal = $2, discount_total = $3, tax_total = $4, net_total = $5, total = $6,
            version = version + 1, updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(order_id)
    .bind(subtotal)
    .bind(discount_total)
    .bind(tax_total)
    .bind(net_total)
    .bind(total)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    Ok((subtotal, discount_total, tax_total, total, Decimal::ZERO))
}

/// Record a status transition in the history table.
pub async fn record_transition(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    from: &str,
    to: &str,
    changed_by: Option<Uuid>,
    reason: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        "INSERT INTO order_status_history (order_id, from_status, to_status, changed_by, reason) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(order_id)
    .bind(from)
    .bind(to)
    .bind(changed_by)
    .bind(reason)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;
    Ok(())
}

/// Attach an order to a table: marks the table occupied and records history.
pub async fn occupy_table(
    tx: &mut Transaction<'_, Postgres>,
    table_id: Uuid,
    order_id: Uuid,
    changed_by: Option<Uuid>,
) -> ApiResult<()> {
    let current: (String, Option<Uuid>) = sqlx::query_as(
        "SELECT status, current_order_id FROM dining_tables WHERE id = $1 FOR UPDATE",
    )
    .bind(table_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("table not found".into()))?;

    let (status, existing_order) = current;
    if let Some(oid) = existing_order {
        if oid != order_id {
            return Err(ApiError::Conflict(
                "table is already occupied by another order".into(),
            ));
        }
    }
    if status == "out_of_service" {
        return Err(ApiError::Conflict("table is out of service".into()));
    }
    if status != "occupied" {
        sqlx::query("UPDATE dining_tables SET status = 'occupied', current_order_id = $2, updated_at = now() WHERE id = $1")
            .bind(table_id)
            .bind(order_id)
            .execute(&mut **tx)
            .await
            .map_err(ApiError::from)?;
        sqlx::query(
            "INSERT INTO table_status_history (table_id, from_status, to_status, order_id, changed_by) VALUES ($1, $2, 'occupied', $3, $4)",
        )
        .bind(table_id)
        .bind(&status)
        .bind(order_id)
        .bind(changed_by)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    }
    Ok(())
}

/// Release a table when its order closes. Returns the freed table id so
/// callers can emit `tables.status.changed` events.
pub async fn release_table(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    changed_by: Option<Uuid>,
) -> ApiResult<Option<Uuid>> {
    let current: Option<(Uuid, Option<String>)> = sqlx::query_as(
        "SELECT id, status FROM dining_tables WHERE current_order_id = $1 FOR UPDATE",
    )
    .bind(order_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    let Some((table_id, old_status)) = current else {
        return Ok(None);
    };

    sqlx::query("UPDATE dining_tables SET status = 'available', current_order_id = NULL, updated_at = now() WHERE id = $1")
        .bind(table_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;

    sqlx::query(
        "INSERT INTO table_status_history (table_id, from_status, to_status, order_id, changed_by) VALUES ($1, $2, 'available', $3, $4)",
    )
    .bind(table_id)
    .bind(old_status.as_deref().unwrap_or("occupied"))
    .bind(order_id)
    .bind(changed_by)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    Ok(Some(table_id))
}

/// Move an order to another table (transfer endpoint).
pub async fn transfer_order_tables(
    tx: &mut Transaction<'_, Postgres>,
    order_id: Uuid,
    from_table_id: Uuid,
    to_table_id: Uuid,
    changed_by: Option<Uuid>,
) -> ApiResult<()> {
    if from_table_id == to_table_id {
        return Err(ApiError::Validation(
            "order is already on that table".into(),
        ));
    }

    // Free the source table.
    sqlx::query("UPDATE dining_tables SET status = 'available', current_order_id = NULL, updated_at = now() WHERE id = $1")
        .bind(from_table_id)
        .execute(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    sqlx::query(
        "INSERT INTO table_status_history (table_id, from_status, to_status, order_id, changed_by, reason) VALUES ($1, 'occupied', 'available', $2, $3, 'order transferred')",
    )
    .bind(from_table_id)
    .bind(order_id)
    .bind(changed_by)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    // Occupy the target table (validates availability + out-of-service).
    occupy_table(tx, to_table_id, order_id, changed_by).await?;
    Ok(())
}

/// Full order header row used by handlers.
pub struct OrderHeader {
    pub id: Uuid,
    pub status: String,
    pub table_id: Option<Uuid>,
    pub subtotal: Decimal,
    pub discount_total: Decimal,
    pub tax_total: Decimal,
    pub total: Decimal,
    pub paid_total: Decimal,
    pub version: i32,
}

pub async fn fetch_order_header(pool: &PgPool, order_id: Uuid) -> ApiResult<OrderHeader> {
    let mut conn = pool.acquire().await.map_err(ApiError::from)?;
    fetch_order_header_conn(&mut conn, order_id).await
}

/// Connection-bound variant: locks the row FOR UPDATE to serialize
/// concurrent mutations (double-submit protection at the domain level).
pub async fn fetch_order_header_conn(
    conn: &mut sqlx::PgConnection,
    order_id: Uuid,
) -> ApiResult<OrderHeader> {
    let row: Option<(
        Uuid,
        String,
        Option<Uuid>,
        Decimal,
        Decimal,
        Decimal,
        Decimal,
        Decimal,
        i32,
    )> = sqlx::query_as(
        r#"
        SELECT id, status, table_id, subtotal, discount_total, tax_total, total, paid_total, version
        FROM orders WHERE id = $1 FOR UPDATE
        "#,
    )
    .bind(order_id)
    .fetch_optional(conn)
    .await
    .map_err(ApiError::from)?;

    let Some((
        id,
        status,
        table_id,
        subtotal,
        discount_total,
        tax_total,
        total,
        paid_total,
        version,
    )) = row
    else {
        return Err(ApiError::NotFound("order not found".into()));
    };

    Ok(OrderHeader {
        id,
        status,
        table_id,
        subtotal,
        discount_total,
        tax_total,
        total,
        paid_total,
        version,
    })
}

/// Guard against stale concurrent edits (optimistic locking on version).
pub fn check_version(header: &OrderHeader, expected: Option<i32>) -> ApiResult<()> {
    if let Some(expected) = expected {
        if expected != header.version {
            return Err(ApiError::Stale(format!(
                "order was modified by someone else (current version {}, request version {})",
                header.version, expected
            )));
        }
    }
    Ok(())
}

/// Generate the next invoice number: INV-<year>-000123 (locked sequence row).
/// The year follows the restaurant's business timezone, not UTC, so a New
/// Year invoice never lands in the wrong fiscal year (F-15).
pub async fn next_invoice_number(tx: &mut Transaction<'_, Postgres>) -> ApiResult<String> {
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM restaurant_settings LIMIT 1")
        .fetch_one(&mut **tx)
        .await
        .map_err(ApiError::from)?;
    let local_now = Utc::now().with_timezone(&crate::time::parse_or_utc(&timezone));
    let year = local_now
        .format("%Y")
        .to_string()
        .parse::<i32>()
        .unwrap_or(1970);
    sqlx::query(
        "INSERT INTO invoice_sequences (prefix, year, last_number) VALUES ('INV', $1, 0) ON CONFLICT (prefix, year) DO NOTHING",
    )
    .bind(year)
    .execute(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    let (last,): (i64,) = sqlx::query_as(
        "UPDATE invoice_sequences SET last_number = last_number + 1 WHERE prefix = 'INV' AND year = $1 RETURNING last_number",
    )
    .bind(year)
    .fetch_one(&mut **tx)
    .await
    .map_err(ApiError::from)?;

    Ok(format!("INV-{year}-{last:06}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine_is_enforced() {
        assert!(transition_allowed("draft", "submitted"));
        assert!(transition_allowed("held", "submitted"));
        assert!(transition_allowed("submitted", "completed"));
        assert!(transition_allowed("submitted", "cancelled"));
        assert!(!transition_allowed("completed", "draft"));
        assert!(!transition_allowed("cancelled", "submitted"));
        assert!(!transition_allowed("completed", "cancelled"));
        assert!(!transition_allowed("draft", "completed"));
    }
}
