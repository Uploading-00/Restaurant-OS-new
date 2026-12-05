//! Posting primitives and the automatic postings that source documents make
//! inside their own transaction. Split out of `ledger`; the public path is
//! still `ledger::post_entry`, `ledger::post_payment`, …

use chrono::{Datelike, NaiveDate, Utc};
use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::money::round2;

use super::coa::{
    tender_account, CUSTOMER_DEPOSITS, INVENTORY, SALES_DISCOUNTS, SALES_REVENUE,
    SUPPLIER_PAYABLES, VAT_PAYABLE,
};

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
pub(super) fn money(value: Decimal) -> String {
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
