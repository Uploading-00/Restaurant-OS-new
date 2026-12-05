//! The WebSocket event channel (spec 7). Split out of `system`.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use uuid::Uuid;

use crate::auth::service;
use crate::error::ApiError;
use crate::events;
use crate::state::AppState;

pub(super) async fn ws_route(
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
