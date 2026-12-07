//! Audit trail (spec 14.2, security-rbac skill). Important operations are
//! recorded with actor, entity, request id and IP. Security events use the
//! `security.` action prefix. Never log credentials or tokens.

use serde_json::{json, Value};
use sqlx::{PgPool, Postgres};
use uuid::Uuid;

use crate::error::ApiResult;

pub struct AuditActor {
    pub user_id: Option<Uuid>,
    pub username: Option<String>,
    pub ip: Option<String>,
}

impl AuditActor {
    /// The authenticated actor for an audit row — the single construction
    /// point for the (user, username, no-IP) shape. A handler that holds the
    /// client address spreads it instead of re-listing the fields:
    /// `AuditActor { ip: Some(..), ..AuditActor::for_user(..) }`.
    pub fn for_user(user_id: Uuid, username: &str) -> Self {
        Self {
            user_id: Some(user_id),
            username: Some(username.to_string()),
            ip: None,
        }
    }

    /// A non-user actor: an unauthenticated credential holder (the P7
    /// recovery code) or a system process.
    pub fn for_system(username: &str, ip: Option<String>) -> Self {
        Self {
            user_id: None,
            username: Some(username.to_string()),
            ip,
        }
    }
}

/// Takes any executor, so an operation can write its audit row inside the same
/// transaction as the change it describes: a crash between the two can then no
/// longer leave a committed change without its entry (or vice versa).
pub async fn record<'e, E>(
    executor: E,
    request_id: Uuid,
    actor: &AuditActor,
    action: &str,
    entity_type: &str,
    entity_id: Option<Uuid>,
    details: Value,
) -> ApiResult<()>
where
    E: sqlx::Executor<'e, Database = Postgres>,
{
    sqlx::query(
        r#"
        INSERT INTO audit_logs (user_id, username, action, entity_type, entity_id, details, ip_address, request_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(actor.user_id)
    .bind(&actor.username)
    .bind(action)
    .bind(entity_type)
    .bind(entity_id)
    .bind(details)
    .bind(&actor.ip)
    .bind(request_id)
    .execute(executor)
    .await
    .map_err(crate::error::ApiError::from)?;
    Ok(())
}

/// Convenience for login/security events that need no entity.
pub async fn record_security(
    pool: &PgPool,
    request_id: Uuid,
    actor: &AuditActor,
    action: &str,
    details: Value,
) -> ApiResult<()> {
    record(pool, request_id, actor, action, "security", None, details).await
}

pub fn empty_details() -> Value {
    json!({})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constructors_fill_the_expected_actor_fields() {
        let id = Uuid::new_v4();
        let user = AuditActor::for_user(id, "owner");
        assert_eq!(user.user_id, Some(id));
        assert_eq!(user.username.as_deref(), Some("owner"));
        assert_eq!(user.ip, None);

        // The spread form is how a caller with an address keeps one
        // construction point.
        let with_ip = AuditActor {
            ip: Some("10.0.0.7".into()),
            ..AuditActor::for_user(id, "owner")
        };
        assert_eq!(with_ip.ip.as_deref(), Some("10.0.0.7"));
        assert_eq!(with_ip.user_id, Some(id));

        let system = AuditActor::for_system("recovery-code", Some("10.0.0.9".into()));
        assert_eq!(system.user_id, None);
        assert_eq!(system.username.as_deref(), Some("recovery-code"));
        assert_eq!(system.ip.as_deref(), Some("10.0.0.9"));
    }
}
