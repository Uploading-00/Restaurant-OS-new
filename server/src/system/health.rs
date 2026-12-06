//! Public health probe. Split out of `system`.

use axum::extract::State;

use crate::error::ApiResult;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use super::wire::Health;

/// GET /system/health — public (LAN reachability pre-login, spec 2.3).
/// Returns minimal, non-sensitive info only.
pub(super) async fn health(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
) -> ApiResult<axum::response::Response> {
    let db_ok = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    Ok(ok(
        &request_id.to_string(),
        Health {
            status: if db_ok { "ok" } else { "degraded" }.to_string(),
            database: db_ok,
            uptime_secs: state.started_at.elapsed().as_secs(),
            version: state.version.to_string(),
            public_url: state.config.public_url.clone(),
        },
    ))
}
