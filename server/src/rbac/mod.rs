//! Users, roles, permissions and audit-log routes (Phase 2).
//! All authorization is enforced server-side here; clients cannot grant
//! themselves anything through crafted requests.

pub mod app_type;
pub mod devices;
pub mod middleware;
pub mod wire;

mod audit;
mod guards;
mod overrides;
mod roles;
mod users;

use axum::routing::{get, post, put};
use axum::Router;

use crate::state::AppState;
use audit::list_audit_logs;
use overrides::{list_permission_overrides, set_permission_overrides};
use roles::{create_role, delete_role, list_permissions, list_roles, update_role};
use users::{
    create_user, delete_user, get_user, list_users, revoke_user_sessions, set_user_roles,
    update_user,
};

// ---------------------------------------------------------------------------
// Router
// ---------------------------------------------------------------------------

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/users", get(list_users).post(create_user))
        .route(
            "/users/{id}",
            get(get_user).patch(update_user).delete(delete_user),
        )
        .route("/users/{id}/roles", put(set_user_roles))
        .route(
            "/users/{id}/permission-overrides",
            get(list_permission_overrides).put(set_permission_overrides),
        )
        .route("/users/{id}/revoke-sessions", post(revoke_user_sessions))
        .route("/roles", get(list_roles).post(create_role))
        .route(
            "/roles/{id}",
            axum::routing::patch(update_role).delete(delete_role),
        )
        .route("/permissions", get(list_permissions))
        .route("/audit-logs", get(list_audit_logs))
        .merge(devices::protected_router())
}

/// Device pairing route — merged into the rate-limited public router.
pub fn public_router() -> Router<AppState> {
    devices::public_router()
}
