//! Customer-facing device channels (Product Scope v1.1): QR Menu and the
//! Self-Service Kiosk. Customers never log in — the DEVICE is the identity
//! (registered + authorized by an administrator, app_type `qr` | `kiosk`).
//!
//! These routes authenticate with the device pair (X-Device-Id +
//! X-Device-Token headers) and are deliberately narrow: menu read, order
//! creation (unpaid, source derived from the device), and read-back of the
//! order the device itself created. Payment, listing other orders, and
//! mutations stay in the POS/cashier lane.
use axum::extract::{FromRequestParts, Path, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use super::{create_order_core, load_order_payload, CreateOrderCore, NewItemInput};
use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::response::ok;
use crate::state::{AppState, RequestId};

/// Device identity resolved from the request headers: the device must be
/// authorized and of a customer-facing order-channel type (`qr` | `kiosk`).
struct DeviceIdentity {
    device_id: Uuid,
    app_type: String,
}

struct DeviceHeaders {
    device_id: Option<String>,
    device_token: Option<String>,
}

impl FromRequestParts<AppState> for DeviceHeaders {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let get = |name: &str| {
            parts
                .headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
        };
        Ok(DeviceHeaders {
            device_id: get("x-device-id"),
            device_token: get("x-device-token"),
        })
    }
}

async fn device_identity(state: &AppState, headers: &DeviceHeaders) -> ApiResult<DeviceIdentity> {
    let (Some(id), Some(token)) = (&headers.device_id, &headers.device_token) else {
        return Err(ApiError::Unauthorized);
    };
    let Ok(device_uuid) = Uuid::parse_str(id) else {
        return Err(ApiError::Unauthorized);
    };
    let row: Option<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT id, app_type FROM devices
        WHERE id = $1
          AND device_token_hash = $2
          AND status = 'authorized'
          AND app_type IN ('qr', 'kiosk')
        "#,
    )
    .bind(device_uuid)
    .bind(service::sha256_hex(token))
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let Some((device_id, app_type)) = row else {
        return Err(ApiError::Unauthorized);
    };
    Ok(DeviceIdentity {
        device_id,
        app_type,
    })
}

// ---------------------------------------------------------------------------
// GET /device/menu — server-truth menu bundle for the channel
// ---------------------------------------------------------------------------

async fn menu(
    State(state): State<AppState>,
    headers: DeviceHeaders,
    RequestId(request_id): RequestId,
) -> ApiResult<axum::response::Response> {
    device_identity(&state, &headers).await?;

    let categories: Vec<serde_json::Value> =
        sqlx::query_as::<_, (Uuid, String, Option<String>, i32, bool)>(
            "SELECT id, name, color, sort_order, is_active FROM categories ORDER BY sort_order, name",
        )
        .fetch_all(&state.pool)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|(id, name, color, sort_order, is_active)| {
            json!({ "id": id, "name": name, "color": color, "sort_order": sort_order, "is_active": is_active })
        })
        .collect();

    let products: Vec<serde_json::Value> =
        sqlx::query_as::<_, (Uuid, Option<Uuid>, String, String, Option<String>, String, Option<String>, bool, i32)>(
            r#"
            SELECT id, category_id, sku, name, description, price::text, image_path, is_active, sort_order
            FROM products WHERE deleted_at IS NULL
            ORDER BY sort_order, name
            "#,
        )
        .fetch_all(&state.pool)
        .await
        .map_err(ApiError::from)?
        .into_iter()
        .map(|(id, category_id, sku, name, description, price, image_path, is_active, sort_order)| {
            json!({
                "id": id, "category_id": category_id, "sku": sku, "name": name,
                "description": description, "price": price, "image_path": image_path,
                "is_active": is_active, "sort_order": sort_order,
            })
        })
        .collect();

    let modifiers: Vec<serde_json::Value> = sqlx::query_as::<_, (Uuid, String, String, bool)>(
        "SELECT id, name, price::text, is_active FROM modifiers ORDER BY name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?
    .into_iter()
    .map(|(id, name, price, is_active)| {
        json!({ "id": id, "name": name, "price": price, "is_active": is_active })
    })
    .collect();

    let links: Vec<serde_json::Value> = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT product_id, modifier_id FROM product_modifiers ORDER BY product_id, sort_order",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?
    .into_iter()
    .map(
        |(product_id, modifier_id)| json!({ "product_id": product_id, "modifier_id": modifier_id }),
    )
    .collect();

    Ok(ok(
        &request_id.to_string(),
        json!({
            "categories": categories,
            "products": products,
            "modifiers": modifiers,
            "product_modifiers": links,
        }),
    ))
}

