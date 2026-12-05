//! Warehouses: list/create, per-warehouse balances and transfers.

use axum::extract::{Path, State};
use axum::Json;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::record;
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::actor;
use super::ledger::post_movement_in;

#[derive(Deserialize)]
pub(super) struct WarehouseBody {
    code: String,
    name: String,
}

pub(super) async fn list_warehouses(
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

pub(super) async fn create_warehouse(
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
pub(super) async fn item_stock(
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
pub(super) struct TransferBody {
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
pub(super) async fn transfer_stock(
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
