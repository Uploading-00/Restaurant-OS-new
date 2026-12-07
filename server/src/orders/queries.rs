//! Read paths: the paged order list and a single order's payload.

use axum::extract::{Path, Query, State};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, page_offset, resolve_page, Paged};
use crate::state::{AppState, RequestId};

use super::dto::ListQuery;
use super::payload::load_order_payload;
use super::service;
use super::wire::OrderListItem;

pub(super) async fn list_orders(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let (page, page_size) = resolve_page(q.page, q.page_size, 50, 100);
    let mine = q.mine.unwrap_or(false);
    let source = service::validated_source(q.source.as_deref())?;

    let items: Vec<OrderListItem> = sqlx::query_as(
        r#"
        SELECT id, order_number, order_type, order_source, status, table_id, total, paid_total,
               (total - paid_total) AS due_total, currency, created_at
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
    .bind(page_offset(page, page_size))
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
