//! The stock-movement log.

use axum::extract::{Query, State};
use rust_decimal::Decimal;
use serde::Deserialize;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

#[derive(Deserialize)]
pub(super) struct MovementsQuery {
    #[serde(default)]
    item_id: Option<Uuid>,
    #[serde(default)]
    warehouse_id: Option<Uuid>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

pub(super) async fn list_movements(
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
