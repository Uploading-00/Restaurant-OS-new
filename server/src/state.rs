//! Shared application state and the request-id middleware.

use std::sync::Arc;

use axum::http::{HeaderValue, Request};
use axum::middleware::Next;
use axum::response::Response;
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::events::EventHub;

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub hub: Arc<EventHub>,
    pub config: Arc<Config>,
    pub started_at: std::time::Instant,
    pub version: &'static str,
    /// Auth rate-limit windows (per-IP and per-account buckets). Held on the
    /// state instead of a process-global static: each server instance owns its
    /// buckets, and parallel test servers stay isolated from one another.
    pub auth_rate: Arc<AuthRateWindows>,
}

/// Sliding-window buckets backing the auth throttle. In-memory by design
/// (resetting on restart is accepted — docs/OPERATIONS.md).
#[derive(Default)]
pub struct AuthRateWindows {
    /// Layer 1: the address's total budget across all buckets.
    pub per_ip:
        tokio::sync::Mutex<std::collections::HashMap<std::net::IpAddr, Vec<std::time::Instant>>>,
    /// Layer 2: per-(bucket, address) budget — login/pin/refresh/setup are
    /// counted separately from general traffic.
    pub per_bucket: tokio::sync::Mutex<std::collections::HashMap<String, Vec<std::time::Instant>>>,
    /// Failed-login throttle per account and method (never persisted).
    pub per_account: tokio::sync::Mutex<std::collections::HashMap<String, Vec<std::time::Instant>>>,
}

tokio::task_local! {
    /// Request id scoped to the current request task so infallible error
    /// responses can embed it without threading an extractor everywhere.
    static REQUEST_ID: Uuid;
}

/// The request id of the task currently serving a request, if any.
pub fn current_request_id() -> Option<Uuid> {
    REQUEST_ID.try_with(|id| *id).ok()
}

/// Request-id middleware: propagate or generate `X-Request-Id`, expose it to
/// handlers via the extension, and stamp it on the response.
pub async fn request_id_mw(mut req: Request<axum::body::Body>, next: Next) -> Response {
    let request_id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| Uuid::parse_str(v).ok())
        .unwrap_or_else(Uuid::new_v4);

    req.extensions_mut().insert(RequestId(request_id));

    let mut res = REQUEST_ID.scope(request_id, next.run(req)).await;
    if let Ok(v) = HeaderValue::from_str(&request_id.to_string()) {
        res.headers_mut().insert("x-request-id", v);
    }
    res
}

/// Extracted request id available to every handler.
#[derive(Clone, Copy)]
pub struct RequestId(pub Uuid);

impl RequestId {
    pub fn as_str(&self) -> String {
        self.0.to_string()
    }
}

impl axum::extract::FromRequestParts<AppState> for RequestId {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(parts
            .extensions
            .get::<RequestId>()
            .copied()
            .unwrap_or(RequestId(Uuid::new_v4())))
    }
}
