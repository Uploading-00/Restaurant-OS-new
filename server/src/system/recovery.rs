//! P7 — device-gate lockout recovery (DECISIONS.md P-series).
//!
//! When the setup wizard completes, the server generates a one-time recovery
//! code, shows it exactly once in the completion response, and stores only its
//! SHA-256 hash (`setup_recovery_codes`, migration 0020). An installation
//! whose last authorized device was revoked refuses every login (F-24);
//! `POST /setup/recover` is the escape hatch: possession of the code — the
//! same trust as possessing the installer — authorizes one pending device,
//! consumes the code, and issues its successor in the same transaction, so
//! recovery itself never burns out.
//!
//! The endpoint is public (the caller has no session by definition) and lives
//! in the rate-limited public router with its own tight bucket
//! (`ROS_RECOVERY_RATE_MAX`); every use is audited against the device.

use axum::extract::{ConnectInfo, State};
use axum::routing::post;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use std::net::SocketAddr;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::auth::service;
use crate::error::{ApiError, ApiResult};
use crate::response::ok;
use crate::state::{AppState, RequestId};
use crate::system::wire::RecoveryResponse;

/// 32 unambiguous symbols (Crockford base32 minus I/L/O/0/1): a code a human
/// can read aloud from a printed install card without mistaking characters.
const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";

/// Canonical code length: 10 random bytes → 16 symbols (32 divides 256, so
/// the modulo mapping is uniform) = 80 bits of entropy behind a rate limiter.
const CODE_LEN: usize = 16;

/// Generate a canonical (ungrouped, uppercase) recovery code: CODE_LEN
/// uniform symbols (256 divides into 32 exactly, so byte % 32 is unbiased).
pub fn generate_code() -> String {
    use rand::RngExt;
    let mut rng = rand::rng();
    (0..CODE_LEN)
        .map(|_| ALPHABET[(rng.random::<u8>() % 32) as usize] as char)
        .collect()
}

/// Normalize typed input: strip separators/whitespace, uppercase. The stored
/// hash is always taken over the canonical form, so copy/paste noise (dashes,
/// spaces) can never break a legitimate code.
pub fn normalize_code(raw: &str) -> String {
    raw.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// Human presentation: `XXXX-XXXX-XXXX-XXXX`.
pub fn display_code(code: &str) -> String {
    code.as_bytes()
        .chunks(4)
        .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
        .collect::<Vec<_>>()
        .join("-")
}

#[derive(Deserialize)]
struct RecoverBody {
    recovery_code: String,
    device_id: Uuid,
}

/// POST /setup/recover — consume the one-time code, authorize one pending
/// device, and return the successor code (shown once, like the first).
async fn recover(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    Json(body): Json<RecoverBody>,
) -> ApiResult<axum::response::Response> {
    // Recovery presupposes a completed installation: on a fresh database the
    // wizard owns the gate, and this endpoint must never be its shortcut.
    if !crate::system::install::owner_exists(&state).await? {
        return Err(ApiError::Conflict(
            "setup has not been completed yet; use the setup wizard".into(),
        ));
    }

    let hash = service::sha256_hex(&normalize_code(&body.recovery_code));
    let ip = addr.ip().to_string();

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;

    // Claim the code atomically: a second concurrent use of the same code
    // re-evaluates the WHERE after the first UPDATE commits and finds it
    // consumed (0 rows → refused).
    let claimed: Option<(Uuid,)> = sqlx::query_as(
        "UPDATE setup_recovery_codes
         SET consumed_at = now(), consumed_ip = $2
         WHERE code_hash = $1 AND consumed_at IS NULL
         RETURNING id",
    )
    .bind(&hash)
    .bind(&ip)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    if claimed.is_none() {
        return Err(ApiError::Unauthorized);
    }

    // Exactly one pending device, mirroring the admin authorize semantics:
    // revoked devices are re-registered, not resurrected (their token hash is
    // already cleared).
    let authorized = sqlx::query(
        "UPDATE devices
         SET status = 'authorized', authorized_at = now(), updated_at = now()
         WHERE id = $1 AND status = 'pending'",
    )
    .bind(body.device_id)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;
    if authorized.rows_affected() == 0 {
        // The failed authorization rolls the consumption back too: a typo in
        // the device id must not burn the code.
        return Err(ApiError::NotFound("pending device not found".into()));
    }

    // The successor is issued in the same transaction: there is always exactly
    // one unconsumed code, and it is only ever shown once.
    let successor = generate_code();
    sqlx::query("INSERT INTO setup_recovery_codes (code_hash) VALUES ($1)")
        .bind(service::sha256_hex(&successor))
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    // Audit inside the transaction: a failed audit row aborts the recovery.
    record(
        &mut *tx,
        request_id,
        &AuditActor {
            user_id: None,
            username: Some("recovery-code".into()),
            ip: Some(ip),
        },
        "security.device_recovered",
        "device",
        Some(body.device_id),
        json!({ "via": "recovery_code" }),
    )
    .await?;

    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "devices.connected",
        request_id,
        json!({ "device_id": body.device_id, "status": "authorized", "via": "recovery" }),
    ));
    tracing::info!(device_id = %body.device_id, "device authorized through recovery code");

    Ok(ok(
        &request_id.to_string(),
        RecoveryResponse {
            device_id: body.device_id,
            status: "authorized".to_string(),
            recovery_code: display_code(&successor),
        },
    ))
}

pub fn router() -> Router<AppState> {
    Router::new().route("/setup/recover", post(recover))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_codes_match_the_canonical_format() {
        for _ in 0..32 {
            let code = generate_code();
            assert_eq!(code.len(), CODE_LEN);
            assert!(code.chars().all(|c| ALPHABET.contains(&(c as u8))));
            // The displayed form normalizes back to the canonical one.
            assert_eq!(normalize_code(&display_code(&code)), code);
        }
    }

    #[test]
    fn normalization_ignores_separators_and_case() {
        // The alphabet itself has no I/L/O (Crockford), hence the J/K jump.
        assert_eq!(normalize_code("abcd-efgh-jklm-npqr"), "ABCDEFGHJKLMNPQR");
        assert_eq!(normalize_code(" ab cd-ef gh "), "ABCDEFGH");
        // Copy noise that is not even ASCII is stripped before hashing; hash
        // equality over the canonical form is the only gate.
        assert_eq!(normalize_code("ABCD…EFGH"), "ABCDEFGH");
    }

    #[test]
    fn display_groups_in_fours() {
        assert_eq!(display_code("ABCDEFGHIJKLMNOP"), "ABCD-EFGH-IJKL-MNOP");
    }
}
