//! Read paths: the paged order list and a single order's payload.

use axum::extract::{Path, Query, State};
use rust_decimal::Decimal;
use serde_json::json;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

use super::dto::ListQuery;
use super::payload::load_order_payload;
use super::service;

pub(super) async fn list_orders(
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

pub(super) async fn get_order(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(order_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}
