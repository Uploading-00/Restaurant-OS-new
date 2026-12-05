//! Loading a shift and turning it into its JSON payload. Split out of
//! `shifts`.

use rust_decimal::Decimal;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

use super::totals::{compute_totals, f2, opt_f2, ShiftTotals};

#[derive(sqlx::FromRow)]
pub(super) struct ShiftRow {
    pub(super) id: Uuid,
    pub(super) shift_number: i64,
    pub(super) status: String,
    pub(super) opened_by: Uuid,
    pub(super) opened_by_name: String,
    pub(super) closed_by: Option<Uuid>,
    pub(super) closed_by_name: Option<String>,
    pub(super) opened_at: chrono::DateTime<chrono::Utc>,
    pub(super) closed_at: Option<chrono::DateTime<chrono::Utc>>,
    pub(super) opening_float: Decimal,
    pub(super) expected_cash: Option<Decimal>,
    pub(super) counted_cash: Option<Decimal>,
    pub(super) variance: Option<Decimal>,
    pub(super) notes: Option<String>,
    pub(super) closing_notes: Option<String>,
}

pub(super) const SHIFT_SELECT: &str = r#"
    SELECT s.id, s.shift_number, s.status, s.opened_by, ou.username AS opened_by_name,
           s.closed_by, cu.username AS closed_by_name, s.opened_at, s.closed_at,
           s.opening_float, s.expected_cash, s.counted_cash, s.variance,
           s.notes, s.closing_notes
    FROM shifts s
    JOIN users ou ON ou.id = s.opened_by
    LEFT JOIN users cu ON cu.id = s.closed_by
"#;

pub(super) async fn load_shift_conn(
    conn: &mut sqlx::PgConnection,
    id: Uuid,
) -> ApiResult<Option<ShiftRow>> {
    let sql = format!("{SHIFT_SELECT} WHERE s.id = $1");
    sqlx::query_as(&sql)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(ApiError::from)
}

pub(super) fn shift_to_json(shift: &ShiftRow, totals: Option<&ShiftTotals>) -> Value {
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
pub(super) async fn build_shift_json(pool: &sqlx::PgPool, id: Uuid) -> ApiResult<Option<Value>> {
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
