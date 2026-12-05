//! HTTP surface of the print spool.

use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::Json;
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

use super::enqueue::enqueue;
use super::payloads::{receipt_payload, ticket_payload};
use super::spool::claim;

#[derive(Deserialize)]
pub(super) struct PrintBody {
    kind: String, // receipt | kitchen_ticket
    #[serde(default)]
    order_id: Option<Uuid>,
    #[serde(default)]
    invoice_id: Option<Uuid>,
    #[serde(default)]
    ticket_id: Option<Uuid>,
}

#[derive(Deserialize)]
pub(super) struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    status: Option<String>,
}

pub(super) async fn create_job(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<PrintBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.print")?;

    let footer: String =
        sqlx::query_scalar("SELECT restaurant_name FROM restaurant_settings LIMIT 1")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let footer = format!("{footer} — thank you");

    let (payload, order_id, invoice_id, station_id, kind_label) = match body.kind.as_str() {
        "receipt" => {
            let invoice_id = body
                .invoice_id
                .ok_or_else(|| ApiError::Validation("invoice_id required for receipt".into()))?;
            let (payload, _label) = receipt_payload(&state.pool, invoice_id, &footer).await?;
            (payload, body.order_id, Some(invoice_id), None, "receipt")
        }
        "kitchen_ticket" => {
            let ticket_id = body.ticket_id.ok_or_else(|| {
                ApiError::Validation("ticket_id required for kitchen_ticket".into())
            })?;
            let (payload, _label) = ticket_payload(&state.pool, ticket_id).await?;
            let station: Option<Uuid> =
                sqlx::query_scalar("SELECT station_id FROM kds_tickets WHERE id = $1")
                    .bind(ticket_id)
                    .fetch_optional(&state.pool)
                    .await
                    .map_err(ApiError::from)?;
            (payload, None, None, station, "kitchen_ticket")
        }
        other => {
            return Err(ApiError::Validation(format!(
                "kind must be receipt|kitchen_ticket, got {other}"
            )))
        }
    };

    let printer = state
        .config
        .printer_host
        .clone()
        .unwrap_or_else(|| "spool".into());
    // An explicit print request from the console is a new job every time.
    let job_id = enqueue(
        &state, kind_label, order_id, invoice_id, station_id, payload, &printer, None,
    )
    .await?;
    // Who asked for this job (the spool carries it for the audit trail).
    let _ = sqlx::query("UPDATE print_jobs SET requested_by = $2 WHERE id = $1")
        .bind(job_id)
        .bind(auth.user_id)
        .execute(&state.pool)
        .await;

    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "print.job_created",
        "print_job",
        Some(job_id),
        json!({ "kind": kind_label }),
    )
    .await?;

    state.hub.publish(crate::events::Event::new(
        "printing.updated",
        request_id,
        json!({ "job_id": job_id, "kind": kind_label }),
    ));
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": job_id, "kind": kind_label }),
    ))
}

pub(super) async fn list_jobs(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<ListQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.view")?;
    let page = q.page.unwrap_or(1).max(1);
    let page_size = q.page_size.unwrap_or(25).clamp(1, 100);

    let total: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM print_jobs WHERE ($1::text IS NULL OR status = $1)",
    )
    .bind(&q.status)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow, serde::Serialize)]
    struct Job {
        id: Uuid,
        kind: String,
        order_id: Option<Uuid>,
        invoice_id: Option<Uuid>,
        station_id: Option<Uuid>,
        requested_by: Option<Uuid>,
        status: String,
        attempts: i32,
        error: Option<String>,
        printer: Option<String>,
        created_at: chrono::DateTime<chrono::Utc>,
        sent_at: Option<chrono::DateTime<chrono::Utc>>,
        printed_at: Option<chrono::DateTime<chrono::Utc>>,
        cancelled_at: Option<chrono::DateTime<chrono::Utc>>,
        claimed_by: Option<String>,
        claimed_at: Option<chrono::DateTime<chrono::Utc>>,
        lease_expires_at: Option<chrono::DateTime<chrono::Utc>>,
    }
    let items: Vec<Job> = sqlx::query_as(
        r#"
        SELECT id, kind, order_id, invoice_id, station_id, requested_by, status,
               attempts, error, printer, created_at, sent_at, printed_at, cancelled_at,
               claimed_by, claimed_at, lease_expires_at
        FROM print_jobs WHERE ($1::text IS NULL OR status = $1)
        ORDER BY created_at DESC LIMIT $2 OFFSET $3
        "#,
    )
    .bind(&q.status)
    .bind(page_size)
    .bind((page - 1) * page_size)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    Ok(ok(
        &request_id.to_string(),
        Paged {
            items,
            page,
            page_size,
            total,
        },
    ))
}

