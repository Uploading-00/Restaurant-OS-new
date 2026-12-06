//! Job leasing (ROS-PRINT-001) and the direct LAN sender.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

use super::wire::PrintJobKind;

/// Lease given to a worker when it claims a job.
const CLAIM_LEASE_SECS: i64 = 60;

/// A job leased to a worker with its raw ESC/POS payload.
pub struct ClaimedJob {
    pub id: Uuid,
    pub kind: PrintJobKind,
    pub payload: Vec<u8>,
    pub lease_expires_at: chrono::DateTime<chrono::Utc>,
}

fn decode_payload(encoded: &str) -> ApiResult<Vec<u8>> {
    B64.decode(encoded.as_bytes())
        .map_err(|_| ApiError::Internal("print payload decode failed".into()))
}

/// Atomically lease up to `limit` jobs to `worker`. `FOR UPDATE SKIP LOCKED`
/// guarantees two workers never receive the same job; a claim whose lease
/// expired (a crashed worker) becomes claimable again.
pub async fn claim(pool: &sqlx::PgPool, worker: &str, limit: i64) -> ApiResult<Vec<ClaimedJob>> {
    let mut tx = pool.begin().await.map_err(ApiError::from)?;
    #[derive(sqlx::FromRow)]
    struct ClaimRow {
        id: Uuid,
        kind: PrintJobKind,
        payload: String,
        lease_expires_at: chrono::DateTime<chrono::Utc>,
    }
    let rows: Vec<ClaimRow> = sqlx::query_as(
        r#"
        WITH candidate AS (
            SELECT id FROM print_jobs
            WHERE status IN ('pending', 'retrying')
               OR (status = 'claimed' AND lease_expires_at < now())
            ORDER BY created_at
            FOR UPDATE SKIP LOCKED
            LIMIT $2
        )
        UPDATE print_jobs p
        SET status = 'claimed', claimed_by = $1, claimed_at = now(),
            lease_expires_at = now() + make_interval(secs => $3), updated_at = now()
        FROM candidate c
        WHERE p.id = c.id
        RETURNING p.id, p.kind, p.payload, p.lease_expires_at
        "#,
    )
    .bind(worker)
    .bind(limit.clamp(1, 50))
    .bind(CLAIM_LEASE_SECS as f64)
    .fetch_all(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    tx.commit().await.map_err(ApiError::from)?;

    let mut jobs = Vec::with_capacity(rows.len());
    for row in rows {
        jobs.push(ClaimedJob {
            id: row.id,
            kind: row.kind,
            payload: decode_payload(&row.payload)?,
            lease_expires_at: row.lease_expires_at,
        });
    }
    Ok(jobs)
}

/// Lease one specific job (the direct sender's path). `None` means another
/// worker owns it, it already left the spool, or it was cancelled.
async fn claim_one(pool: &sqlx::PgPool, worker: &str, job_id: Uuid) -> ApiResult<Option<Vec<u8>>> {
    let row: Option<(String,)> = sqlx::query_as(
        r#"
        UPDATE print_jobs
        SET status = 'claimed', claimed_by = $2, claimed_at = now(),
            lease_expires_at = now() + make_interval(secs => $3), updated_at = now()
        WHERE id = $1
          AND (status IN ('pending', 'retrying')
               OR (status = 'claimed' AND lease_expires_at < now()))
        RETURNING payload
        "#,
    )
    .bind(job_id)
    .bind(worker)
    .bind(CLAIM_LEASE_SECS as f64)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;
    match row {
        Some((payload,)) => Ok(Some(decode_payload(&payload)?)),
        None => Ok(None),
    }
}

/// Hand a job back to the spool without consuming an attempt (e.g. no printer
/// is configured on this host, so a LAN agent should take it).
async fn release(pool: &sqlx::PgPool, job_id: Uuid, worker: &str, error: &str) {
    let _ = sqlx::query(
        r#"
        UPDATE print_jobs
        SET status = 'pending', claimed_by = NULL, claimed_at = NULL,
            lease_expires_at = NULL, error = $3, updated_at = now()
        WHERE id = $1 AND claimed_by = $2
        "#,
    )
    .bind(job_id)
    .bind(worker)
    .bind(error)
    .execute(pool)
    .await;
}

/// Direct LAN send of a *claimed* job to an ESC/POS printer on TCP 9100.
/// Claiming first is what stops the direct sender and a LAN agent from
/// executing the same job in parallel.
pub(super) async fn try_send(state: &AppState, job_id: Uuid, worker: &str) -> Result<(), String> {
    let Some(payload) = claim_one(&state.pool, worker, job_id)
        .await
        .map_err(|e| e.to_string())?
    else {
        return Err("print job is owned by another worker or already left the spool".into());
    };
    let Some(host) = state.config.printer_host.clone() else {
        release(
            &state.pool,
            job_id,
            worker,
            "no printer configured (ROS_PRINTER_HOST unset)",
        )
        .await;
        return Err("no printer configured (ROS_PRINTER_HOST unset)".into());
    };

    let _ = sqlx::query(
        "UPDATE print_jobs SET status = 'sending', updated_at = now() WHERE id = $1 AND claimed_by = $2",
    )
    .bind(job_id)
    .bind(worker)
    .execute(&state.pool)
    .await;

    let addr = format!("{host}:{}", state.config.printer_port);
    use tokio::io::AsyncWriteExt;
    let result = tokio::time::timeout(std::time::Duration::from_secs(5), async move {
        let mut stream = tokio::net::TcpStream::connect(&addr)
            .await
            .map_err(|e| e.to_string())?;
        stream
            .write_all(&payload)
            .await
            .map_err(|e| e.to_string())?;
        stream.flush().await.map_err(|e| e.to_string())?;
        Ok::<(), String>(())
    })
    .await
    .map_err(|_| "printer timeout".to_string())
    .and_then(|r| r);

    match result {
        Ok(()) => {
            let _ = sqlx::query(
                r#"
                UPDATE print_jobs
                SET status = 'sent', sent_at = now(), attempts = attempts + 1,
                    error = NULL, claimed_by = NULL, claimed_at = NULL,
                    lease_expires_at = NULL, updated_at = now()
                WHERE id = $1 AND claimed_by = $2
                "#,
            )
            .bind(job_id)
            .bind(worker)
            .execute(&state.pool)
            .await;
            Ok(())
        }
        Err(e) => {
            // Two transient failures stay retryable ('retrying'); the third
            // gives up ('failed'). A print agent or the admin console can
            // still retry or cancel either state.
            let _ = sqlx::query(
                r#"
                UPDATE print_jobs
                SET status = CASE WHEN attempts + 1 >= 3 THEN 'failed' ELSE 'retrying' END,
                    attempts = attempts + 1, error = $2, claimed_by = NULL,
                    claimed_at = NULL, lease_expires_at = NULL, updated_at = now()
                WHERE id = $1 AND claimed_by = $3
                "#,
            )
            .bind(job_id)
            .bind(&e)
            .bind(worker)
            .execute(&state.pool)
            .await;
            Err(e)
        }
    }
}
