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
