//! Shared authorization guards used by user, role and override management.

use uuid::Uuid;

use super::middleware::AuthContext;
use crate::error::{ApiError, ApiResult};

/// Authorization cannot exceed the actor's own permission set: an account with
/// `users.manage`/`roles.manage` must not be able to mint an Owner (F-25).
pub(super) async fn assert_can_grant(
    _conn: &mut sqlx::PgConnection,
    auth: &AuthContext,
    codes: &[String],
) -> ApiResult<()> {
    let missing: Vec<&str> = codes
        .iter()
        .map(String::as_str)
        .filter(|code| !auth.has(code))
        .collect();
    if !missing.is_empty() {
        return Err(ApiError::Forbidden(format!(
            "cannot grant permissions not held by the actor: {}",
            missing.join(", ")
        )));
    }
    Ok(())
}

/// Refuse an operation that would leave the installation with no active Owner.
pub(super) async fn assert_not_last_owner(
    conn: &mut sqlx::PgConnection,
    user_id: Uuid,
) -> ApiResult<()> {
    let (target_is_owner,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM user_roles ur JOIN roles r ON r.id = ur.role_id
        WHERE ur.user_id = $1 AND r.name = 'Owner'
        "#,
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;
    if target_is_owner == 0 {
        return Ok(());
    }
    let (other_owners,): (i64,) = sqlx::query_as(
        r#"
        SELECT count(*) FROM users u
        JOIN user_roles ur ON ur.user_id = u.id
        JOIN roles r ON r.id = ur.role_id
        WHERE r.name = 'Owner' AND u.is_active AND u.deleted_at IS NULL AND u.id <> $1
        "#,
    )
    .bind(user_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(ApiError::from)?;
    if other_owners == 0 {
        return Err(ApiError::Conflict(
            "cannot remove, deactivate or delete the last active Owner".into(),
        ));
    }
    Ok(())
}

pub(super) fn validate_pin(pin: &str) -> ApiResult<()> {
    if pin.len() < 4 || pin.len() > 6 || !pin.chars().all(|c| c.is_ascii_digit()) {
        return Err(ApiError::Validation("PIN must be 4-6 digits".into()));
    }
    Ok(())
}
