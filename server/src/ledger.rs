//! General ledger — double-entry journal (spec §9 finance).
//!
//! Design (decision D-16, documented in docs/DECISIONS.md):
//! - The chart of accounts is seeded with the conservative baseline that the
//!   implemented flows need; adding accounts is allowed, editing system
//!   accounts is not.
//! - Every posting is balanced. Unbalanced manual entries are refused with
//!   HTTP 422 and the exact difference, and the stored sum is re-verified
//!   inside the same transaction before commit.
//! - Generated entries are linked to their source document (`payment`,
//!   `invoice`, `purchase_receipt`) and carry the acting user; a unique index
//!   makes duplicate posting of the same source impossible.
//! - Locked accounting periods accept no postings at all — manual, generated
//!   or reversal.
//! - Corrections are reversals only; a posted entry is never edited.
//!
//! Cost of goods sold is intentionally not posted: the system has no inventory
//! valuation policy (D-12 is "last receipt" for reference only), so inventing
//! COGS would be a new accounting policy rather than an implementation detail.

use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::money::{parse_amount, round2};
use crate::rbac::middleware::AuthContext;
use crate::response::{created, ok, Paged};
use crate::state::{AppState, RequestId};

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

// ---------------------------------------------------------------------------
// Posting primitives
// ---------------------------------------------------------------------------

/// One journal line, addressed by account code.
pub struct Line {
    pub account_code: String,
    pub debit: Decimal,
    pub credit: Decimal,
}

impl Line {
    pub fn debit(code: &str, amount: Decimal) -> Self {
        Self {
            account_code: code.to_string(),
            debit: round2(amount),
            credit: Decimal::ZERO,
        }
    }

    pub fn credit(code: &str, amount: Decimal) -> Self {
        Self {
            account_code: code.to_string(),
            debit: Decimal::ZERO,
            credit: round2(amount),
        }
    }
}

/// Local business date (restaurant timezone) — the entry date of generated
/// postings, so the ledger day matches the X/Z day (D-13).
pub async fn business_date(pool: &PgPool) -> ApiResult<NaiveDate> {
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM restaurant_settings LIMIT 1")
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?
        .unwrap_or_else(|| "UTC".to_string());
    Ok(crate::time::local_date(
        Utc::now(),
        crate::time::parse_or_utc(&timezone),
    ))
}

pub async fn business_date_conn(conn: &mut sqlx::PgConnection) -> ApiResult<NaiveDate> {
    let timezone: String = sqlx::query_scalar("SELECT timezone FROM restaurant_settings LIMIT 1")
        .fetch_optional(&mut *conn)
        .await
        .map_err(ApiError::from)?
        .unwrap_or_else(|| "UTC".to_string());
    Ok(crate::time::local_date(
        Utc::now(),
        crate::time::parse_or_utc(&timezone),
    ))
}

/// Money rendered with a fixed two-decimal scale (JSON carries amounts as
/// strings, ADR-003), so an untouched account reports `0.00`, not `0`.
fn money(value: Decimal) -> String {
    format!("{:.2}", round2(value))
}

fn period_of(date: NaiveDate) -> String {
    format!("{:04}-{:02}", date.year(), date.month())
}

async fn ensure_period_open(conn: &mut sqlx::PgConnection, date: NaiveDate) -> ApiResult<()> {
    let locked: Option<(String,)> =
        sqlx::query_as("SELECT period FROM ledger_periods WHERE period = $1")
            .bind(period_of(date))
            .fetch_optional(&mut *conn)
            .await
            .map_err(ApiError::from)?;
    if let Some((period,)) = locked {
        return Err(ApiError::Conflict(format!(
            "accounting period {period} is locked"
        )));
    }
    Ok(())
}

async fn account_id(conn: &mut sqlx::PgConnection, code: &str) -> ApiResult<Uuid> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM ledger_accounts WHERE code = $1 AND is_active")
            .bind(code)
            .fetch_optional(&mut *conn)
            .await
            .map_err(ApiError::from)?;
    row.map(|(id,)| id)
        .ok_or_else(|| ApiError::Validation(format!("unknown account code {code}")))
}