/// Raw ESC/POS bytes for a print agent (application/octet-stream).
pub(super) async fn raw_job(
    State(state): State<AppState>,
    RequestId(_request_id): RequestId,
    auth: AuthContext,
    Path(job_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.view")?;
    let encoded: Option<String> =
        sqlx::query_scalar("SELECT payload FROM print_jobs WHERE id = $1")
            .bind(job_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let Some(encoded) = encoded else {
        return Err(ApiError::NotFound("print job not found".into()));
    };
    let bytes = B64
        .decode(encoded.as_bytes())
        .map_err(|_| ApiError::Internal("decode".into()))?;

    use axum::http::header::CONTENT_TYPE;
    Ok(([(CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
}

pub(super) async fn mark_job(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(job_id): Path<Uuid>,
    Json(body): Json<MarkBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.print")?;
    if !["sent", "failed", "printed", "retrying"].contains(&body.status.as_str()) {
        return Err(ApiError::Validation(
            "status must be sent|failed|printed|retrying".into(),
        ));
    }
    // A cancelled job is terminal: printing it now would be a silent restart.
    let current: Option<String> = sqlx::query_scalar("SELECT status FROM print_jobs WHERE id = $1")
        .bind(job_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let Some(current) = current else {
        return Err(ApiError::NotFound("print job not found".into()));
    };
    if current == "cancelled" {
        return Err(ApiError::Conflict("print job was cancelled".into()));
    }
    // Only the worker holding the claim may report its outcome; anything else
    // means the job was already resolved (or never claimed) and applying a
    // stale result would overwrite the truthful state.
    if !matches!(current.as_str(), "claimed" | "sending" | "sent" | "printed") {
        return Err(ApiError::Conflict(format!(
            "print job is in status '{current}' and is not claimed by a worker"
        )));
    }
    let result = sqlx::query(
        r#"
        UPDATE print_jobs SET status = $2,
            sent_at = CASE WHEN $2 IN ('sent','printed') THEN COALESCE(sent_at, now()) ELSE sent_at END,
            printed_at = CASE WHEN $2 = 'printed' THEN COALESCE(printed_at, now()) ELSE printed_at END,
            error = CASE WHEN $2 IN ('sent','printed') THEN NULL ELSE $3 END,
            claimed_by = NULL, claimed_at = NULL, lease_expires_at = NULL,
            updated_at = now()
        WHERE id = $1 AND status IN ('claimed','sending','sent','printed')
        "#,
    )
    .bind(job_id)
    .bind(&body.status)
    .bind(&body.error)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("print job not found".into()));
    }
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": job_id, "status": body.status }),
    ))
}

#[derive(Deserialize)]
pub(super) struct ClaimRequest {
    /// Maximum jobs to lease in one call (1–50).
    #[serde(default)]
    max: Option<i64>,
    /// Worker name recorded on the lease; a LAN agent normally leaves it out.
    #[serde(default)]
    worker: Option<String>,
}

/// POST /print/jobs/claim — lease spool jobs atomically.
pub(super) async fn claim_jobs(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<ClaimRequest>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.print")?;
    let worker = body
        .worker
        .as_deref()
        .unwrap_or("lan-agent")
        .trim()
        .to_lowercase();
    if worker.is_empty()
        || worker.len() > 64
        || !worker
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ApiError::Validation(
            "worker must be 1–64 characters: letters, digits, dash or underscore".into(),
        ));
    }

    let jobs = claim(&state.pool, &worker, body.max.unwrap_or(10)).await?;
    let items: Vec<serde_json::Value> = jobs
        .iter()
        .map(|job| {
            json!({
                "id": job.id,
                "kind": job.kind,
                "payload": B64.encode(&job.payload),
                "lease_expires_at": job.lease_expires_at,
            })
        })
        .collect();
    if !items.is_empty() {
        state.hub.publish(crate::events::Event::new(
            "printing.updated",
            request_id,
            json!({ "claimed": items.len(), "worker": worker }),
        ));
    }
    Ok(ok(
        &request_id.to_string(),
        json!({ "worker": worker, "items": items }),
    ))
}

#[derive(Deserialize)]
pub(super) struct MarkBody {
    status: String,
    #[serde(default)]
    error: Option<String>,
}

/// Reprint: duplicate an existing receipt/ticket job (fresh spool entry).
pub(super) async fn reprint(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(job_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.print")?;
    #[derive(sqlx::FromRow)]
    struct Src {
        kind: String,
        order_id: Option<Uuid>,
        invoice_id: Option<Uuid>,
        station_id: Option<Uuid>,
        payload: String,
    }
    let src: Src = sqlx::query_as(
        "SELECT kind, order_id, invoice_id, station_id, payload FROM print_jobs WHERE id = $1",
    )
    .bind(job_id)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("print job not found".into()))?;

    let printer = state
        .config
        .printer_host
        .clone()
        .unwrap_or_else(|| "spool".into());
    // A reprint is a new, explicit job with an audit event — it has no dedupe
    // key, so it is never suppressed as a duplicate.
    let new_id = enqueue(
        &state,
        &src.kind,
        src.order_id,
        src.invoice_id,
        src.station_id,
        B64.decode(src.payload.as_bytes())
            .map_err(|_| ApiError::Internal("decode".into()))?,
        &printer,
        None,
    )
    .await?;
    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "print.reprinted",
        "print_job",
        Some(new_id),
        json!({ "source": job_id }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": new_id, "kind": src.kind }),
    ))
}

