//! Print job spool (Phase 4).
//!
//! The server builds the ESC/POS payload, records the job, and — when
//! `ROS_PRINTER_HOST` is configured — attempts a direct LAN send (port 9100,
//! the de-facto ESC/POS standard). Without a configured printer the job
//! stays `pending` so a print agent on the LAN can claim it.
//!
//! One queue, one claim (ROS-PRINT-001): `pending | retrying → claimed →
//! sending → sent | failed | retrying`. Both the direct sender and every LAN
//! agent lease jobs with `FOR UPDATE SKIP LOCKED`, so the same job cannot be
//! executed twice. A dead worker's lease expires and the job is reclaimable.
//! `sent` means the bytes were delivered to the socket — never that paper
//! physically printed.

pub mod escpos;

use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rust_decimal::Decimal;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{ok, Paged};
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Payload builders (server-computed only — the client never prints numbers)
// ---------------------------------------------------------------------------

async fn receipt_payload(
    pool: &sqlx::PgPool,
    invoice_id: Uuid,
    footer: &str,
) -> ApiResult<(Vec<u8>, String)> {
    #[derive(sqlx::FromRow)]
    struct Inv {
        invoice_number: String,
        issue_date: chrono::DateTime<chrono::Utc>,
        subtotal: Decimal,
        discount_total: Decimal,
        tax_total: Decimal,
        total: Decimal,
        currency: String,
        order_id: Uuid,
        issued_by_name: String,
        order_number: i64,
        table_name: Option<String>,
    }
    let inv: Inv = sqlx::query_as(
        r#"
        SELECT i.invoice_number, i.issue_date, i.subtotal, i.discount_total, i.tax_total,
               i.total, i.currency, i.order_id, u.username AS issued_by_name,
               o.order_number, dt.name AS table_name
        FROM invoices i
        JOIN users u ON u.id = i.issued_by
        JOIN orders o ON o.id = i.order_id
        LEFT JOIN dining_tables dt ON dt.id = o.table_id
        WHERE i.id = $1
        "#,
    )
    .bind(invoice_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("invoice not found".into()))?;

    #[derive(sqlx::FromRow)]
    struct Item {
        product_name: String,
        quantity: i32,
        unit_price: Decimal,
        line_total: Decimal,
    }
    let items: Vec<Item> = sqlx::query_as(
        r#"
        SELECT product_name, quantity, unit_price, line_total
        FROM order_items WHERE order_id = $1 AND status <> 'void'
        ORDER BY created_at
        "#,
    )
    .bind(inv.order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    #[derive(sqlx::FromRow)]
    struct Pay {
        method: String,
        amount: Decimal,
    }
    let pays: Vec<Pay> = sqlx::query_as(
        r#"
        SELECT pm.code AS method, p.amount
        FROM payments p JOIN payment_methods pm ON pm.id = p.payment_method_id
        WHERE p.order_id = $1 AND p.status = 'completed'
        ORDER BY p.received_at
        "#,
    )
    .bind(inv.order_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let restaurant_name: String =
        sqlx::query_scalar("SELECT restaurant_name FROM restaurant_settings LIMIT 1")
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;

    let f2 = |d: Decimal| d.to_string();
    let data = escpos::ReceiptData {
        restaurant_name,
        invoice_number: inv.invoice_number.clone(),
        issue_date: inv.issue_date,
        cashier: inv.issued_by_name,
        order_number: inv.order_number,
        table_name: inv.table_name,
        items: items
            .into_iter()
            .map(|i| {
                (
                    i.product_name,
                    i.quantity,
                    f2(i.unit_price),
                    f2(i.line_total),
                )
            })
            .collect(),
        subtotal: f2(inv.subtotal),
        discount: f2(inv.discount_total),
        tax: f2(inv.tax_total),
        total: f2(inv.total),
        payments: pays.into_iter().map(|p| (p.method, f2(p.amount))).collect(),
        currency: inv.currency.clone(),
        footer: footer.to_string(),
    };
    Ok((escpos::build_receipt(&data), inv.invoice_number))
}

async fn ticket_payload(pool: &sqlx::PgPool, ticket_id: Uuid) -> ApiResult<(Vec<u8>, String)> {
    #[derive(sqlx::FromRow)]
    struct T {
        ticket_number: i64,
        order_number: i64,
        station: String,
        table_name: Option<String>,
        order_type: String,
        sent_at: chrono::DateTime<chrono::Utc>,
    }
    let t: T = sqlx::query_as(
        r#"
        SELECT t.ticket_number, o.order_number, s.name AS station,
               dt.name AS table_name, o.order_type, t.sent_at
        FROM kds_tickets t
        JOIN orders o ON o.id = t.order_id
        JOIN kds_stations s ON s.id = t.station_id
        LEFT JOIN dining_tables dt ON dt.id = o.table_id
        WHERE t.id = $1
        "#,
    )
    .bind(ticket_id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?
    .ok_or_else(|| ApiError::NotFound("ticket not found".into()))?;

    #[derive(sqlx::FromRow)]
    struct It {
        product_name: String,
        quantity: i32,
        notes: Option<String>,
    }
    let items: Vec<It> = sqlx::query_as(
        "SELECT product_name, quantity, notes FROM kds_ticket_items WHERE ticket_id = $1 AND status <> 'void' ORDER BY created_at",
    )
    .bind(ticket_id)
    .fetch_all(pool)
    .await
    .map_err(ApiError::from)?;

    let data = escpos::TicketData {
        ticket_number: t.ticket_number,
        order_number: t.order_number,
        station: t.station,
        table_name: t.table_name,
        order_type: t.order_type,
        sent_at: t.sent_at,
        items: items
            .into_iter()
            .map(|i| (i.product_name, i.quantity, i.notes))
            .collect(),
    };
    Ok((
        escpos::build_kitchen_ticket(&data),
        format!("ticket-{}", t.ticket_number),
    ))
}

/// Lease given to a worker when it claims a job.
const CLAIM_LEASE_SECS: i64 = 60;

/// A job leased to a worker with its raw ESC/POS payload.
pub struct ClaimedJob {
    pub id: Uuid,
    pub kind: String,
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
    let rows: Vec<(Uuid, String, String, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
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
    for (id, kind, payload, lease_expires_at) in rows {
        jobs.push(ClaimedJob {
            id,
            kind,
            payload: decode_payload(&payload)?,
            lease_expires_at,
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
async fn try_send(state: &AppState, job_id: Uuid, worker: &str) -> Result<(), String> {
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

/// Insert a print job row and attempt the direct send.
///
/// `dedupe_key` identifies the source document (one ticket, one invoice), so a
/// retried request cannot spool the same document twice. A manual reprint
/// passes `None` and is always a new, explicit job.
pub async fn enqueue(
    state: &AppState,
    kind: &str,
    order_id: Option<Uuid>,
    invoice_id: Option<Uuid>,
    station_id: Option<Uuid>,
    payload: Vec<u8>,
    printer: &str,
    dedupe_key: Option<&str>,
) -> ApiResult<Uuid> {
    let encoded = B64.encode(&payload);
    let inserted: Option<Uuid> = sqlx::query_scalar(
        r#"
        INSERT INTO print_jobs
            (kind, order_id, invoice_id, station_id, payload, printer, status, dedupe_key)
        VALUES ($1, $2, $3, $4, $5, $6, 'pending', $7)
        ON CONFLICT (dedupe_key) WHERE dedupe_key IS NOT NULL DO NOTHING
        RETURNING id
        "#,
    )
    .bind(kind)
    .bind(order_id)
    .bind(invoice_id)
    .bind(station_id)
    .bind(&encoded)
    .bind(printer)
    .bind(dedupe_key)
    .fetch_optional(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let job_id = match inserted {
        Some(id) => id,
        None => {
            let key = dedupe_key
                .ok_or_else(|| ApiError::Conflict("print job could not be spooled".into()))?;
            let id: Uuid = sqlx::query_scalar("SELECT id FROM print_jobs WHERE dedupe_key = $1")
                .bind(key)
                .fetch_one(&state.pool)
                .await
                .map_err(ApiError::from)?;
            tracing::info!(job = %id, %key, "print job already spooled for this source");
            return Ok(id);
        }
    };

    let send_result = try_send(state, job_id, "direct-sender").await;
    if let Err(e) = send_result {
        tracing::warn!(job = %job_id, error = %e, "print job left in spool (direct send failed or no printer)");
    }
    Ok(job_id)
}

/// Fire-and-forget kitchen ticket print for a freshly fired ticket.
/// Builds the ESC/POS payload server-side and enqueues it; failures only
/// leave a pending job (never fail the caller's business transaction).
pub async fn enqueue_kitchen(state: &AppState, ticket_id: Uuid) -> ApiResult<Uuid> {
    let (payload, _label) = ticket_payload(&state.pool, ticket_id).await?;
    let printer = state
        .config
        .printer_host
        .clone()
        .unwrap_or_else(|| "spool".into());
    // Routing metadata: which station's ticket this job belongs to.
    let station_id: Option<Uuid> =
        sqlx::query_scalar("SELECT station_id FROM kds_tickets WHERE id = $1")
            .bind(ticket_id)
            .fetch_optional(&state.pool)
            .await
            .map_err(ApiError::from)?
            .flatten();
    enqueue(
        state,
        "kitchen_ticket",
        None,
        None,
        station_id,
        payload,
        &printer,
        Some(&format!("kitchen_ticket:{ticket_id}")),
    )
    .await
}

/// Fire-and-forget receipt print for a freshly issued invoice (payment
/// settlement). Best-effort like the kitchen ticket.
pub async fn enqueue_receipt(state: &AppState, invoice_id: Uuid) -> ApiResult<Uuid> {
    let footer: String =
        sqlx::query_scalar("SELECT restaurant_name FROM restaurant_settings LIMIT 1")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;
    let (payload, _label) =
        receipt_payload(&state.pool, invoice_id, &format!("{footer} — thank you")).await?;
    let printer = state
        .config
        .printer_host
        .clone()
        .unwrap_or_else(|| "spool".into());
    enqueue(
        state,
        "receipt",
        None,
        Some(invoice_id),
        None,
        payload,
        &printer,
        Some(&format!("receipt:{invoice_id}")),
    )
    .await
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct PrintBody {
    kind: String, // receipt | kitchen_ticket
    #[serde(default)]
    order_id: Option<Uuid>,
    #[serde(default)]
    invoice_id: Option<Uuid>,
    #[serde(default)]
    ticket_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    page_size: Option<i64>,
    #[serde(default)]
    status: Option<String>,
}

async fn create_job(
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

async fn list_jobs(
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
async fn raw_job(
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

async fn mark_job(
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

// ---------------------------------------------------------------------------
// Claim endpoint (ROS-PRINT-001)
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct ClaimRequest {
    /// Maximum jobs to lease in one call (1–50).
    #[serde(default)]
    max: Option<i64>,
    /// Worker name recorded on the lease; a LAN agent normally leaves it out.
    #[serde(default)]
    worker: Option<String>,
}

/// POST /print/jobs/claim — lease spool jobs atomically.
async fn claim_jobs(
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
struct MarkBody {
    status: String,
    #[serde(default)]
    error: Option<String>,
}

/// Reprint: duplicate an existing receipt/ticket job (fresh spool entry).
async fn reprint(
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
async fn cancel_job(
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
async fn retry_job(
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

    if let Err(e) = try_send(&state, job_id, "direct-sender").await {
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

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/print/jobs", post(create_job).get(list_jobs))
        .route("/print/jobs/claim", post(claim_jobs))
        .route("/print/jobs/{id}/raw", get(raw_job))
        .route("/print/jobs/{id}/mark", post(mark_job))
        .route("/print/jobs/{id}/reprint", post(reprint))
        .route("/print/jobs/{id}/cancel", post(cancel_job))
        .route("/print/jobs/{id}/retry", post(retry_job))
}
