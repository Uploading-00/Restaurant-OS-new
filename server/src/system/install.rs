//! First-run installation wizard (Phase 9).
//!
//! Normal starts bootstrap the owner from the environment (`ROS_ADMIN_*`).
//! With `ROS_SETUP_WIZARD=true` the server instead waits for a human to create
//! the owner through this module, which is what a packaged installation needs:
//! no shared default password ships in the binary or the environment.
//!
//! Safety rules:
//! - The initialize endpoint only works while there is no active user. Once an
//!   owner exists it is permanently closed, so it can never be used to add an
//!   account to a running system.
//! - It lives in the rate-limited public router (no session exists yet).
//! - Restaurant name, timezone and currency are written to
//!   `restaurant_settings` in the same transaction as the owner.

use axum::extract::State;
use axum::response::{Html, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::money::parse_amount;
use crate::response::{created, ok};
use crate::state::{AppState, RequestId};

pub(crate) async fn owner_exists(state: &AppState) -> ApiResult<bool> {
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM users WHERE deleted_at IS NULL")
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;
    Ok(count > 0)
}

/// GET /setup/status — public, non-sensitive; the setup page and the desktop
/// clients use it to decide between the wizard and the login screen.
async fn status(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
) -> ApiResult<Response> {
    let exists = owner_exists(&state).await?;
    let settings: Option<(String, String, String)> = sqlx::query_as(
        "SELECT restaurant_name, timezone, base_currency_code FROM restaurant_settings LIMIT 1",
    )
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let (restaurant_name, timezone, currency) = settings.unwrap_or_else(|| {
        (
            "Restaurant OS".into(),
            "Africa/Casablanca".into(),
            "MAD".into(),
        )
    });

    Ok(ok(
        &request_id.to_string(),
        json!({
            "needs_setup": !exists,
            "setup_enabled": state.config.setup_wizard,
            "version": state.version,
            "restaurant_name": restaurant_name,
            "timezone": timezone,
            "base_currency_code": currency,
        }),
    ))
}

#[derive(Deserialize)]
struct InitializeBody {
    username: String,
    password: String,
    #[serde(default)]
    full_name: Option<String>,
    #[serde(default)]
    restaurant_name: Option<String>,
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    currency_code: Option<String>,
    #[serde(default)]
    tax_rate: Option<String>,
    #[serde(default)]
    tax_inclusive: Option<bool>,
    #[serde(default)]
    locale: Option<String>,
}

/// POST /setup/initialize — create the first owner and the restaurant profile.
async fn initialize(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    Json(body): Json<InitializeBody>,
) -> ApiResult<Response> {
    if !state.config.setup_wizard {
        return Err(ApiError::Conflict(
            "the setup wizard is disabled on this server (ROS_SETUP_WIZARD=false)".into(),
        ));
    }
    if owner_exists(&state).await? {
        return Err(ApiError::Conflict(
            "setup has already been completed; sign in instead".into(),
        ));
    }

    let username = body.username.trim().to_string();
    if username.len() < 3
        || username.len() > 64
        || !username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
    {
        return Err(ApiError::Validation(
            "username must be 3–64 characters: letters, digits, dot, underscore or dash".into(),
        ));
    }
    if body.password.chars().count() < 10 {
        return Err(ApiError::Validation(
            "the owner password must be at least 10 characters".into(),
        ));
    }

    // Morocco is the reference installation: MAD and Africa/Casablanca are the
    // defaults, editable before the first financial operation (ROS-LOC-001).
    let timezone = body.timezone.unwrap_or_else(|| "Africa/Casablanca".into());
    crate::time::parse(&timezone).map_err(|e| ApiError::Validation(format!("timezone: {e}")))?;
    let currency = body
        .currency_code
        .unwrap_or_else(|| "MAD".into())
        .trim()
        .to_uppercase();
    let currency_ok: Option<(String,)> =
        sqlx::query_as("SELECT code FROM currencies WHERE code = $1")
            .bind(&currency)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if currency_ok.is_none() {
        return Err(ApiError::Validation(format!(
            "unknown currency code {currency}"
        )));
    }

    let tax_rate = match body.tax_rate.as_deref() {
        Some(v) if !v.trim().is_empty() => {
            let rate = parse_amount(v).map_err(ApiError::Validation)?;
            if rate < rust_decimal::Decimal::ZERO || rate > rust_decimal::Decimal::ONE {
                return Err(ApiError::Validation(
                    "tax_rate must be a fraction between 0 and 1 (0.15 = 15%)".into(),
                ));
            }
            rate
        }
        _ => rust_decimal::Decimal::ZERO,
    };
    let locale = body.locale.unwrap_or_else(|| "ar".into());
    if !["ar", "en", "fr"].contains(&locale.as_str()) {
        return Err(ApiError::Validation("locale must be ar, en or fr".into()));
    }

    let restaurant_name = body
        .restaurant_name
        .unwrap_or_else(|| "Restaurant OS".into())
        .trim()
        .to_string();
    if restaurant_name.is_empty() {
        return Err(ApiError::Validation("restaurant name is required".into()));
    }
    let full_name = body
        .full_name
        .unwrap_or_else(|| "Owner".into())
        .trim()
        .to_string();

    let password_hash = service::hash_secret(&body.password)?;

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    // Serialize first-run initialization: two parallel wizard submissions must
    // not both succeed. The advisory lock is held until this transaction ends,
    // so the second submission sees the first one's committed owner row in the
    // count below and aborts with a conflict. (pg_advisory_xact_lock returns
    // void — execute it, never decode it.)
    const SETUP_LOCK_KEY: i64 = 0x524F_5300_0000_0001; // "ROS" + setup wizard
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(SETUP_LOCK_KEY)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    // Re-check inside the transaction: two parallel wizard submissions must
    // not both succeed.
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM users WHERE deleted_at IS NULL")
        .fetch_one(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    if count > 0 {
        return Err(ApiError::Conflict(
            "setup has already been completed; sign in instead".into(),
        ));
    }

    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (username, full_name, password_hash, is_active) VALUES ($1, $2, $3, TRUE) RETURNING id",
    )
    .bind(&username)
    .bind(&full_name)
    .bind(&password_hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict(format!("username {username} already exists"))
        }
        _ => ApiError::from(e),
    })?;

    sqlx::query(
        "INSERT INTO user_roles (user_id, role_id, granted_by)
         SELECT $1, r.id, NULL FROM roles r WHERE r.name = 'Owner' ON CONFLICT DO NOTHING",
    )
    .bind(user_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    let updated = sqlx::query(
        r#"
        UPDATE restaurant_settings
        SET restaurant_name = $1, timezone = $2, base_currency_code = $3,
            tax_rate = $4, tax_inclusive = $5, locale = $6
        WHERE id = (SELECT id FROM restaurant_settings LIMIT 1)
        "#,
    )
    .bind(&restaurant_name)
    .bind(timezone.trim())
    .bind(&currency)
    .bind(tax_rate)
    .bind(body.tax_inclusive.unwrap_or(false))
    .bind(&locale)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    // A fresh database is seeded by migration 0001; guard anyway.
    if updated.rows_affected() == 0 {
        sqlx::query(
            "INSERT INTO restaurant_settings (restaurant_name, timezone, base_currency_code, tax_rate, tax_inclusive, locale)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&restaurant_name)
        .bind(timezone.trim())
        .bind(&currency)
        .bind(tax_rate)
        .bind(body.tax_inclusive.unwrap_or(false))
        .bind(&locale)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;
    }

    // P7: the installation's first one-time recovery code — shown once in the
    // completion response below and stored only as its SHA-256 hash
    // (system/recovery.rs). The recorded install card is the owner's way back
    // in if every authorized device is ever revoked (F-24).
    let recovery_code = crate::system::recovery::generate_code();
    sqlx::query("INSERT INTO setup_recovery_codes (code_hash) VALUES ($1)")
        .bind(service::sha256_hex(&recovery_code))
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(user_id),
            username: Some(username.clone()),
            ip: None,
        },
        "system.setup_completed",
        "user",
        Some(user_id),
        json!({
            "restaurant_name": restaurant_name,
            "timezone": timezone,
            "recovery_code_issued": true,
        }),
    )
    .await?;

    tracing::info!(username = %username, "installation wizard completed — owner created");

    Ok(created(
        &request_id.to_string(),
        json!({
            "completed": true,
            "user_id": user_id,
            "username": username,
            "restaurant_name": restaurant_name,
            "timezone": timezone,
            "base_currency_code": currency,
            "recovery_code": crate::system::recovery::display_code(&recovery_code),
        }),
    ))
}

/// GET /setup — the wizard page itself. Self-contained: no external assets, so
/// it works on a LAN with no internet access.
async fn page() -> Html<&'static str> {
    Html(include_str!("setup_page.html"))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/setup/status", get(status))
        .route("/setup/initialize", post(initialize))
        .route("/setup", get(page))
}