// ---------------------------------------------------------------------------
// POST /device/orders — unpaid order creation, source = device app_type
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct DeviceOrderBody {
    /// Caller-supplied idempotency reference (recommended: a UUID generated
    /// when the customer confirms). Replays with the same ref return the
    /// original order instead of creating a duplicate.
    #[serde(default)]
    client_ref: Option<String>,
    #[serde(default)]
    order_type: Option<String>,
    #[serde(default)]
    table_id: Option<Uuid>,
    #[serde(default)]
    guest_count: Option<i32>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    items: Vec<NewItemInput>,
}

async fn create_device_order(
    State(state): State<AppState>,
    headers: DeviceHeaders,
    RequestId(request_id): RequestId,
    Json(body): Json<DeviceOrderBody>,
) -> ApiResult<axum::response::Response> {
    let identity = device_identity(&state, &headers).await?;
    if body.items.is_empty() {
        return Err(ApiError::Validation("order has no items".into()));
    }
    let client_ref = body
        .client_ref
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    if let Some(r) = client_ref {
        if r.len() > 64 {
            return Err(ApiError::Validation(
                "client_ref must be 64 characters or fewer".into(),
            ));
        }
    }

    let result = create_order_core(CreateOrderCore {
        pool: &state.pool,
        hub: &state.hub,
        request_id,
        order_type: body.order_type.clone(),
        table_id: body.table_id,
        guest_count: body.guest_count,
        notes: body.notes.clone(),
        items: &body.items,
        order_source: &identity.app_type,
        source_device_id: Some(identity.device_id),
        client_ref,
        opened_by: None,
        opened_by_name: None,
    })
    .await?;

    if result.replayed {
        Ok(ok(&request_id.to_string(), result.payload))
    } else {
        Ok(crate::response::created(
            &request_id.to_string(),
            result.payload,
        ))
    }
}

// ---------------------------------------------------------------------------
// GET /device/orders/{id} and /{id}/status — read-back restricted to THIS
// device's own order (privacy, scope v1.1 §2.3)
// ---------------------------------------------------------------------------

async fn own_order_guard(
    state: &AppState,
    headers: &DeviceHeaders,
    order_id: Uuid,
) -> ApiResult<()> {
    let identity = device_identity(state, headers).await?;
    let owner: Option<(Option<Uuid>,)> =
        sqlx::query_as("SELECT source_device_id FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let Some((Some(source_device_id),)) = owner else {
        return Err(ApiError::NotFound("order not found".into()));
    };
    if source_device_id != identity.device_id {
        // Same 404 as "missing": a public identity must not learn whether
        // another customer's order id exists.
        return Err(ApiError::NotFound("order not found".into()));
    }
    Ok(())
}

async fn device_order_readback(
    State(state): State<AppState>,
    headers: DeviceHeaders,
    RequestId(request_id): RequestId,
    Path(order_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    own_order_guard(&state, &headers, order_id).await?;
    let payload = load_order_payload(&state.pool, order_id).await?;
    Ok(ok(&request_id.to_string(), payload))
}

async fn device_order_status(
    State(state): State<AppState>,
    headers: DeviceHeaders,
    RequestId(request_id): RequestId,
    Path(order_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    own_order_guard(&state, &headers, order_id).await?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT status, order_source FROM orders WHERE id = $1")
            .bind(order_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let Some((status, order_source)) = row else {
        return Err(ApiError::NotFound("order not found".into()));
    };
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": order_id, "status": status, "order_source": order_source }),
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/device/menu", get(menu))
        .route("/device/orders", post(create_device_order))
        .route("/device/orders/{id}", get(device_order_readback))
        .route("/device/orders/{id}/status", get(device_order_status))
}
