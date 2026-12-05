//! Product ingredient links (recipes).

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

#[derive(Deserialize)]
pub(super) struct IngredientLink {
    inventory_item_id: Uuid,
    quantity: Decimal,
}

#[derive(Deserialize)]
pub(super) struct IngredientsBody {
    links: Vec<IngredientLink>,
}

pub(super) async fn set_product_ingredients(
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

pub(super) async fn get_product_ingredients(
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
