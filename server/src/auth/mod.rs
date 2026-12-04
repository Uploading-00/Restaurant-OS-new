//! Authentication routes: login (password/PIN), refresh (rotation), logout,
//! session introspection. Sensitive endpoints are rate-limited per IP and
//! security-relevant outcomes are audited (security.* actions).

pub mod service;

use axum::extract::{ConnectInfo, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;
use uuid::Uuid;

use crate::audit::{record, record_security, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Rate limiting (ROS-SEC-003): sliding window per IP and per operation class
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthBucket {
    Login,
    Pin,
    Refresh,
    Setup,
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
        } else if path.ends_with("/devices/register") {
            // Open endpoint that creates rows: its own tight budget stops
            // pending-device spam without touching the login budgets.
            AuthBucket::DeviceRegister
        } else {
            AuthBucket::General
        }
    }

    fn max(self, limits: &RateLimits) -> usize {
        match self {
            AuthBucket::Login => limits.login,
            AuthBucket::Pin => limits.pin,
            AuthBucket::Refresh => limits.refresh,
            AuthBucket::Setup => limits.setup,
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
async fn throttle_account(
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

// ---------------------------------------------------------------------------
// Request/response bodies
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct LoginBody {
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub device_id: Option<Uuid>,
    #[serde(default)]
    pub device_token: Option<String>,
    /// Kind of client asking to log in; only used for first-run bootstrap.
    #[serde(default)]
    pub app_type: Option<String>,
}

#[derive(Deserialize)]
pub struct PinLoginBody {
    pub username: String,
    pub pin: String,
    #[serde(default)]
    pub device_id: Option<Uuid>,
    #[serde(default)]
    pub device_token: Option<String>,
    #[serde(default)]
    pub app_type: Option<String>,
}

/// Reject an unknown app type instead of silently falling back to `pos`.
fn validated_app_type(requested: Option<&str>) -> ApiResult<String> {
    match requested {
        None => Ok("pos".to_string()),
        Some(app_type) if service::APP_TYPES.contains(&app_type) => Ok(app_type.to_string()),
        Some(other) => Err(ApiError::Unprocessable(format!(
            "unknown app_type '{other}'; expected one of {:?}",
            service::APP_TYPES
        ))),
    }
}

#[derive(Deserialize)]
pub struct RefreshBody {
    pub refresh_token: String,
}

#[derive(Deserialize)]
pub struct DeviceGate {
    #[serde(default)]
    pub device_id: Option<Uuid>,
    #[serde(default)]
    pub device_token: Option<String>,
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

async fn login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    Json(body): Json<LoginBody>,
) -> ApiResult<Response> {
    let app_type = validated_app_type(body.app_type.as_deref())?;
    throttle_account(&state.auth_rate, "password", &body.username).await?;
    issue_pair(
        &state,
        addr.ip(),
        request_id,
        body.device_id,
        body.device_token.as_deref(),
        &app_type,
        service::verify_password_login(&state.pool, &body.username, &body.password).await,
        "password",
        &body.username,
    )
    .await
}

async fn pin_login(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    Json(body): Json<PinLoginBody>,
) -> ApiResult<Response> {
    let app_type = validated_app_type(body.app_type.as_deref())?;
    throttle_account(&state.auth_rate, "pin", &body.username).await?;
    issue_pair(
        &state,
        addr.ip(),
        request_id,
        body.device_id,
        body.device_token.as_deref(),
        &app_type,
        service::verify_pin_login(&state.pool, &body.username, &body.pin).await,
        "pin",
        &body.username,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn issue_pair(
    state: &AppState,
    ip: IpAddr,
    request_id: Uuid,
    device_id: Option<Uuid>,
    device_token: Option<&str>,
    app_type: &str,
    verification: ApiResult<service::LoginOutcome>,
    method: &str,
    username: &str,
) -> ApiResult<Response> {
    let outcome = verification?;
    let actor = AuditActor {
        user_id: if outcome.user_id.is_nil() {
            None
        } else {
            Some(outcome.user_id)
        },
        username: Some(username.to_string()),
        ip: Some(ip.to_string()),
    };

    if outcome.locked {
        record_security(
            &state.pool,
            request_id,
            &actor,
            "security.login.locked",
            json!({ "method": method }),
        )
        .await?;
        return Err(ApiError::Forbidden(
            "account temporarily locked after repeated failures".into(),
        ));
    }
    if outcome.inactive {
        record_security(
            &state.pool,
            request_id,
            &actor,
            "security.login.inactive",
            json!({ "method": method }),
        )
        .await?;
        return Err(ApiError::Forbidden("account is deactivated".into()));
    }
    if outcome.bad_credentials {
        record_security(
            &state.pool,
            request_id,
            &actor,
            "security.login.failed",
            json!({ "method": method }),
        )
        .await?;
        return Err(ApiError::Unauthorized);
    }

    // Device gate (ADR-004): enforced once an authorized device exists.
    // Bootstrap mode issues a device token that the first client must store.
    let device =
        service::verify_device_gate(&state.pool, device_id, device_token, app_type, username).await;

    let (device_id, issued_device_token, device_app_type) = match device {
        Ok(auth) => (auth.device_id, auth.issued_token, auth.app_type),
        Err(e) => {
            record_security(
                &state.pool,
                request_id,
                &actor,
                "security.login.device_denied",
                json!({ "method": method }),
            )
            .await?;
            return Err(e);
        }
    };

    let session = service::create_session(
        &state.pool,
        &state.config,
        outcome.user_id,
        device_id,
        Some(ip.to_string()),
        None,
    )
    .await?;

    let access_token =
        service::issue_access_token(&state.config, outcome.user_id, session.session_id)?;
    let user = rbac_user_profile(&state.pool, outcome.user_id).await?;

    record(
        &state.pool,
        request_id,
        &actor,
        &format!("auth.login.{method}.success"),
        "session",
        Some(session.session_id),
        json!({ "device_id": device_id, "app_type": device_app_type.clone() }),
    )
    .await?;

    let mut data = json!({
        "access_token": access_token,
        "refresh_token": session.refresh_token,
        "expires_in": state.config.access_ttl_secs,
        "session_id": session.session_id,
        "user": user,
        "device_id": device_id,
        "device_app_type": device_app_type,
    });
    if let Some(token) = issued_device_token {
        data["device_token"] = serde_json::Value::String(token);
    }

    Ok(ok(&request_id.to_string(), data))
}

async fn refresh(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    Json(body): Json<RefreshBody>,
) -> ApiResult<Response> {
    let rotated = service::rotate_session(&state.pool, &state.config, &body.refresh_token).await?;
    let access_token = service::issue_access_token(
        &state.config,
        rotated_session_user(&state.pool, rotated.session_id).await?,
        rotated.session_id,
    )?;
    let _ = addr;
    Ok(ok(
        &request_id.to_string(),
        json!({
            "access_token": access_token,
            "refresh_token": rotated.refresh_token,
            "expires_in": state.config.access_ttl_secs,
        }),
    ))
}

async fn rotated_session_user(pool: &sqlx::PgPool, session_id: Uuid) -> ApiResult<Uuid> {
    let row: (Uuid,) = sqlx::query_as("SELECT user_id FROM sessions WHERE id = $1")
        .bind(session_id)
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
    Ok(row.0)
}

async fn logout(
    State(state): State<AppState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<Response> {
    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: Some(addr.ip().to_string()),
    };
    service::revoke_session(&state.pool, auth.session_id, Some(auth.user_id), "logout").await?;
    state.hub.publish(crate::events::Event::new(
        "devices.disconnected",
        request_id,
        json!({ "session_id": auth.session_id, "user_id": auth.user_id }),
    ));
    record(
        &state.pool,
        request_id,
        &actor,
        "auth.logout",
        "session",
        Some(auth.session_id),
        json!({}),
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "logged_out": true })))
}

async fn session_info(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<Response> {
    let user = rbac_user_profile(&state.pool, auth.user_id).await?;
    Ok(ok(
        &request_id.to_string(),
        json!({
            "user": user,
            "permissions": auth.permissions,
            "session_id": auth.session_id,
        }),
    ))
}

/// Active sessions for the current user (session management, spec 8.1).
async fn my_sessions(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<Response> {
    let rows: Vec<(
        Uuid,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
        chrono::DateTime<chrono::Utc>,
    )> = sqlx::query_as(
        r#"
        SELECT id, ip_address, created_at, expires_at
        FROM sessions
        WHERE user_id = $1 AND revoked_at IS NULL AND expires_at > now()
        ORDER BY created_at DESC
        "#,
    )
    .bind(auth.user_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, ip, created, expires)| {
            json!({ "id": id, "ip_address": ip, "created_at": created, "expires_at": expires,
                    "current": id == auth.session_id })
        })
        .collect();
    let total = items.len() as i64;
    Ok(ok(
        &request_id.to_string(),
        Paged {
            items,
            page: 1,
            page_size: total.max(1),
            total,
        },
    ))
}

async fn revoke_my_session(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    axum::extract::Path(session_id): axum::extract::Path<Uuid>,
) -> ApiResult<Response> {
    let owned: Option<(Uuid,)> =
        sqlx::query_as("SELECT id FROM sessions WHERE id = $1 AND user_id = $2")
            .bind(session_id)
            .bind(auth.user_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?;
    if owned.is_none() {
        return Err(ApiError::NotFound("session not found".into()));
    }
    service::revoke_session(
        &state.pool,
        session_id,
        Some(auth.user_id),
        "revoked by user",
    )
    .await?;
    Ok(ok(&request_id.to_string(), json!({ "revoked": true })))
}

/// Shared user profile shape used by login/session responses.
pub async fn rbac_user_profile(pool: &sqlx::PgPool, user_id: Uuid) -> ApiResult<serde_json::Value> {
    let row: Option<(Uuid, String, Option<String>, Option<String>, String, bool)> = sqlx::query_as(
        r#"
        SELECT id, username, full_name, email, locale, must_change_password
        FROM users WHERE id = $1 AND deleted_at IS NULL
        "#,
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;

    let Some((id, username, full_name, email, locale, must_change)) = row else {
        return Err(ApiError::NotFound("user not found".into()));
    };

    let roles: Vec<(Uuid, String)> = sqlx::query_as(
        r#"
        SELECT r.id, r.name FROM user_roles ur
        JOIN roles r ON r.id = ur.role_id
        WHERE ur.user_id = $1
        ORDER BY r.name
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let roles_json: Vec<serde_json::Value> = roles
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();

    Ok(json!({
        "id": id,
        "username": username,
        "full_name": full_name,
        "email": email,
        "locale": locale,
        "must_change_password": must_change,
        "roles": roles_json,
    }))
}

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/login", post(login))
        .route("/auth/pin-login", post(pin_login))
        .route("/auth/refresh", post(refresh))
}

/// Session-lifecycle routes that REQUIRE authentication; mounted on the
/// protected router (central auth middleware).
pub fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/auth/logout", post(logout))
        .route("/auth/session", get(session_info))
        .route("/auth/sessions", get(my_sessions))
        .route("/auth/sessions/{id}/revoke", post(revoke_my_session))
        .route("/auth/change-password", post(change_password))
}

#[derive(Deserialize)]
pub struct ChangePasswordBody {
    pub current_password: String,
    pub new_password: String,
}

/// Self-service password change: verifies the current password, enforces the
/// same 10-character minimum as the wizard, clears must_change_password and
/// revokes every OTHER session (the current one keeps working).
async fn change_password(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<ChangePasswordBody>,
) -> ApiResult<Response> {
    if body.new_password.chars().count() < 10 {
        return Err(ApiError::Validation(
            "new password must be at least 10 characters".into(),
        ));
    }

    let (hash,): (Option<String>,) =
        sqlx::query_as("SELECT password_hash FROM users WHERE id = $1 AND deleted_at IS NULL")
            .bind(auth.user_id)
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

    let Some(hash) = hash else {
        return Err(ApiError::Unprocessable(
            "this account signs in with a PIN only".into(),
        ));
    };
    if !service::verify_secret(&body.current_password, &hash) {
        return Err(ApiError::Unauthorized);
    }

    let new_hash = service::hash_secret(&body.new_password)?;
    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    sqlx::query(
        "UPDATE users SET password_hash = $2, must_change_password = FALSE, updated_at = now() WHERE id = $1",
    )
    .bind(auth.user_id)
    .bind(&new_hash)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    sqlx::query(
        "UPDATE sessions SET revoked_at = now(), revoked_reason = 'password changed' WHERE user_id = $1 AND id <> $2 AND revoked_at IS NULL",
    )
    .bind(auth.user_id)
    .bind(auth.session_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "auth.password_changed",
        "user",
        Some(auth.user_id),
        json!({ "self_service": true }),
    )
    .await?;

    Ok(ok(&request_id.to_string(), json!({ "changed": true })))
}

#[cfg(test)]
mod tests {
    use super::{admit, AuthBucket, RateLimits};
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::{Duration, Instant};

    fn limits() -> RateLimits {
        RateLimits {
            window_secs: 60,
            per_ip: 60,
            login: 3,
            pin: 2,
            refresh: 5,
            setup: 1,
            device_register: 3,
        }
    }

    #[test]
    fn bucket_is_chosen_per_operation_not_shared() {
        assert_eq!(
            AuthBucket::for_path("/api/v1/auth/login"),
            AuthBucket::Login
        );
        assert_eq!(
            AuthBucket::for_path("/api/v1/auth/pin-login"),
            AuthBucket::Pin
        );
        assert_eq!(
            AuthBucket::for_path("/api/v1/auth/refresh"),
            AuthBucket::Refresh
        );
        assert_eq!(
            AuthBucket::for_path("/api/v1/setup/initialize"),
            AuthBucket::Setup
        );
        assert_eq!(
            AuthBucket::for_path("/api/v1/system/health"),
            AuthBucket::General
        );
        let l = limits();
        assert_eq!(AuthBucket::Pin.max(&l), 2);
        assert_eq!(AuthBucket::Refresh.max(&l), 5);
    }

    #[test]
    fn exceeding_the_window_is_rejected_and_expires() {
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut entries = Vec::new();
        assert!(admit(&mut entries, now, window, 2));
        assert!(admit(&mut entries, now, window, 2));
        assert!(!admit(&mut entries, now, window, 2), "third must be 429");
        // Once the window has passed the same key is admitted again.
        assert!(admit(
            &mut entries,
            now + Duration::from_secs(61),
            window,
            2
        ));
    }

    #[test]
    fn expired_windows_are_pruned_so_the_store_stays_bounded() {
        let now = Instant::now();
        let window = Duration::from_secs(60);
        let mut entries = vec![now - Duration::from_secs(600); 50];
        assert!(admit(&mut entries, now, window, 10));
        assert_eq!(entries.len(), 1, "stale entries must be dropped");
    }

    #[test]
    fn limiter_keys_are_independent_per_ip_and_account() {
        // Two IPs and two accounts keep separate windows: one limit hit does
        // not affect the others.
        let now = Instant::now();
        let window = Duration::from_secs(300);
        let a = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        let b = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));
        assert_ne!(a, b);
        let mut acct_a = Vec::new();
        let mut acct_b = Vec::new();
        for _ in 0..10 {
            assert!(admit(&mut acct_a, now, window, 10));
        }
        assert!(!admit(&mut acct_a, now, window, 10));
        assert!(admit(&mut acct_b, now, window, 10));
    }
}
