//! Shared user profile shape returned by login/session responses.

use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

use super::dto::{RoleRef, User};

/// Shared user profile shape used by login/session responses.
pub async fn rbac_user_profile(pool: &sqlx::PgPool, user_id: Uuid) -> ApiResult<User> {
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

    Ok(User {
        id,
        username,
        full_name,
        email,
        locale,
        must_change_password: must_change,
        roles: roles
            .into_iter()
            .map(|(id, name)| RoleRef { id, name })
            .collect(),
        // The session profile never carries the admin-only active flag.
        is_active: None,
    })
}
