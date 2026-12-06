//! Accounting-period locking API. Split out of `ledger`; the posting side
//! lives in `posting::ensure_period_open`.

use axum::extract::{Path, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{created, ok};
use crate::state::{AppState, RequestId};

use super::wire::LedgerPeriod;

pub(super) async fn list_periods(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("ledger.view")?;
    #[derive(sqlx::FromRow)]
    struct Row {
        period: String,
        locked_at: DateTime<Utc>,
        locked_by_name: Option<String>,
        notes: Option<String>,
    }
    let rows: Vec<Row> = sqlx::query_as(
        r#"
        SELECT p.period, p.locked_at, u.username AS locked_by_name, p.notes
        FROM ledger_periods p LEFT JOIN users u ON u.id = p.locked_by
        ORDER BY p.period DESC
        "#,
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<LedgerPeriod> = rows
        .into_iter()
        .map(|row| LedgerPeriod {
            period: row.period,
            locked_at: row.locked_at,
            locked_by_name: row.locked_by_name,
            notes: row.notes,
        })
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
pub(super) struct LockBody {
    #[serde(default)]
    notes: Option<String>,
}

pub(super) async fn lock_period(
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

pub(super) async fn unlock_period(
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
