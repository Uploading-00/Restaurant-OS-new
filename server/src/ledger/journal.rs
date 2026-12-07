//! The journal API: list and post manual entries, reverse a posted entry, and
//! the date-range helper the trial balance shares. Split out of `ledger`.

use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::money::{parse_amount, round2};
use crate::rbac::middleware::AuthContext;
use crate::response::{created, ok, page_offset, resolve_page, Paged};
use crate::state::{AppState, RequestId};

use super::posting::{business_date, money, post_entry, reverse_entry, Line};
use super::wire::{JournalEntry, JournalLine, LedgerEntrySourceType};

pub(super) fn parse_date(value: &str) -> ApiResult<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| ApiError::Validation("dates must use YYYY-MM-DD".into()))
}

pub(super) struct Range {
    pub(super) from: NaiveDate,
    pub(super) to: NaiveDate,
}

pub(super) async fn resolve_range(
    pool: &PgPool,
    from: Option<&str>,
    to: Option<&str>,
) -> ApiResult<Range> {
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
pub(super) struct RangeQuery {
    #[serde(default)]
    pub(super) from: Option<String>,
    #[serde(default)]
    pub(super) to: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct EntryQuery {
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

pub(super) async fn list_entries(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<EntryQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.view")?;
    let range = resolve_range(&state.pool, q.from.as_deref(), q.to.as_deref()).await?;
    let (page, page_size) = resolve_page(q.page, q.page_size, 25, 100);

    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        Uuid,
        i64,
        NaiveDate,
        String,
        LedgerEntrySourceType,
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
    .bind(page_offset(page, page_size))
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

    let mut by_entry: std::collections::HashMap<Uuid, Vec<JournalLine>> =
        std::collections::HashMap::new();
    for (entry_id, code, name, debit, credit) in line_rows {
        by_entry.entry(entry_id).or_default().push(JournalLine {
            account_code: code,
            account_name: name,
            debit: money(debit),
            credit: money(credit),
        });
    }

    let items: Vec<JournalEntry> = rows
        .into_iter()
        .map(
            |(id, number, date, memo, source_type, source_id, posted_by, username)| JournalEntry {
                id,
                entry_number: number,
                entry_date: date,
                memo,
                source_type,
                source_id,
                posted_by,
                posted_by_name: username,
                lines: by_entry.remove(&id).unwrap_or_default(),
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
pub(super) struct LineBody {
    account_code: String,
    #[serde(default)]
    debit: Option<String>,
    #[serde(default)]
    credit: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct ManualEntryBody {
    #[serde(default)]
    entry_date: Option<String>,
    memo: String,
    lines: Vec<LineBody>,
}

pub(super) async fn create_entry(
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
pub(super) struct ReverseBody {
    reason: String,
    #[serde(default)]
    entry_date: Option<String>,
}

pub(super) async fn reverse(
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
