//! Wire types for auth responses.
//!
//! These structs are what the server serializes and what ts-rs exports to
//! `packages/types/src/generated/`. Closed value sets that live in the database
//! (`locale`, `device_app_type`) keep their runtime type as `String` and pin the
//! generated union with `#[ts(type = ...)]`, so an unexpected stored value is a
//! data problem, never a serialization failure.

use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;

#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct RoleRef {
    pub id: Uuid,
    pub name: String,
}

/// Shared user profile (login, session, user-admin responses).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct User {
    pub id: Uuid,
    pub username: String,
    pub full_name: Option<String>,
    pub email: Option<String>,
    #[ts(type = "\"ar\" | \"en\" | \"fr\"")]
    pub locale: String,
    pub must_change_password: bool,
    pub roles: Vec<RoleRef>,
    /// Present on user-admin rows; the session profile omits it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub is_active: Option<bool>,
}

/// Successful login/pin-login payload.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct LoginResponse {
    pub access_token: String,
    pub refresh_token: String,
    /// Access-token lifetime in seconds (JSON number, never a TS `bigint`).
    #[ts(type = "number")]
    pub expires_in: i64,
    pub session_id: Uuid,
    pub user: User,
    pub device_id: Option<Uuid>,
    /// Issued only in bootstrap mode, when the first client must store it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub device_token: Option<String>,
    #[ts(type = "\"pos\" | \"kds\" | \"waiter\" | \"admin\" | \"reports\" | \"customer_display\"")]
    pub device_app_type: String,
}

/// `GET /auth/session` payload: profile plus effective permissions.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct SessionInfo {
    pub user: User,
    pub permissions: Vec<String>,
    pub session_id: Uuid,
}
