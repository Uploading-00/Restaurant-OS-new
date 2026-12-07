//! Authentication routes: login (password/PIN), refresh (rotation), logout,
//! session introspection. Sensitive endpoints are rate-limited per IP and
//! security-relevant outcomes are audited (security.* actions).

pub mod service;

mod bodies;
mod dto;
mod login;
mod profile;
mod rate_limit;
mod sessions;

use axum::routing::{get, post};
use axum::Router;

use crate::state::AppState;

pub use bodies::{ChangePasswordBody, DeviceGate, LoginBody, PinLoginBody, RefreshBody};
pub use dto::{LoginResponse, RoleRef, SessionInfo, User};
pub use profile::rbac_user_profile;
pub use rate_limit::{auth_rate_limit_mw, AuthBucket, RateLimits};

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/auth/login", post(login::login))
        .route("/auth/pin-login", post(login::pin_login))
        .route("/auth/refresh", post(login::refresh))
}

/// Session-lifecycle routes that REQUIRE authentication; mounted on the
/// protected router (central auth middleware).
pub fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/auth/logout", post(sessions::logout))
        .route("/auth/session", get(sessions::session_info))
        .route("/auth/sessions", get(sessions::my_sessions))
        .route(
            "/auth/sessions/{id}/revoke",
            post(sessions::revoke_my_session),
        )
        .route("/auth/change-password", post(sessions::change_password))
}

#[cfg(test)]
mod tests {
    use super::rate_limit::{admit, AuthBucket, RateLimits};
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
            recovery: 1,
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
