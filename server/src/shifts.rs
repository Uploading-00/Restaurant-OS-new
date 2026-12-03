//! Shifts — cash-drawer sessions (Phase 7, spec 21.7).
//!
//! Shifts are OPTIONAL and independent from the financial X/Z window:
//! - An order/payment records the shift that was open when it happened
//!   (`shift_id`); when no shift is open the link stays NULL and nothing else
//!   changes (D-14). A single shift can be open at a time.
//! - Closing a shift reconciles the cash drawer for THAT shift only. It never
//!   resets payments, never generates a Z, and the Z window is untouched
//!   (D-15). X/Z remain window-based per D-13.
//!
//! Cash reconciliation mirrors the drawer:
//!   cash expected = opening float + cash payments received under this shift
//!                 − cash refunds issued while this shift was open.
//! The float belongs in the comparison: a count is of the whole drawer, not
//! just of the day's takings.
//! Sales aggregates cover completed payments attributed to the shift.

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

fn f2(d: Decimal) -> String {
    format!("{:.2}", d)
}

fn opt_f2(d: Option<Decimal>) -> Value {
    match d {
        Some(v) => json!(f2(v)),
        None => Value::Null,
    }
}

fn audit_actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

// ---------------------------------------------------------------------------
// Aggregation
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct ShiftTotals {
    gross_sales: Decimal,
    discount_total: Decimal,
    tax_total: Decimal,
    net_sales: Decimal,
    refunds_total: Decimal,
    cash_expected: Decimal,
    orders_count: i64,
    invoices_count: i64,
    by_method: Map<String, Value>,
}

impl ShiftTotals {
    fn to_json(&self) -> Value {
        json!({
            "gross_sales": f2(self.gross_sales),
            "discount_total": f2(self.discount_total),
            "tax_total": f2(self.tax_total),
            "net_sales": f2(self.net_sales),
            "refunds_total": f2(self.refunds_total),
            "cash_expected": f2(self.cash_expected),
            "orders_count": self.orders_count,
            "invoices_count": self.invoices_count,
            "payments_by_method": self.by_method,
        })
    }
}

/// Aggregate the shift's sales/refunds. Sales are attributed by `shift_id`
/// (the drawer session that received the money); refunds are counted by
/// `voided_at` inside the shift's open window, because a refund is a cash
/// event of the shift in which it was issued.
async fn compute_totals(
    conn: &mut sqlx::PgConnection,
    shift_id: Uuid,
    opening_float: Decimal,
    opened_at: chrono::DateTime<chrono::Utc>,
    closed_at: Option<chrono::DateTime<chrono::Utc>>,
) -> ApiResult<ShiftTotals> {
    #[derive(sqlx::FromRow)]
    struct Agg {
        gross: Option<Decimal>,
        discount: Option<Decimal>,
        tax: Option<Decimal>,
        net: Option<Decimal>,
        orders_count: Option<i64>,
        invoices_count: Option<i64>,
    }

    // One row per order regardless of how many payments settled it; net sales
    // is revenue excluding tax, matching finreports/Z (F-02, F-03b).
    let agg: Agg = sqlx::query_as(
        r#"
        WITH paid AS (
            SELECT p.order_id
            FROM payments p
            WHERE p.status = 'completed' AND p.shift_id = $1
            GROUP BY p.order_id
        )
        SELECT
            SUM(o.total)                    AS gross,
            SUM(o.discount_total)           AS discount,
            SUM(o.tax_total)                AS tax,
            SUM(o.total - o.tax_total)      AS net,
            COUNT(*)                        AS orders_count,
            COUNT(DISTINCT i.id)            AS invoices_count
        FROM paid
        JOIN orders o ON o.id = paid.order_id
        LEFT JOIN invoices i ON i.order_id = o.id AND i.status = 'issued'
        "#,
    )
    .bind(shift_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow)]
    struct ByMethod {
        method: String,
        total: Decimal,
    }
    let methods: Vec<ByMethod> = sqlx::query_as(
        r#"
        SELECT pm.code AS method, SUM(p.amount) AS total
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE p.status = 'completed' AND p.shift_id = $1
        GROUP BY pm.code ORDER BY pm.code
        "#,
    )
    .bind(shift_id)
    .fetch_all(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    // Refunds issued inside the shift's open window (all methods).
    let refunds: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(amount), 0)
        FROM payments
        WHERE status = 'void'
          AND voided_at >= $1
          AND voided_at <= COALESCE($2, now())
        "#,
    )
    .bind(opened_at)
    .bind(closed_at)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    // Cash received under the shift (including payments later voided — the
    // money did hit the drawer) minus cash refunds issued while it was open.
    let cash_received: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(p.amount), 0)
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE pm.code = 'cash' AND p.shift_id = $1
        "#,
    )
    .bind(shift_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let cash_refunded: Decimal = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(p.amount), 0)
        FROM payments p
        JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE pm.code = 'cash'
          AND p.status = 'void'
          AND p.voided_at >= $1
          AND p.voided_at <= COALESCE($2, now())
        "#,
    )
    .bind(opened_at)
    .bind(closed_at)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;

    let by_method: Map<String, Value> = methods
        .into_iter()
        .map(|m| (m.method, json!(f2(m.total))))
        .collect();

    Ok(ShiftTotals {
        gross_sales: agg.gross.unwrap_or(Decimal::ZERO),
        discount_total: agg.discount.unwrap_or(Decimal::ZERO),
        tax_total: agg.tax.unwrap_or(Decimal::ZERO),
        net_sales: agg.net.unwrap_or(Decimal::ZERO),
        refunds_total: refunds,
        cash_expected: opening_float + cash_received - cash_refunded,
        orders_count: agg.orders_count.unwrap_or(0),
        invoices_count: agg.invoices_count.unwrap_or(0),
        by_method,
    })
}

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct ShiftRow {
    id: Uuid,
    shift_number: i64,
    status: String,
    opened_by: Uuid,
    opened_by_name: String,
    closed_by: Option<Uuid>,
    closed_by_name: Option<String>,
    opened_at: chrono::DateTime<chrono::Utc>,
    closed_at: Option<chrono::DateTime<chrono::Utc>>,
    opening_float: Decimal,
    expected_cash: Option<Decimal>,
    counted_cash: Option<Decimal>,
    variance: Option<Decimal>,
    notes: Option<String>,
    closing_notes: Option<String>,
}

