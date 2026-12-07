//! Authentication rate limiting (ROS-SEC-003): sliding window per IP and per
//! operation class, plus a short-lived per-account throttle for failed logins.

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

// ---------------------------------------------------------------------------
// Rate limiting (ROS-SEC-003): sliding window per IP and per operation class
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthBucket {
    Login,
    Pin,
    Refresh,
    Setup,
    Recovery,
    DeviceRegister,
    General,
}

impl AuthBucket {
    pub fn for_path(path: &str) -> AuthBucket {
        if path.ends_with("/auth/login") {
            AuthBucket::Login
        } else if path.ends_with("/auth/pin-login") {
            AuthBucket::Pin
        } else if path.ends_with("/auth/refresh") {
            AuthBucket::Refresh
        } else if path.ends_with("/setup/initialize") {
            // Only the write path is bucketed as Setup; GET /setup/status is
            // a public read that shares the general per-IP budget.
            AuthBucket::Setup
        } else if path.ends_with("/setup/recover") {
            // P7: the one-time-code endpoint is a credential check like
            // login, so it gets its own tight budget — separate from the
            // wizard's — to bound online guessing of the recovery code.
            AuthBucket::Recovery
        } else if path.ends_with("/devices/register") {
            // Open endpoint that creates rows: its own tight budget stops
            // pending-device spam without touching the login budgets.
            AuthBucket::DeviceRegister
        } else {
            AuthBucket::General
        }
    }

    pub(super) fn max(self, limits: &RateLimits) -> usize {
        match self {
            AuthBucket::Login => limits.login,
            AuthBucket::Pin => limits.pin,
            AuthBucket::Refresh => limits.refresh,
            AuthBucket::Setup => limits.setup,
            AuthBucket::Recovery => limits.recovery,
            AuthBucket::DeviceRegister => limits.device_register,
            AuthBucket::General => limits.per_ip,
        }
    }
}

/// Limits resolved from documented configuration.
#[derive(Clone, Copy, Debug)]
pub struct RateLimits {
    pub window_secs: u64,
    pub per_ip: usize,
    pub login: usize,
    pub pin: usize,
    pub refresh: usize,
    pub setup: usize,
    pub recovery: usize,
    pub device_register: usize,
}

impl RateLimits {
    pub fn from_config(config: &crate::config::Config) -> Self {
        RateLimits {
            window_secs: config.auth_rate_window_secs.max(1),
            per_ip: config.auth_rate_max_requests.max(1),
            login: config.login_rate_max.max(1),
            pin: config.pin_rate_max.max(1),
            refresh: config.refresh_rate_max.max(1),
            setup: config.setup_rate_max.max(1),
            recovery: config.recovery_rate_max.max(1),
            device_register: config.device_register_rate_max.max(1),
        }
    }
}

/// Admit one request into a sliding window. Pure, so it is unit-tested
/// without the wall clock. Expired entries are pruned on every call, which is
/// what keeps the in-memory store bounded.
pub(crate) fn admit(
    entries: &mut Vec<Instant>,
    now: Instant,
    window: std::time::Duration,
    max: usize,
) -> bool {
    entries.retain(|t| now.duration_since(*t) < window);
    if entries.len() >= max {
        return false;
    }
    entries.push(now);
    true
}

/// The address the throttle buckets key on. Direct connections use the peer
/// address; behind a trusted reverse proxy (ROS_TRUST_PROXY_HEADERS=true) the
/// last X-Forwarded-For entry is the client as seen by the proxy. Only the
/// LAST entry is trusted — earlier entries are client-controlled.
fn client_ip(config: &crate::config::Config, req: &Request) -> Option<IpAddr> {
    if config.trust_proxy_headers {
        if let Some(xff) = req.headers().get("x-forwarded-for") {
            if let Ok(raw) = xff.to_str() {
                if let Some(last) = raw.rsplit(',').next() {
                    if let Ok(ip) = last.trim().parse::<IpAddr>() {
                        return Some(ip);
                    }
                }
            }
        }
    }
    req.extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0.ip())
}

pub async fn auth_rate_limit_mw(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let limits = RateLimits::from_config(&state.config);
    let bucket = AuthBucket::for_path(req.uri().path());
    let ip = client_ip(&state.config, &req);

    if let Some(ip) = ip {
        let now = Instant::now();
        let window = std::time::Duration::from_secs(limits.window_secs);

        // Layer 1 — the IP's total budget: every authenticated-adjacent
        // request from this address counts against `per_ip`, regardless of
        // which bucket it belongs to.
        {
            let mut map = state.auth_rate.per_ip.lock().await;
            map.retain(|_, entries| {
                entries.retain(|t| now.duration_since(*t) < window);
                !entries.is_empty()
            });
            if !admit(map.entry(ip).or_default(), now, window, limits.per_ip) {
                return ApiError::RateLimited.into_response();
            }
        }

        // Layer 2 — the operation's own budget: buckets are counted
        // separately so a burst of general traffic cannot exhaust the small
        // login/setup windows (a refused request already consumed one layer-1
        // slot, which errs strict — acceptable for a throttle).
        let key = format!("{bucket:?}:{ip}");
        let mut map = state.auth_rate.per_bucket.lock().await;
        map.retain(|_, entries| {
            entries.retain(|t| now.duration_since(*t) < window);
            !entries.is_empty()
        });
        if !admit(
            map.entry(key).or_default(),
            now,
            window,
            bucket.max(&limits),
        ) {
            return ApiError::RateLimited.into_response();
        }
    }
    next.run(req).await
}

// ---------------------------------------------------------------------------
// Per-account throttle: bounds guessing without handing an attacker a long lock
// ---------------------------------------------------------------------------

const ACCOUNT_WINDOW_SECS: u64 = 300;
const ACCOUNT_MAX_ATTEMPTS: usize = 10;

/// Throttle failed login attempts per account and method. This is deliberately
/// short-lived (five minutes) and never persisted: an attacker can slow one
/// account down but cannot lock it for the whole restaurant or for hours.
pub(super) async fn throttle_account(
    windows: &crate::state::AuthRateWindows,
    method: &str,
    username: &str,
) -> ApiResult<()> {
    let key = format!("{method}:{}", username.trim().to_lowercase());
    let mut map = windows.per_account.lock().await;
    let now = Instant::now();
    let window = std::time::Duration::from_secs(ACCOUNT_WINDOW_SECS);
    map.retain(|_, entries| {
        entries.retain(|t| now.duration_since(*t) < window);
        !entries.is_empty()
    });
    let entries = map.entry(key).or_default();
    if !admit(entries, now, window, ACCOUNT_MAX_ATTEMPTS) {
        return Err(ApiError::RateLimited);
    }
    Ok(())
}
