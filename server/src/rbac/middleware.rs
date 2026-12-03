//! Central authorization middleware (spec 8, security-rbac skill).
//! A client's screen state or locally cached role is never authorization:
//! every protected request re-derives identity and permissions server-side.

use axum::extract::Request;
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::Response;
use sqlx::PgPool;
use std::collections::HashSet;
use uuid::Uuid;

use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::rbac::app_type;
use crate::state::AppState;

/// Server-side authorization context attached to every authenticated request.
#[derive(Clone, Debug)]
pub struct AuthContext {
    pub user_id: Uuid,
    pub username: String,
    pub session_id: Uuid,
    pub permissions: HashSet<String>,
    /// Kind of device this session was opened from (`devices.app_type`).
    /// `None` only for sessions created before a device was bound.
    pub app_type: Option<String>,
}

impl AuthContext {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.contains(permission)
    }

    /// Deny-by-default check used by every protected handler.
    pub fn require(&self, permission: &str) -> ApiResult<()> {
        if self.has(permission) {
            Ok(())
        } else {
            Err(ApiError::Forbidden(permission.to_string()))
        }
    }

    pub fn require_any(&self, permissions: &[&str]) -> ApiResult<()> {
        if permissions.iter().any(|p| self.has(p)) {
            Ok(())
        } else {
            Err(ApiError::Forbidden(permissions.join(" or ")))
        }
    }
}

/// Extract the bearer token from a request (used by REST middleware).
pub fn bearer_token(req: &Request) -> Option<String> {
    let value = req.headers().get(AUTHORIZATION)?.to_str().ok()?;
    let value = value
        .strip_prefix("Bearer ")
        .or_else(|| value.strip_prefix("bearer "))?;
    Some(value.trim().to_string())
}

/// Load the effective permission set for a user:
/// role grants minus explicit denials, plus explicit grants.
pub async fn load_permissions(pool: &PgPool, user_id: Uuid) -> ApiResult<HashSet<String>> {
    let role_granted: Vec<(String,)> = sqlx::query_as(
        r#"
        SELECT DISTINCT p.code
        FROM user_roles ur
        JOIN role_permissions rp ON rp.role_id = ur.role_id
        JOIN permissions p ON p.id = rp.permission_id
        WHERE ur.user_id = $1
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let mut set: HashSet<String> = role_granted.into_iter().map(|(c,)| c).collect();

    let overrides: Vec<(String, bool)> = sqlx::query_as(
        r#"
        SELECT p.code, up.granted
        FROM user_permissions up
        JOIN permissions p ON p.id = up.permission_id
        WHERE up.user_id = $1
        "#,
    )
    .bind(user_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    for (code, granted) in overrides {
        if granted {
            set.insert(code);
        } else {
            set.remove(&code);
        }
    }
    Ok(set)
}

/// Extractor: handlers take `auth: AuthContext` and get 401 automatically
/// when the middleware has not attached a context (public routes).
impl axum::extract::FromRequestParts<AppState> for AuthContext {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        _state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<AuthContext>()
            .cloned()
            .ok_or(ApiError::Unauthorized)
    }
}

/// Authentication middleware: validates the JWT, checks the session is
/// alive (revocation binds at `sid`), verifies the user is active, then
/// attaches the AuthContext.
pub async fn auth_mw(
    axum::extract::State(state): axum::extract::State<AppState>,
    req: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let token = bearer_token(&req).ok_or(ApiError::Unauthorized)?;
    let claims = service::decode_access_token(&state.config, &token)?;

    // Session must still exist, be unrevoked and unexpired. The device's
    // app_type comes along: it bounds what this caller may reach (F-29).
    let alive: Option<(Uuid, Option<String>)> = sqlx::query_as(
        r#"
        SELECT s.id, d.app_type
        FROM sessions s
        LEFT JOIN devices d ON d.id = s.device_id
        WHERE s.id = $1 AND s.revoked_at IS NULL AND s.expires_at > now()
        "#,
    )
    .bind(claims.sid)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let Some((_, app_type)) = alive else {
        return Err(ApiError::Unauthorized);
    };

    // Device-kind boundary: a KDS or customer-display terminal is limited to
    // its own routes even when its user has broader permissions.
    app_type::enforce(app_type.as_deref(), req.method().as_str(), req.uri().path())?;

    // User must exist and be active.
    let user: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, username FROM users WHERE id = $1 AND is_active = TRUE AND deleted_at IS NULL",
    )
    .bind(claims.sub)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let Some((user_id, username)) = user else {
        return Err(ApiError::Unauthorized);
    };

    let permissions = load_permissions(&state.pool, user_id).await?;

    sqlx::query("UPDATE sessions SET last_seen_at = now() WHERE id = $1")
        .bind(claims.sid)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;

    let ctx = AuthContext {
        user_id,
        username,
        session_id: claims.sid,
        permissions,
        app_type,
    };

    let mut req = req;
    req.extensions_mut().insert(ctx);
    Ok(next.run(req).await)
}
