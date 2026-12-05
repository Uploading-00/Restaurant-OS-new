//! Ticket firing: snapshot the affected order items into per-station tickets.
//! A library called from the orders module inside its transaction — split out
//! of `kds`, the public path is still `kds::fire_items`.

use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

#[derive(sqlx::FromRow)]
struct FireSource {
    order_item_id: Uuid,
    product_id: Uuid,
    product_name: String,
    quantity: i32,
    notes: Option<String>,
}

/// Fire the given order items into per-station tickets. Idempotent per item
/// (unique index on order_item_id) — re-firing the same items is a no-op.
/// Must run inside the caller's transaction.
pub async fn fire_items(
    tx: &mut sqlx::PgConnection,
    order_id: Uuid,
    item_ids: &[Uuid],
) -> ApiResult<Vec<Uuid>> {
    if item_ids.is_empty() {
        return Ok(vec![]);
    }

    // Snapshot the items (non-void only).
    let sources: Vec<FireSource> = sqlx::query_as(
        r#"
        SELECT oi.id AS order_item_id, oi.product_id, oi.product_name, oi.quantity, oi.notes
        FROM order_items oi
        WHERE oi.order_id = $1 AND oi.id = ANY($2) AND oi.status <> 'void'
        "#,
    )
    .bind(order_id)
    .bind(item_ids)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    if sources.is_empty() {
        return Ok(vec![]);
    }

    // The station each product belongs to; products without a station go to
    // the lowest-numbered active station ('Main' seeds display_order = 0).
    let mut ticket_ids: Vec<Uuid> = Vec::new();
    let mut by_station: std::collections::HashMap<Uuid, Vec<&FireSource>> =
        std::collections::HashMap::new();

    for src in &sources {
        let station_id: Option<Uuid> =
            sqlx::query_scalar("SELECT kds_station_id FROM products WHERE id = $1")
                .bind(src.product_id)
                .fetch_optional(&mut *tx)
                .await
                .map_err(ApiError::from)?
                .flatten();

        let station_id = match station_id {
            Some(id) => id,
            None => sqlx::query_scalar(
                r#"
                SELECT id FROM kds_stations WHERE is_active = TRUE
                ORDER BY display_order ASC, name ASC LIMIT 1
                "#,
            )
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?
            .ok_or_else(|| ApiError::Validation("no active KDS station configured".into()))?,
        };
        by_station.entry(station_id).or_default().push(src);
    }

    for (station_id, items) in by_station {
        let ticket_id: Uuid = sqlx::query_scalar(
            r#"
            INSERT INTO kds_tickets (order_id, station_id)
            VALUES ($1, $2)
            RETURNING id
            "#,
        )
        .bind(order_id)
        .bind(station_id)
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;

        for src in items {
            sqlx::query(
                r#"
                INSERT INTO kds_ticket_items (ticket_id, order_item_id, product_name, quantity, notes)
                VALUES ($1, $2, $3, $4, $5)
                ON CONFLICT (order_item_id) DO NOTHING
                "#,
            )
            .bind(ticket_id)
            .bind(src.order_item_id)
            .bind(&src.product_name)
            .bind(src.quantity)
            .bind(&src.notes)
            .execute(&mut *tx)
            .await
            .map_err(ApiError::from)?;
        }
        ticket_ids.push(ticket_id);
    }

    Ok(ticket_ids)
}
