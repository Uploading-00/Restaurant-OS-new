//! Spooling: insert the job row, then attempt the direct send.

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

use super::payloads::{receipt_payload, ticket_payload};
use super::spool::try_send;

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