/// Post a balanced entry. Re-posting the same source document is a no-op
/// (returns `None`), which makes automatic posting safely retryable.
#[allow(clippy::too_many_arguments)]
pub async fn post_entry(
    conn: &mut sqlx::PgConnection,
    source_type: &str,
    source_id: Option<Uuid>,
    entry_date: NaiveDate,
    memo: &str,
    posted_by: Option<Uuid>,
    reverses_entry_id: Option<Uuid>,
    lines: Vec<Line>,
) -> ApiResult<Option<Uuid>> {
    let lines: Vec<Line> = lines
        .into_iter()
        .filter(|l| l.debit > Decimal::ZERO || l.credit > Decimal::ZERO)
        .collect();
    if lines.is_empty() {
        return Ok(None);
    }

    // One generated entry per source document (payment / invoice / reversal).
    if let Some(source_id) = source_id {
        if matches!(source_type, "payment" | "invoice" | "reversal") {
            let existing: Option<(Uuid,)> = sqlx::query_as(
                "SELECT id FROM ledger_entries WHERE source_type = $1 AND source_id = $2",
            )
            .bind(source_type)
            .bind(source_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(ApiError::from)?;
            if let Some((id,)) = existing {
                return Ok(Some(id));
            }
        }
    }

    ensure_period_open(&mut *conn, entry_date).await?;

    let debit_total: Decimal = round2(lines.iter().map(|l| l.debit).sum());
    let credit_total: Decimal = round2(lines.iter().map(|l| l.credit).sum());
    if debit_total != credit_total {
        return Err(ApiError::Unprocessable(format!(
            "entry is not balanced: debits {debit_total} vs credits {credit_total} (difference {})",
            debit_total - credit_total
        )));
    }
    if debit_total == Decimal::ZERO {
        return Err(ApiError::Unprocessable(
            "entry has no value (all lines are zero)".into(),
        ));
    }

    let (entry_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO ledger_entries
            (entry_date, memo, source_type, source_id, reverses_entry_id, posted_by)
        VALUES ($1, $2, $3, $4, $5, $6)
        RETURNING id
        "#,
    )
    .bind(entry_date)
    .bind(memo)
    .bind(source_type)
    .bind(source_id)
    .bind(reverses_entry_id)
    .bind(posted_by)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    for line in &lines {
        let id = account_id(&mut *conn, &line.account_code).await?;
        sqlx::query(
            "INSERT INTO ledger_lines (entry_id, account_id, debit, credit) VALUES ($1, $2, $3, $4)",
        )
        .bind(entry_id)
        .bind(id)
        .bind(line.debit)
        .bind(line.credit)
        .execute(&mut *conn)
        .await
        .map_err(ApiError::from)?;
    }

    // Re-verify what was actually stored: a rolled-back transaction is the
    // only acceptable outcome for a journal that does not balance.
    let stored: (Decimal, Decimal) = sqlx::query_as(
        "SELECT COALESCE(SUM(debit), 0), COALESCE(SUM(credit), 0) FROM ledger_lines WHERE entry_id = $1",
    )
    .bind(entry_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;
    if round2(stored.0) != round2(stored.1) {
        return Err(ApiError::internal(
            "stored journal entry is not balanced; transaction rolled back",
        ));
    }

    Ok(Some(entry_id))
}

/// Locate the generated entry for a source document (payment / invoice).
pub async fn find_entry(
    conn: &mut sqlx::PgConnection,
    source_type: &str,
    source_id: Uuid,
) -> ApiResult<Option<Uuid>> {
    let row: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM ledger_entries WHERE source_type = $1 AND source_id = $2")
            .bind(source_type)
            .bind(source_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(ApiError::from)?;
    Ok(row.map(|(id,)| id))
}

/// Reverse a posted entry with an equal and opposite entry. Each entry can be
/// reversed once; the reversal itself cannot be edited either.
pub async fn reverse_entry(
    conn: &mut sqlx::PgConnection,
    entry_id: Uuid,
    entry_date: NaiveDate,
    reason: &str,
    posted_by: Option<Uuid>,
) -> ApiResult<Option<Uuid>> {
    let original: Option<(String, Option<Uuid>, String)> =
        sqlx::query_as("SELECT memo, source_id, source_type FROM ledger_entries WHERE id = $1")
            .bind(entry_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(ApiError::from)?;
    let Some((memo, _source_id, _source_type)) = original else {
        return Err(ApiError::NotFound("journal entry not found".into()));
    };

    let already: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM ledger_entries WHERE reverses_entry_id = $1")
            .bind(entry_id)
            .fetch_optional(&mut *conn)
            .await
            .map_err(ApiError::from)?;
    if already.is_some() {
        return Err(ApiError::Conflict(
            "journal entry is already reversed".into(),
        ));
    }

    let rows: Vec<(String, Decimal, Decimal)> = sqlx::query_as(
        r#"
        SELECT a.code, l.debit, l.credit
        FROM ledger_lines l JOIN ledger_accounts a ON a.id = l.account_id
        WHERE l.entry_id = $1 ORDER BY l.id
        "#,
    )
    .bind(entry_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let lines: Vec<Line> = rows
        .into_iter()
        .map(|(code, debit, credit)| Line {
            account_code: code,
            debit: credit,
            credit: debit,
        })
        .collect();

    post_entry(
        conn,
        "reversal",
        Some(entry_id),
        entry_date,
        &format!("عكس قيد: {memo} — {reason}"),
        posted_by,
        Some(entry_id),
        lines,
    )
    .await
}

// ---------------------------------------------------------------------------
// Automatic postings (called inside the source transaction)
// ---------------------------------------------------------------------------

/// Payment settlement: cash/bank in, customer deposit liability up.
pub async fn post_payment(
    conn: &mut sqlx::PgConnection,
    payment_id: Uuid,
    method_code: &str,
    amount: Decimal,
    order_ref: &str,
) -> ApiResult<Option<Uuid>> {
    let date = business_date_conn(&mut *conn).await?;
    post_entry(
        &mut *conn,
        "payment",
        Some(payment_id),
        date,
        &format!("قبض دفعة للطلب {order_ref}"),
        None,
        None,
        vec![
            Line::debit(tender_account(method_code), amount),
            Line::credit(CUSTOMER_DEPOSITS, amount),
        ],
    )
    .await
}

/// Invoice issue: deposits consumed, discounts and VAT recognised, revenue up.
/// Balances for BOTH tax models: revenue = total - tax (the taxable base) and
/// discounts = subtotal - revenue, so debits (total + discounts) equal credits
/// (revenue + tax) = subtotal.
pub async fn post_invoice(
    conn: &mut sqlx::PgConnection,
    invoice_id: Uuid,
    invoice_number: &str,
    subtotal: Decimal,
    _discount: Decimal,
    tax: Decimal,
    total: Decimal,
) -> ApiResult<Option<Uuid>> {
    let date = business_date_conn(&mut *conn).await?;
    // Two presentations, both balanced:
    //  exclusive: debit deposits(total) + discounts(discount),
    //             credit revenue(subtotal) + VAT(tax)
    //  inclusive: the discount is already inside `total`, so it is not a
    //             separate line: debit deposits(total),
    //             credit revenue(total - tax) + VAT(tax)
    let inclusive_like = subtotal - _discount == total;
    let (revenue, discount_applied) = if inclusive_like {
        (total - tax, Decimal::ZERO)
    } else {
        (subtotal, _discount)
    };
    post_entry(
        &mut *conn,
        "invoice",
        Some(invoice_id),
        date,
        &format!("فاتورة {invoice_number}"),
        None,
        None,
        vec![
            Line::debit(CUSTOMER_DEPOSITS, total),
            Line::debit(SALES_DISCOUNTS, discount_applied),
            Line::credit(SALES_REVENUE, revenue),
            Line::credit(VAT_PAYABLE, tax),
        ],
    )
    .await
}

/// Purchase receiving: inventory in, supplier payable up.
pub async fn post_purchase_receipt(
    conn: &mut sqlx::PgConnection,
    po_id: Uuid,
    po_number: i64,
    value: Decimal,
) -> ApiResult<Option<Uuid>> {
    if round2(value) <= Decimal::ZERO {
        return Ok(None);
    }
    let date = business_date_conn(&mut *conn).await?;
    post_entry(
        &mut *conn,
        "purchase_receipt",
        Some(po_id),
        date,
        &format!("استلام أمر شراء PO-{po_number}"),
        None,
        None,
        vec![
            Line::debit(INVENTORY, value),
            Line::credit(SUPPLIER_PAYABLES, value),
        ],
    )
    .await
}

// ---------------------------------------------------------------------------
// HTTP API
// ---------------------------------------------------------------------------

fn parse_date(value: &str) -> ApiResult<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| ApiError::Validation("dates must use YYYY-MM-DD".into()))
}

struct Range {
    from: NaiveDate,
    to: NaiveDate,
}

async fn resolve_range(pool: &PgPool, from: Option<&str>, to: Option<&str>) -> ApiResult<Range> {
    let today = business_date(pool).await?;
    let from_date = match from {
        Some(v) => parse_date(v)?,
        None => today.with_day(1).unwrap_or(today),
    };
    let to_date = match to {
        Some(v) => parse_date(v)?,
        None => today,
    };
    if from_date > to_date {
        return Err(ApiError::Validation("from must be on or before to".into()));
    }
    if to_date > from_date + Duration::days(366) {
        return Err(ApiError::Validation(
            "report range cannot exceed 366 days".into(),
        ));
    }
    Ok(Range {
        from: from_date,
        to: to_date,
    })
}

#[derive(Deserialize)]
struct RangeQuery {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
}

async fn list_accounts(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.view")?;
    let rows: Vec<(Uuid, String, String, String, String, bool, bool)> = sqlx::query_as(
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

    let items: Vec<Value> = rows
        .into_iter()
        .map(|(id, code, name_ar, name_en, kind, is_system, is_active)| {
            let (debit, credit) = by_account.get(&id).copied().unwrap_or_default();
            json!({
                "id": id, "code": code, "name_ar": name_ar, "name_en": name_en,
                "type": kind, "is_system": is_system, "is_active": is_active,
                "total_debit": money(debit), "total_credit": money(credit),
                "balance": money(debit - credit),
            })
        })
        .collect();

    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
struct CreateAccountBody {
    code: String,
    #[serde(default)]
    name_ar: Option<String>,
    #[serde(default)]
    name_en: Option<String>,
    #[serde(default)]
    name: Option<String>,
    r#type: String,
}

async fn create_account(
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

#[derive(Deserialize)]
struct EntryQuery {
    #[serde(default)]
    from: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    source_type: Option<String>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

async fn list_entries(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<EntryQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(25).clamp(1, 100);

    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        Uuid,
        i64,
        NaiveDate,
        String,
        String,
        Option<Uuid>,
        Option<Uuid>,
        Option<String>,
    )> = sqlx::query_as(
        r#"
            SELECT e.id, e.entry_number, e.entry_date, e.memo, e.source_type,
                   e.source_id, e.posted_by, u.username
            FROM ledger_entries e
            LEFT JOIN users u ON u.id = e.posted_by
            WHERE e.entry_date BETWEEN $1 AND $2
              AND ($3::TEXT IS NULL OR EXISTS (
                    SELECT 1 FROM ledger_lines l JOIN ledger_accounts a ON a.id = l.account_id
                    WHERE l.entry_id = e.id AND a.code = $3))
              AND ($4::TEXT IS NULL OR e.source_type = $4)
            ORDER BY e.entry_date DESC, e.entry_number DESC
            LIMIT $5 OFFSET $6
            "#,
    )
    .bind(range.from)
    .bind(range.to)
    .bind(q.account.as_deref())
    .bind(q.source_type.as_deref())
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let ids: Vec<Uuid> = rows.iter().map(|r| r.0).collect();
    let line_rows: Vec<(Uuid, String, String, Decimal, Decimal)> = sqlx::query_as(
        r#"
        SELECT l.entry_id, a.code, a.name_ar, l.debit, l.credit
        FROM ledger_lines l JOIN ledger_accounts a ON a.id = l.account_id
        WHERE l.entry_id = ANY($1)
        ORDER BY l.id
        "#,
    )
    .bind(&ids)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let mut by_entry: std::collections::HashMap<Uuid, Vec<Value>> =
        std::collections::HashMap::new();
    for (entry_id, code, name, debit, credit) in line_rows {
        by_entry.entry(entry_id).or_default().push(json!({
            "account_code": code, "account_name": name,
            "debit": money(debit), "credit": money(credit),
        }));
    }

    let items: Vec<Value> = rows
        .into_iter()
        .map(
            |(id, number, date, memo, source_type, source_id, posted_by, username)| {
                json!({
                "id": id, "entry_number": number, "entry_date": date.to_string(),
                "memo": memo, "source_type": source_type, "source_id": source_id,
                "posted_by": posted_by, "posted_by_name": username,
                    "lines": by_entry.remove(&id).unwrap_or_default(),
                })
            },
        )
        .collect();

    let (total,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM ledger_entries e
        WHERE e.entry_date BETWEEN $1 AND $2
          AND ($3::TEXT IS NULL OR EXISTS (
                SELECT 1 FROM ledger_lines l JOIN ledger_accounts a ON a.id = l.account_id
                WHERE l.entry_id = e.id AND a.code = $3))
          AND ($4::TEXT IS NULL OR e.source_type = $4)
        "#,
    )
    .bind(range.from)
    .bind(range.to)
    .bind(q.account.as_deref())
    .bind(q.source_type.as_deref())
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

#[derive(Deserialize)]
struct LineBody {
    account_code: String,
    #[serde(default)]
    debit: Option<String>,
    #[serde(default)]
    credit: Option<String>,
}

#[derive(Deserialize)]
struct ManualEntryBody {
    #[serde(default)]
    entry_date: Option<String>,
    memo: String,
    lines: Vec<LineBody>,
}

async fn create_entry(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<ManualEntryBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.post")?;
    if body.memo.trim().is_empty() {
        return Err(ApiError::Validation("entry memo is required".into()));
    }
    if body.lines.len() < 2 {
        return Err(ApiError::Validation(
            "a journal entry needs at least two lines".into(),
        ));
    }

    let entry_date = match body.entry_date.as_deref() {
        Some(v) => parse_date(v)?,
        None => business_date(&state.pool).await?,
    };

    let mut lines = Vec::with_capacity(body.lines.len());
    for line in &body.lines {
        let debit = match line.debit.as_deref() {
            Some(v) => parse_amount(v).map_err(ApiError::Validation)?,
            None => Decimal::ZERO,
        };
        let credit = match line.credit.as_deref() {
            Some(v) => parse_amount(v).map_err(ApiError::Validation)?,
            None => Decimal::ZERO,
        };
        lines.push(Line {
            account_code: line.account_code.trim().to_string(),
            debit: round2(debit),
            credit: round2(credit),
        });
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let entry_id = post_entry(
        &mut tx,
        "manual",
        None,
        entry_date,
        body.memo.trim(),
        Some(auth.user_id),
        None,
        lines,
    )
    .await?
    .ok_or_else(|| ApiError::Unprocessable("journal entry has no value".into()))?;
    tx.commit().await.map_err(ApiError::from)?;

    let debit_total: (Decimal,) =
        sqlx::query_as("SELECT COALESCE(SUM(debit), 0) FROM ledger_lines WHERE entry_id = $1")
            .bind(entry_id)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

    Ok(created(
        &request_id.to_string(),
        json!({ "id": entry_id, "entry_date": entry_date.to_string(), "total": money(debit_total.0) }),
    ))
}

#[derive(Deserialize)]
struct ReverseBody {
    reason: String,
    #[serde(default)]
    entry_date: Option<String>,
}

async fn reverse(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(entry_id): Path<Uuid>,
    Json(body): Json<ReverseBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.post")?;
    if body.reason.trim().is_empty() {
        return Err(ApiError::Validation("reversal reason is required".into()));
    }
    let entry_date = match body.entry_date.as_deref() {
        Some(v) => parse_date(v)?,
        None => business_date(&state.pool).await?,
    };

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    reverse_entry(
        &mut tx,
        entry_id,
        entry_date,
        body.reason.trim(),
        Some(auth.user_id),
    )
    .await?;
    tx.commit().await.map_err(ApiError::from)?;

    Ok(ok(
        &request_id.to_string(),
        json!({ "reversed": true, "original_entry_id": entry_id }),
    ))
}

#[derive(sqlx::FromRow)]
struct TrialRow {
    code: String,
    name_ar: String,
    name_en: String,
    kind: String,
    debit: Decimal,
    credit: Decimal,
}

async fn trial_balance(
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
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let debit = round2(row.debit);
        let credit = round2(row.credit);
        debit_total += debit;
        credit_total += credit;
        let natural = match row.kind.as_str() {
            "asset" | "expense" => debit - credit,
            _ => credit - debit,
        };
        items.push(json!({
            "code": row.code, "name_ar": row.name_ar, "name_en": row.name_en,
            "type": row.kind,
            "debit": money(debit), "credit": money(credit),
            "balance": money(natural),
        }));
    }

    let currency: String =
        sqlx::query_scalar("SELECT base_currency_code FROM restaurant_settings LIMIT 1")
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?
            .unwrap_or_else(|| "MAD".to_string());

    Ok(ok(
        &request_id.to_string(),
        json!({
            "from": range.from.to_string(),
            "to": range.to.to_string(),
            "currency": currency,
            "items": items,
            "debit_total": money(debit_total),
            "credit_total": money(credit_total),
            "balanced": round2(debit_total) == round2(credit_total),
        }),
    ))
}

async fn list_periods(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.view")?;
    let rows: Vec<(String, DateTime<Utc>, String, Option<String>)> = sqlx::query_as(
        r#"
        SELECT p.period, p.locked_at, u.username, p.notes
        FROM ledger_periods p LEFT JOIN users u ON u.id = p.locked_by
        ORDER BY p.period DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<Value> = rows
        .into_iter()
        .map(|(period, locked_at, username, notes)| {
            json!({ "period": period, "locked_at": locked_at, "locked_by_name": username, "notes": notes })
        })
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
struct LockBody {
    #[serde(default)]
    notes: Option<String>,
}

async fn lock_period(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(period): Path<String>,
    Json(body): Json<LockBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.close")?;
    let is_valid = period.len() == 7
        && period.as_bytes()[4] == b'-'
        && period[..4].chars().all(|c| c.is_ascii_digit())
        && period[5..].chars().all(|c| c.is_ascii_digit());
    if !is_valid {
        return Err(ApiError::Validation("period must be YYYY-MM".into()));
    }
    let (id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO ledger_periods (period, locked_by, notes) VALUES ($1, $2, $3)
        ON CONFLICT (period) DO UPDATE SET notes = COALESCE(EXCLUDED.notes, ledger_periods.notes)
        RETURNING id
        "#,
    )
    .bind(&period)
    .bind(auth.user_id)
    .bind(body.notes.as_deref())
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(created(
        &request_id.to_string(),
        json!({ "id": id, "period": period, "locked": true }),
    ))
}

async fn unlock_period(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(period): Path<String>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.close")?;
    let result = sqlx::query("DELETE FROM ledger_periods WHERE period = $1")
        .bind(&period)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("period is not locked".into()));
    }
    Ok(ok(
        &request_id.to_string(),
        json!({ "period": period, "locked": false }),
    ))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ledger/accounts", get(list_accounts).post(create_account))
        .route("/ledger/entries", get(list_entries).post(create_entry))
        .route("/ledger/entries/{id}/reverse", post(reverse))
        .route("/ledger/trial-balance", get(trial_balance))
        .route("/ledger/periods", get(list_periods))
        .route("/ledger/periods/{period}/lock", post(lock_period))
        .route("/ledger/periods/{period}", delete(unlock_period))
}
