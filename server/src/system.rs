//! System routes: health (unauthenticated, used for LAN reachability checks
//! before login), basic metrics, and the WebSocket event channel (spec 7).

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use axum::Router;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::StreamExt;
use serde_json::json;
use uuid::Uuid;

use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::events;
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

use futures_util::SinkExt;

/// GET /system/health — public (LAN reachability pre-login, spec 2.3).
/// Returns minimal, non-sensitive info only.
async fn health(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
) -> ApiResult<axum::response::Response> {
    let db_ok = sqlx::query("SELECT 1").execute(&state.pool).await.is_ok();
    Ok(ok(
        &request_id.to_string(),
        json!({
            "status": if db_ok { "ok" } else { "degraded" },
            "database": db_ok,
            "uptime_secs": state.started_at.elapsed().as_secs(),
            "version": state.version,
            "public_url": state.config.public_url,
        }),
    ))
}

/// GET /system/metrics — authenticated basic counters (full monitoring: Phase 9).
async fn metrics(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("users.view")?;

    let start = std::time::Instant::now();
    sqlx::query("SELECT 1")
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let db_latency_ms = start.elapsed().as_millis() as u64;

    let (users,): (i64,) = sqlx::query_as("SELECT count(*) FROM users WHERE deleted_at IS NULL")
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let (open_orders,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM orders WHERE status IN ('draft','held','submitted')")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let (devices,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM devices WHERE status = 'authorized'")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let (pending_devices,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM devices WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    // An authorized terminal that has not been seen for a week is either off
    // at night or broken; the operator needs to see the count.
    let (stale_devices,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM devices WHERE status = 'authorized'
           AND (last_seen_at IS NULL OR last_seen_at < now() - interval '7 days')",
    )
    .fetch_one(&state.pool)
    .await
    .unwrap_or((0,));
    let (active_sessions,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM sessions WHERE revoked_at IS NULL AND expires_at > now()",
    )
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    // Phase 9 operational monitoring: size, load and the health of the two
    // background pipelines an operator actually watches (backups, printing).
    let (database_size,): (i64,) = sqlx::query_as("SELECT pg_database_size(current_database())")
        .fetch_one(&state.pool)
        .await
        .unwrap_or((0,));
    let (db_connections,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database()")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    let (schema_version,): (i64,) =
        sqlx::query_as("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));

    let backups: Option<(
        i64,
        Option<chrono::DateTime<chrono::Utc>>,
        Option<String>,
        i64,
    )> = sqlx::query_as(
        "SELECT count(*), max(created_at), (array_agg(status ORDER BY created_at DESC))[1],
                    COALESCE(sum(size_bytes), 0)::bigint
             FROM backups WHERE status = 'completed'",
    )
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None);
    let schedule: Option<(bool, i32, Option<chrono::DateTime<chrono::Utc>>)> = sqlx::query_as(
        "SELECT schedule_enabled, interval_hours, last_run_at FROM backup_settings WHERE id",
    )
    .fetch_optional(&state.pool)
    .await
    .unwrap_or(None);
    let (pending_prints,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM print_jobs WHERE status = 'pending'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    let (failed_prints,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM print_jobs WHERE status = 'failed'")
            .fetch_one(&state.pool)
            .await
            .unwrap_or((0,));
    let (ledger_entries,): (i64,) = sqlx::query_as("SELECT count(*) FROM ledger_entries")
        .fetch_one(&state.pool)
        .await
        .unwrap_or((0,));
    let (locked_periods,): (i64,) = sqlx::query_as("SELECT count(*) FROM ledger_periods")
        .fetch_one(&state.pool)
        .await
        .unwrap_or((0,));

    let (backup_count, last_backup_at, last_backup_status, backup_bytes) =
        backups.unwrap_or((0, None, None, 0));
    let (schedule_enabled, interval_hours, last_run_at) = schedule.unwrap_or((false, 24, None));
    // Host metrics shell out on some platforms; keep it off the async reactor.
    let host = tokio::task::spawn_blocking(crate::host::snapshot)
        .await
        .unwrap_or(serde_json::Value::Null);
    let next_run_at = if schedule_enabled {
        match last_run_at {
            Some(last) => Some(last + chrono::Duration::hours(i64::from(interval_hours))),
            None => Some(chrono::Utc::now()),
        }
    } else {
        None
    };

    Ok(ok(
        &request_id.to_string(),
        json!({
            "database_latency_ms": db_latency_ms,
            "uptime_secs": state.started_at.elapsed().as_secs(),
            "users": users,
            "open_orders": open_orders,
            "authorized_devices": devices,
            "devices": {
                "authorized": devices,
                "pending": pending_devices,
                "stale": stale_devices,
            },
            "active_sessions": active_sessions,
            "version": state.version,
            "schema_version": schema_version,
            "database_size_bytes": database_size,
            "database_connections": db_connections,
            "ws_connections": state.hub.subscriber_count(),
            "backups": {
                "completed": backup_count,
                "last_at": last_backup_at,
                "last_status": last_backup_status,
                "total_bytes": backup_bytes,
                "schedule_enabled": schedule_enabled,
                "interval_hours": interval_hours,
                "next_run_at": next_run_at,
            },
            "print_jobs": { "pending": pending_prints, "failed": failed_prints },
            "ledger": { "entries": ledger_entries, "locked_periods": locked_periods },
            "host": host,
        }),
    ))
}

// ---------------------------------------------------------------------------
// WebSocket (spec 7): authorized notification channel
// ---------------------------------------------------------------------------

async fn ws_route(
    State(state): State<AppState>,
    ws: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    // Authentication happens on the first frame (see ws_connection): a token
    // in the query string leaks into proxies, browser history and server logs.
    Ok(ws.on_upgrade(move |socket| ws_connection(state, socket)))
}

/// Which channels this connection may receive, derived from permissions.
fn allowed_channels(permissions: &std::collections::HashSet<String>) -> Vec<String> {
    events::channel_permissions()
        .into_iter()
        .filter(|(_, required)| required.iter().any(|p| permissions.contains(*p)))
        .map(|(channel, _)| channel)
        .collect()
}

/// Authenticate the first frame of a socket: `{"action":"auth","token":JWT}`.
/// A socket that says nothing valid within 10 seconds is closed unopened.
async fn ws_authenticate(
    state: &AppState,
    receiver: &mut SplitStream<WebSocket>,
    sender: &mut SplitSink<WebSocket, Message>,
) -> Option<(Uuid, std::collections::HashSet<String>)> {
    let first = tokio::time::timeout(std::time::Duration::from_secs(10), receiver.next()).await;
    let token = match first {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .filter(|v| v.get("action").and_then(|a| a.as_str()) == Some("auth"))
            .and_then(|v| v.get("token").and_then(|t| t.as_str()).map(String::from)),
        _ => None,
    };
    let Some(token) = token else {
        reject_ws(sender).await;
        return None;
    };

    let claims = match service::decode_access_token(&state.config, &token) {
        Ok(claims) => claims,
        Err(_) => {
            reject_ws(sender).await;
            return None;
        }
    };
    // Session liveness check (revocation-aware).
    let alive: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM sessions WHERE id = $1 AND revoked_at IS NULL AND expires_at > now()",
    )
    .bind(claims.sid)
    .fetch_optional(&state.pool)
    .await
    .ok()
    .flatten();
    if alive.is_none() {
        reject_ws(sender).await;
        return None;
    }
    let permissions = match crate::rbac::middleware::load_permissions(&state.pool, claims.sub).await
    {
        Ok(p) => p,
        Err(_) => {
            reject_ws(sender).await;
            return None;
        }
    };
    Some((claims.sid, permissions))
}

/// Tell the client why it is being dropped, then close.
async fn reject_ws(sender: &mut SplitSink<WebSocket, Message>) {
    let _ = sender
        .send(Message::Text(
            json!({
                "success": false,
                "error": { "code": "UNAUTHORIZED", "message": "authentication required" }
            })
            .to_string()
            .into(),
        ))
        .await;
    let _ = sender.send(Message::Close(None)).await;
}

async fn ws_connection(state: AppState, socket: WebSocket) {
    let (mut sender, mut receiver) = socket.split();
    let Some((session_id, permissions)) = ws_authenticate(&state, &mut receiver, &mut sender).await
    else {
        return;
    };
    let mut rx = state.hub.subscribe();
    let allowed = allowed_channels(&permissions);

    // Notify the client which channels it is subscribed to.
    let _ = sender
        .send(Message::Text(
            json!({
                "event_id": Uuid::new_v4(),
                "event": "subscriptions",
                "version": 1,
                "timestamp": chrono::Utc::now().to_rfc3339(),
                "request_id": Uuid::new_v4(),
                "data": { "channels": allowed },
            })
            .to_string()
            .into(),
        ))
        .await;

    // Re-validate the session periodically: a socket whose session was
    // revoked, expired, or whose user was deactivated must stop receiving
    // events instead of living until the TCP connection dies.
    let mut session_check = tokio::time::interval(std::time::Duration::from_secs(60));
    session_check.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            _ = session_check.tick() => {
                let alive = sqlx::query_as::<_, (Uuid,)>(
                    "SELECT id FROM sessions WHERE id = $1 AND revoked_at IS NULL AND expires_at > now()",
                )
                .bind(session_id)
                .fetch_optional(&state.pool)
                .await;
                match alive {
                    Ok(Some(_)) => {}
                    _ => {
                        tracing::info!(session_id = %session_id, "ws session no longer valid; closing");
                        let _ = sender.send(Message::Close(None)).await;
                        break;
                    }
                }
            }
            event = rx.recv() => {
                match event {
                    Ok(ev) => {
                        if allowed.contains(&ev.name) {
                            let text = ev.to_envelope().to_string();
                            if sender.send(Message::Text(text.into())).await.is_err() {
                                break;
                            }
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                        tracing::warn!(session_id = %session_id, lagged = n, "ws subscriber lagged");
                    }
                    Err(_) => break,
                }
            }
            msg = receiver.next() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        // Client control frames: ping → pong (REST reload is the
                        // documented recovery path; no event replay here).
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
                            if v.get("action").and_then(|a| a.as_str()) == Some("ping") {
                                let _ = sender.send(Message::Text(
                                    json!({ "event": "pong", "timestamp": chrono::Utc::now().to_rfc3339() })
                                        .to_string().into(),
                                )).await;
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(_)) => {}
                    Some(Err(_)) => break,
                }
            }
        }
    }
}

/// Public routes: health (pre-login LAN reachability) and the WebSocket
/// channel (authentication happens on the first frame — see ws_connection).
pub fn open_router() -> Router<AppState> {
    Router::new()
        .route("/system/health", get(health))
        .route("/ws", get(ws_route))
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
    Router::new().route("/system/metrics", get(metrics))
}
