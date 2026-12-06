//! The trial balance for a date range. Split out of `ledger`.

use axum::extract::{Query, State};
use rust_decimal::Decimal;

use crate::error::{ApiError, ApiResult};
use crate::money::round2;
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::journal::{resolve_range, RangeQuery};
use super::posting::money;
use super::wire::{LedgerAccountType, TrialBalance, TrialBalanceRow};

#[derive(sqlx::FromRow)]
struct TrialRow {
    code: String,
    name_ar: String,
    name_en: String,
    kind: LedgerAccountType,
    debit: Decimal,
    credit: Decimal,
}

pub(super) async fn trial_balance(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<RangeQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;

    let rows: Vec<TrialRow> = sqlx::query_as(
        r#"
        SELECT a.code, a.name_ar, a.name_en, a.type AS kind,
               COALESCE(SUM(CASE WHEN e.id IS NOT NULL THEN l.debit ELSE 0 END), 0) AS debit,
               COALESCE(SUM(CASE WHEN e.id IS NOT NULL THEN l.credit ELSE 0 END), 0) AS credit
        FROM ledger_accounts a
        LEFT JOIN ledger_lines l ON l.account_id = a.id
        LEFT JOIN ledger_entries e ON e.id = l.entry_id AND e.entry_date BETWEEN $1 AND $2
        GROUP BY a.id, a.code, a.name_ar, a.name_en, a.type
        ORDER BY a.code
        "#,
    )
    .bind(range.from)
    .bind(range.to)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let mut debit_total = Decimal::ZERO;
    let mut credit_total = Decimal::ZERO;
    let mut items: Vec<TrialBalanceRow> = Vec::with_capacity(rows.len());
    for row in rows {
        let debit = round2(row.debit);
        let credit = round2(row.credit);
        debit_total += debit;
        credit_total += credit;
        let natural = match row.kind {
            LedgerAccountType::Asset | LedgerAccountType::Expense => debit - credit,
            _ => credit - debit,
        };
        items.push(TrialBalanceRow {
            code: row.code,
            name_ar: row.name_ar,
            name_en: row.name_en,
            account_type: row.kind,
            debit: money(debit),
            credit: money(credit),
            balance: money(natural),
        });
    }

    let currency: String =
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?
            .unwrap_or_else(|| "MAD".to_string());

    Ok(ok(
        &request_id.to_string(),
        TrialBalance {
            from: range.from.to_string(),
            to: range.to.to_string(),
            currency,
            items,
            debit_total: money(debit_total),
            credit_total: money(credit_total),
            balanced: round2(debit_total) == round2(credit_total),
        },
    ))
}
