//! System routes: health (unauthenticated, used for LAN reachability checks
//! before login), basic metrics, and the WebSocket event channel (spec 7).
//!
//! Split by responsibility: `health`, `metrics`, `ws` (the channel),
//! `install` (the first-run wizard, which owns the server's own setup) and
//! `recovery` (P7 — the device-gate lockout escape hatch). The routers and
//! the session-prune loop stay here, so `system::open_router`,
//! `system::protected_router` and `system::session_prune_loop` are unchanged.

pub mod discovery;
pub mod health;
pub mod install;
pub mod metrics;
pub mod recovery;
pub mod wire;
pub mod ws;

use axum::routing::get;
use axum::Router;

use crate::state::AppState;

/// Public routes: health (pre-login LAN reachability) and the WebSocket
/// channel (authentication happens on the first frame — see ws::ws_route).
pub fn open_router() -> Router<AppState> {
    Router::new()
        .route("/system/health", get(health::health))
        .route("/ws", get(ws::ws_route))
}

/// Bound the sessions table: rows that can never authenticate again and are
/// past the audit window are deleted. Recent (≤7 days) revoked/expired rows
/// stay queryable for auditing.
pub async fn session_prune_loop(state: AppState) {
    let mut interval = tokio::time::interval(std::time::Duration::from_secs(6 * 3600));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    interval.tick().await; // first tick fires immediately — prune on boot too
    loop {
        match sqlx::query(
            "DELETE FROM sessions WHERE expires_at < now() - interval '7 days' \
             OR (revoked_at IS NOT NULL AND revoked_at < now() - interval '7 days')",
        )
        .execute(&state.pool)
        .await
        {
            Ok(result) if result.rows_affected() > 0 => {
                tracing::info!(pruned = result.rows_affected(), "expired sessions pruned");
            }
            Ok(_) => {}
            Err(e) => tracing::warn!(error = %e, "session prune failed"),
        }
        interval.tick().await;
    }
}

/// Protected routes (behind auth middleware).
pub fn protected_router() -> Router<AppState> {
    Router::new().route("/system/metrics", get(metrics::metrics))
}
