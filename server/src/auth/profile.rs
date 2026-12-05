//! Shared user profile shape returned by login/session responses.

use serde_json::json;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};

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