const SHIFT_SELECT: &str = r#"
    SELECT s.id, s.shift_number, s.status, s.opened_by, ou.username AS opened_by_name,
           s.closed_by, cu.username AS closed_by_name, s.opened_at, s.closed_at,
           s.opening_float, s.expected_cash, s.counted_cash, s.variance,
           s.notes, s.closing_notes
    FROM shifts s
    JOIN users ou ON ou.id = s.opened_by
    LEFT JOIN users cu ON cu.id = s.closed_by
"#;

async fn load_shift_conn(conn: &mut sqlx::PgConnection, id: Uuid) -> ApiResult<Option<ShiftRow>> {
    let sql = format!("{SHIFT_SELECT} WHERE s.id = $1");
    sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(ApiError::from)
}

fn shift_to_json(shift: &ShiftRow, totals: Option<&ShiftTotals>) -> Value {
    json!({
        "id": shift.id,
        "shift_number": shift.shift_number,
        "status": shift.status,
        "opened_by": shift.opened_by,
        "opened_by_name": shift.opened_by_name,
        "closed_by": shift.closed_by,
        "closed_by_name": shift.closed_by_name,
        "opened_at": shift.opened_at,
        "closed_at": shift.closed_at,
        "opening_float": f2(shift.opening_float),
        "expected_cash": opt_f2(shift.expected_cash),
        "counted_cash": opt_f2(shift.counted_cash),
        "variance": opt_f2(shift.variance),
        "notes": shift.notes,
        "closing_notes": shift.closing_notes,
        "totals": totals.map(|t| t.to_json()),
    })
}