/// Cancel a job that has not reached the printer yet.
pub(super) async fn cancel_job(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(job_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.print")?;
    let result = sqlx::query(
        r#"
        UPDATE print_jobs
        SET status = 'cancelled', cancelled_at = now(), cancelled_by = $2, updated_at = now()
        WHERE id = $1 AND status IN ('pending', 'retrying', 'failed')
        "#,
    )
    .bind(job_id)
    .bind(auth.user_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;

    if result.rows_affected() == 0 {
        let exists: Option<String> =
            sqlx::query_scalar("SELECT status FROM print_jobs WHERE id = $1")
                .bind(job_id)
                .fetch_optional(&state.pool)
                .await
                .map_err(ApiError::from)?;
        return match exists {
            None => Err(ApiError::NotFound("print job not found".into())),
            Some(status) => Err(ApiError::Conflict(format!(
                "cannot cancel a job in status '{status}'"
            ))),
        };
    }

    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "print.job_cancelled",
        "print_job",
        Some(job_id),
        json!({}),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "printing.updated",
        request_id,
        json!({ "job_id": job_id, "status": "cancelled" }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": job_id, "status": "cancelled" }),
    ))
}

/// Re-queue a failed/retrying/cancelled job. The direct send is attempted
/// again; without a configured printer the job stays `pending` for the agent.
pub(super) async fn retry_job(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(job_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("printing.print")?;
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM print_jobs WHERE id = $1")
        .bind(job_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?;
    let Some(status) = status else {
        return Err(ApiError::NotFound("print job not found".into()));
    };
    if !matches!(status.as_str(), "failed" | "retrying" | "cancelled") {
        return Err(ApiError::Conflict(format!(
            "cannot retry a job in status '{status}'"
        )));
    }

    sqlx::query(
        r#"
        UPDATE print_jobs
        SET status = 'pending', error = NULL, cancelled_at = NULL,
            cancelled_by = NULL, claimed_by = NULL, claimed_at = NULL,
            lease_expires_at = NULL, updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(job_id)
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;

    if let Err(e) = super::spool::try_send(&state, job_id, "direct-sender").await {
        tracing::warn!(job = %job_id, error = %e, "print job re-queued in spool");
    }

    let status: String = sqlx::query_scalar("SELECT status FROM print_jobs WHERE id = $1")
        .bind(job_id)
        .fetch_one(&state.pool)
        .await
        .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &AuditActor {
            user_id: Some(auth.user_id),
            username: Some(auth.username.clone()),
            ip: None,
        },
        "print.job_retried",
        "print_job",
        Some(job_id),
        json!({ "status": status }),
    )
    .await?;
    state.hub.publish(crate::events::Event::new(
        "printing.updated",
        request_id,
        json!({ "job_id": job_id, "status": status }),
    ));
    Ok(ok(
        &request_id.to_string(),
        json!({ "id": job_id, "status": status }),
    ))
}
