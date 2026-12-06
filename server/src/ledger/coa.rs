//! Chart of accounts: the posting codes, the tender mapping and the accounts
//! API. Split out of `ledger` — the public path is still `ledger::CASH`,
//! `ledger::tender_account`.

use axum::extract::State;
use axum::Json;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{created, ok};
use crate::state::{AppState, RequestId};

use super::posting::money;
use super::wire::{LedgerAccount, LedgerAccountType};

// ---------------------------------------------------------------------------
// Chart-of-accounts codes used by the generated postings (D-16)
// ---------------------------------------------------------------------------

pub const CASH: &str = "1000";
pub const BANK_CARD: &str = "1010";
pub const OTHER_TENDER: &str = "1050";
pub const INVENTORY: &str = "1200";
pub const SUPPLIER_PAYABLES: &str = "2000";
pub const VAT_PAYABLE: &str = "2100";
pub const CUSTOMER_DEPOSITS: &str = "2200";
pub const SALES_REVENUE: &str = "4000";
pub const SALES_DISCOUNTS: &str = "4100";

/// Tender account for a payment-method code (`payment_methods.code`).
pub fn tender_account(method_code: &str) -> &'static str {
    match method_code {
        "cash" => CASH,
        "card" => BANK_CARD,
        _ => OTHER_TENDER,
    }
}

pub(super) async fn list_accounts(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.view")?;
    let rows: Vec<(Uuid, String, String, String, LedgerAccountType, bool, bool)> = sqlx::query_as(
        r#"
        SELECT id, code, name_ar, name_en, type, is_system, is_active
        FROM ledger_accounts ORDER BY code
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let totals: Vec<(Uuid, Decimal, Decimal)> = sqlx::query_as(
        r#"
        SELECT account_id, COALESCE(SUM(debit), 0), COALESCE(SUM(credit), 0)
        FROM ledger_lines GROUP BY account_id
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let mut by_account: std::collections::HashMap<Uuid, (Decimal, Decimal)> =
        std::collections::HashMap::new();
    for (id, debit, credit) in totals {
        by_account.insert(id, (debit, credit));
    }

    let items: Vec<LedgerAccount> = rows
        .into_iter()
        .map(
            |(id, code, name_ar, name_en, account_type, is_system, is_active)| {
                let (debit, credit) = by_account.get(&id).copied().unwrap_or_default();
                LedgerAccount {
                    id,
                    code,
                    name_ar,
                    name_en,
                    account_type,
                    is_system,
                    is_active,
                    total_debit: money(debit),
                    total_credit: money(credit),
                    balance: money(debit - credit),
                }
            },
        )
        .collect();

    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
pub(super) struct CreateAccountBody {
    code: String,
    #[serde(default)]
    name_ar: Option<String>,
    #[serde(default)]
    name_en: Option<String>,
    #[serde(default)]
    name: Option<String>,
    r#type: String,
}

pub(super) async fn create_account(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateAccountBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.post")?;
    let code = body.code.trim();
    if code.is_empty() || !code.chars().all(|c| c.is_ascii_digit()) {
        return Err(ApiError::Validation(
            "account code must be numeric (e.g. 5010)".into(),
        ));
    }
    if !["asset", "liability", "equity", "revenue", "expense"].contains(&body.r#type.as_str()) {
        return Err(ApiError::Validation(
            "account type must be asset, liability, equity, revenue or expense".into(),
        ));
    }
    let fallback = body.name.as_deref().unwrap_or(code);
    let name_ar = body
        .name_ar
        .as_deref()
        .unwrap_or(fallback)
        .trim()
        .to_string();
    let name_en = body
        .name_en
        .as_deref()
        .unwrap_or(fallback)
        .trim()
        .to_string();
    if name_ar.is_empty() || name_en.is_empty() {
        return Err(ApiError::Validation("account name is required".into()));
    }

    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO ledger_accounts (code, name_ar, name_en, type) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(code)
    .bind(&name_ar)
    .bind(&name_en)
    .bind(&body.r#type)
    .fetch_one(&state.pool)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict(format!("account code {code} already exists"))
        }
        _ => ApiError::from(e),
    })?;

    Ok(created(
        &request_id.to_string(),
        json!({ "id": id, "code": code, "name_ar": name_ar, "name_en": name_en, "type": body.r#type }),
    ))
}
