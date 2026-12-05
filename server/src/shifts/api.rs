//! The shift endpoints: current/list/get, open and close. Split out of
//! `shifts`.

use axum::extract::{Path, Query, State};
use axum::Json;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

use super::record::{build_shift_json, load_shift_conn, shift_to_json, ShiftRow, SHIFT_SELECT};
use super::totals::compute_totals;

fn audit_actor(auth: &AuthContext) -> AuditActor {
    AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    }
}

/// The currently open shift (or `{ "shift": null }` when none is open).
pub(super) async fn current_shift(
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
pub(super) struct ShiftListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
}

pub(super) async fn list_shifts(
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

pub(super) async fn get_shift(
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
pub(super) struct OpenShiftBody {
    #[serde(default, with = "crate::money::decimal_string")]
    opening_float: Decimal,
    #[serde(default)]
    notes: Option<String>,
}

pub(super) async fn open_shift(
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
pub(super) struct CloseShiftBody {
    #[serde(with = "crate::money::decimal_string")]
    counted_cash: Decimal,
    #[serde(default)]
    notes: Option<String>,
}

pub(super) async fn close_shift(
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
