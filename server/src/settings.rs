//! Restaurant settings (spec 5 / admin). The admin Settings screen used to
//! save nothing; this module is the single read/write surface for the
//! singleton `restaurant_settings` row.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

/// The settings singleton as `GET /system/settings` returns it (and as
/// `PUT /system/settings` accepts it; `tax_rate` is a decimal string both
/// ways). Exported to `packages/types/src/generated/` by ts-rs.
#[derive(Debug, sqlx::FromRow, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Settings {
    pub restaurant_name: String,
    pub legal_name: Option<String>,
    pub address: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub timezone: String,
    pub base_currency_code: String,
    #[serde(with = "crate::money::decimal_string")]
    #[ts(type = "string")]
    pub tax_rate: Decimal,
    pub tax_inclusive: bool,
    #[ts(type = "\"ar\" | \"en\" | \"fr\"")]
    pub locale: String,
}

async fn get_settings(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("system.configuration")?;
    let row: Settings = sqlx::query_as(
        r#"
        SELECT restaurant_name, legal_name, address, phone, email, timezone,
               base_currency_code, tax_rate, tax_inclusive, locale
        FROM restaurant_settings LIMIT 1
        "#,
    )
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::internal("restaurant_settings row missing"))?;
    Ok(ok(&request_id.to_string(), row))
}

#[derive(Deserialize)]
struct UpdateSettingsBody {
    restaurant_name: String,
    #[serde(default)]
    legal_name: Option<String>,
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    phone: Option<String>,
    #[serde(default)]
    email: Option<String>,
    timezone: String,
    base_currency_code: String,
    tax_rate: String,
    tax_inclusive: bool,
    locale: String,
}

async fn update_settings(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<UpdateSettingsBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.configuration")?;

    let name = body.restaurant_name.trim();
    if name.is_empty() {
        return Err(ApiError::Validation("restaurant name is required".into()));
    }
    if !["ar", "en", "fr"].contains(&body.locale.as_str()) {
        return Err(ApiError::Validation("locale must be ar, en or fr".into()));
    }
    // Reject an unknown zone at save time instead of accepting free text and
    // later reading it as UTC (ROS-LOC-002).
    crate::time::parse(&body.timezone).map_err(ApiError::Validation)?;
    let tax_rate: Decimal = body
        .tax_rate
        .trim()
        .parse()
        .map_err(|_| ApiError::Validation("tax_rate must be a decimal".into()))?;
    if tax_rate < Decimal::ZERO || tax_rate > Decimal::ONE {
        return Err(ApiError::Unprocessable(
            "tax_rate must be between 0 and 1".into(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let current: Settings = sqlx::query_as(
        r#"
        SELECT restaurant_name, legal_name, address, phone, email, timezone,
               base_currency_code, tax_rate, tax_inclusive, locale
        FROM restaurant_settings LIMIT 1 FOR UPDATE
        "#,
    )
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::internal("restaurant_settings row missing"))?;

    let currency_exists: Option<(String,)> =
        sqlx::query_as("SELECT code FROM currencies WHERE code = $1 AND is_active")
            .bind(&body.base_currency_code)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if currency_exists.is_none() {
        return Err(ApiError::Validation(format!(
            "unknown or inactive currency {}",
            body.base_currency_code
        )));
    }

    // Changing the base currency after trading began would desynchronise
    // existing orders/payments/invoices from new ones (F-07).
    if current.base_currency_code != body.base_currency_code {
        let (traded,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM payments WHERE status = 'completed'")
                .fetch_one(&mut *tx)
                .await
                .map_err(ApiError::from)?;
        if traded > 0 {
            return Err(ApiError::Conflict(
                "base currency cannot change after payments were recorded".into(),
            ));
        }
    }

    sqlx::query(
        r#"
        UPDATE restaurant_settings SET
            restaurant_name = $1, legal_name = $2, address = $3, phone = $4, email = $5,
            timezone = $6, base_currency_code = $7, tax_rate = $8, tax_inclusive = $9,
            locale = $10, updated_at = now(), updated_by = $11
        WHERE TRUE
        "#,
    )
    .bind(name)
    .bind(&body.legal_name)
    .bind(&body.address)
    .bind(&body.phone)
    .bind(&body.email)
    .bind(body.timezone.trim())
    .bind(&body.base_currency_code)
    .bind(tax_rate)
    .bind(body.tax_inclusive)
    .bind(&body.locale)
    .bind(auth.user_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "settings.updated",
        "restaurant_settings",
        None,
        json!({
            "before": &current,
            "after": {
                "restaurant_name": name,
                "timezone": body.timezone.trim(),
                "base_currency_code": body.base_currency_code,
                "tax_rate": tax_rate.to_string(),
                "tax_inclusive": body.tax_inclusive,
                "locale": body.locale,
            },
        }),
    )
    .await?;

    let row: Settings = sqlx::query_as(
        r#"
        SELECT restaurant_name, legal_name, address, phone, email, timezone,
               base_currency_code, tax_rate, tax_inclusive, locale
        FROM restaurant_settings LIMIT 1
        "#,
    )
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(ok(&request_id.to_string(), row))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/system/settings", get(get_settings).put(update_settings))
}