/// Full shift payload (header + live totals) by id.
async fn build_shift_json(pool: &sqlx::PgPool, id: Uuid) -> ApiResult<Option<Value>> {
    let mut conn = pool.acquire().await.map_err(ApiError::from)?;
    let Some(shift) = load_shift_conn(&mut conn, id).await? else {
        return Ok(None);
    };
    let totals = compute_totals(
        &mut conn,
        shift.id,
        shift.opening_float,
        shift.opened_at,
        shift.closed_at,
    )
    .await?;
    Ok(Some(shift_to_json(&shift, Some(&totals))))
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

/// The currently open shift (or `{ "shift": null }` when none is open).
async fn current_shift(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("shifts.view")?;
    let mut conn = state.pool.acquire().await.map_err(ApiError::from)?;
    let sql = format!("{SHIFT_SELECT} WHERE s.status = 'open' LIMIT 1");
    let shift: Option<ShiftRow> = sqlx::query_as(&sql)
        .fetch_optional(&mut *conn)
        .await
        .map_err(ApiError::from)?;

    let body = match shift {
        Some(shift) => {
            let totals = compute_totals(
                &mut conn,
                shift.id,
                shift.opening_float,
                shift.opened_at,
                shift.closed_at,
            )
            .await?;
            json!({ "shift": shift_to_json(&shift, Some(&totals)) })
        }
        None => json!({ "shift": null }),
    };
    Ok(ok(&request_id.to_string(), body))
}

#[derive(Deserialize)]
struct ShiftListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

async fn list_shifts(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ShiftListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("shifts.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(25).clamp(1, 100);

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Row {
        id: Uuid,
        shift_number: i64,
        status: String,
        opened_at: chrono::DateTime<chrono::Utc>,
        closed_at: Option<chrono::DateTime<chrono::Utc>>,
        opening_float: Decimal,
        expected_cash: Option<Decimal>,
        counted_cash: Option<Decimal>,
        variance: Option<Decimal>,
        opened_by_name: String,
        closed_by_name: Option<String>,
        collected_total: Decimal,
    }

    let items: Vec<Row> = sqlx::query_as(
        r#"
        SELECT s.id, s.shift_number, s.status, s.opened_at, s.closed_at,
               s.opening_float, s.expected_cash, s.counted_cash, s.variance,
               ou.username AS opened_by_name, cu.username AS closed_by_name,
               COALESCE((
                   SELECT SUM(p.amount) FROM payments p
                   WHERE p.shift_id = s.id AND p.status = 'completed'
               ), 0) AS collected_total
        FROM shifts s
        JOIN users ou ON ou.id = s.opened_by
        LEFT JOIN users cu ON cu.id = s.closed_by
        ORDER BY s.shift_number DESC
        LIMIT $1 OFFSET $2
        "#,
    )
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let (total,): (i64,) = sqlx::query_as("SELECT count(*) FROM shifts")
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

async fn get_shift(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("shifts.view")?;
    let body = build_shift_json(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("shift not found".into()))?;
    Ok(ok(&request_id.to_string(), body))
}

#[derive(Deserialize)]
struct OpenShiftBody {
    #[serde(default, with = "crate::money::decimal_string")]
    opening_float: Decimal,
    #[serde(default)]
    notes: Option<String>,
}

async fn open_shift(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<OpenShiftBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("shifts.manage")?;
    if body.opening_float < Decimal::ZERO {
        return Err(ApiError::Validation(
            "opening_float cannot be negative".into(),
        ));
    }
    let notes = body
        .notes
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    // Serialize concurrent opens: the partial unique index is the final guard.
    let open: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM shifts WHERE status = 'open' LIMIT 1 FOR UPDATE")
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    if open.is_some() {
        return Err(ApiError::Conflict(
            "a shift is already open — close it before opening a new one".into(),
        ));
    }

    let (id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO shifts (opened_by, opening_float, notes)
        VALUES ($1, $2, $3)
        RETURNING id
        "#,
    )
    .bind(auth.user_id)
    .bind(body.opening_float)
    .bind(&notes)
    .fetch_one(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "shift.opened",
        "shift",
        Some(id),
        json!({ "opening_float": body.opening_float.to_string() }),
    )
    .await?;

    state.hub.publish(crate::events::Event::new(
        "shifts.opened",
        request_id,
        json!({ "shift_id": id, "opened_by": auth.user_id }),
    ));

    let body = build_shift_json(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::internal("shift disappeared after open"))?;
    Ok(crate::response::created(&request_id.to_string(), body))
}

#[derive(Deserialize)]
struct CloseShiftBody {
    #[serde(with = "crate::money::decimal_string")]
    counted_cash: Decimal,
    #[serde(default)]
    notes: Option<String>,
}

async fn close_shift(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(id): Path<Uuid>,
    Json(body): Json<CloseShiftBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("shifts.manage")?;
    if body.counted_cash < Decimal::ZERO {
        return Err(ApiError::Validation(
            "counted_cash cannot be negative".into(),
        ));
    }
    let closing_notes = body
        .notes
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    // Lock the shift so two closes cannot both pass the status check.
    let status: Option<(String,)> =
        sqlx::query_as("SELECT status FROM shifts WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(ApiError::from)?;
    let Some((status,)) = status else {
        return Err(ApiError::NotFound("shift not found".into()));
    };
    if status == "closed" {
        return Err(ApiError::Conflict("shift is already closed".into()));
    }

    let shift = load_shift_conn(&mut tx, id)
        .await?
        .ok_or_else(|| ApiError::NotFound("shift not found".into()))?;
    let totals = compute_totals(
        &mut tx,
        shift.id,
        shift.opening_float,
        shift.opened_at,
        None,
    )
    .await?;
    let expected = totals.cash_expected;
    let variance = body.counted_cash - expected;

    sqlx::query(
        r#"
        UPDATE shifts SET
            status = 'closed',
            closed_by = $2,
            closed_at = now(),
            expected_cash = $3,
            counted_cash = $4,
            variance = $5,
            closing_notes = $6,
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(id)
    .bind(auth.user_id)
    .bind(expected)
    .bind(body.counted_cash)
    .bind(variance)
    .bind(&closing_notes)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    tx.commit().await.map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &audit_actor(&auth),
        "shift.closed",
        "shift",
        Some(id),
        json!({
            "expected_cash": expected.to_string(),
            "counted_cash": body.counted_cash.to_string(),
            "variance": variance.to_string()
        }),
    )
    .await?;

    state.hub.publish(crate::events::Event::new(
        "shifts.closed",
        request_id,
        json!({
            "shift_id": id,
            "expected_cash": expected.to_string(),
            "counted_cash": body.counted_cash.to_string(),
            "variance": variance.to_string()
        }),
    ));

    let body = build_shift_json(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::internal("shift disappeared after close"))?;
    Ok(ok(&request_id.to_string(), body))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/shifts", get(list_shifts))
        .route("/shifts/current", get(current_shift))
        .route("/shifts/open", post(open_shift))
        .route("/shifts/{id}", get(get_shift))
        .route("/shifts/{id}/close", post(close_shift))
}
