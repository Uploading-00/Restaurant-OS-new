//! Authentication domain service (spec 8.1, security-rbac skill).
//! Passwords and PINs are hashed with argon2id; refresh tokens are opaque
//! high-entropy values stored only as SHA-256 hashes; sessions are rotated
//! on refresh and revocable.

use argon2::password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, SaltString};
use argon2::{Argon2, PasswordVerifier};
use chrono::{Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::error::{ApiError, ApiResult};

// ---------------------------------------------------------------------------
// Hashing helpers
// ---------------------------------------------------------------------------

pub fn hash_secret(plain: &str) -> ApiResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map_err(|e| ApiError::internal(format!("argon2 hashing failed: {e}")))?;
    Ok(hash.to_string())
}

pub fn verify_secret(plain: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(plain.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    }
}

/// Hard ceiling on a session's total lifetime, however often it is rotated.
pub const ABSOLUTE_SESSION_TTL_SECS: i64 = 30 * 24 * 3600;

/// Byte-wise comparison whose running time does not depend on where the
/// inputs first differ (device-token checks must not leak a prefix).
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn sha256_hex(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hex::encode(hasher.finalize())
}

/// Opaque 256-bit refresh/device token, hex encoded.
pub fn random_token() -> String {
    // rand 0.10: byte filling is RngExt::fill on the RNG, not the slice.
    use rand::RngExt;
    let mut bytes = [0u8; 32];
    rand::rng().fill(&mut bytes);
    hex::encode(bytes)
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

pub struct IssuedSession {
    pub session_id: Uuid,
    pub refresh_token: String,
    pub expires_at: chrono::DateTime<Utc>,
}

pub async fn create_session(
    pool: &PgPool,
    config: &Config,
    user_id: Uuid,
    device_id: Option<Uuid>,
    ip: Option<String>,
    user_agent: Option<String>,
) -> ApiResult<IssuedSession> {
    let refresh_token = random_token();
    let now = Utc::now();
    let expires_at = now + Duration::seconds(config.refresh_ttl_secs);
    // Rotation may slide `expires_at`, but never past this hard ceiling.
    let absolute_expires_at = now + Duration::seconds(ABSOLUTE_SESSION_TTL_SECS);
    let session_uuid = Uuid::new_v4();

    let session_id: (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO sessions (id, user_id, device_id, refresh_token_hash, ip_address, user_agent, expires_at, absolute_expires_at, token_family_id)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $1)
        RETURNING id
        "#,
    )
    .bind(session_uuid)
    .bind(user_id)
    .bind(device_id)
    .bind(sha256_hex(&refresh_token))
    .bind(ip)
    .bind(user_agent)
    .bind(expires_at)
    .bind(absolute_expires_at)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(IssuedSession {
        session_id: session_id.0,
        refresh_token,
        expires_at,
    })
}

/// Rotate a session: the presented refresh token is invalidated and replaced
/// atomically (FOR UPDATE row lock prevents double-rotation races).
/// Unknown/revoked/expired tokens fail uniformly (no oracle).
pub async fn rotate_session(
    pool: &PgPool,
    config: &Config,
    presented_token: &str,
) -> ApiResult<IssuedSession> {
    let hash = sha256_hex(presented_token);
    let new_token = random_token();
    let now = Utc::now();

    // Refresh-token reuse detection (F-31): a token that once belonged to a
    // session but is no longer current means the token was stolen or already
    // rotated. Revoke the whole family so neither party keeps a live session.
    let stale_family: Option<(Uuid,)> = sqlx::query_as(
        r#"
        SELECT token_family_id FROM sessions
        WHERE refresh_token_hash = $1
          AND (revoked_at IS NOT NULL OR expires_at <= now() OR absolute_expires_at <= now())
        "#,
    )
    .bind(&hash)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;
    if let Some((family,)) = stale_family {
        sqlx::query(
            "UPDATE sessions SET revoked_at = now(), revoked_reason = 'refresh token reuse detected' WHERE token_family_id = $1 AND revoked_at IS NULL",
        )
        .bind(family)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
        return Err(ApiError::Unauthorized);
    }

    let row: Option<(Uuid, Uuid, chrono::DateTime<Utc>)> = sqlx::query_as(
        r#"
        UPDATE sessions s
        SET refresh_token_hash = $2, expires_at = LEAST($3, s.absolute_expires_at), last_seen_at = now()
        FROM (
            SELECT id, user_id, absolute_expires_at FROM sessions
            WHERE refresh_token_hash = $1
              AND expires_at > now()
              AND absolute_expires_at > now()
              AND revoked_at IS NULL
            FOR UPDATE
        ) locked
        WHERE s.id = locked.id
        RETURNING s.id, s.user_id, s.expires_at
        "#,
    )
    .bind(&hash)
    .bind(sha256_hex(&new_token))
    .bind(now + Duration::seconds(config.refresh_ttl_secs))
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;

    let Some((session_id, _user_id, new_expires)) = row else {
        return Err(ApiError::Unauthorized);
    };

    Ok(IssuedSession {
        session_id,
        refresh_token: new_token,
        expires_at: new_expires,
    })
}

pub async fn revoke_session(
    pool: &PgPool,
    session_id: Uuid,
    revoked_by: Option<Uuid>,
    reason: &str,
) -> ApiResult<bool> {
    let result = sqlx::query(
        r#"
        UPDATE sessions
        SET revoked_at = now(), revoked_by = $2, revoked_reason = $3
        WHERE id = $1 AND revoked_at IS NULL
        "#,
    )
    .bind(session_id)
    .bind(revoked_by)
    .bind(reason)
    .execute(pool)
    .await
    .map_err(ApiError::from)?;
    Ok(result.rows_affected() > 0)
}

pub async fn revoke_all_user_sessions(
    pool: &PgPool,
    user_id: Uuid,
    revoked_by: Option<Uuid>,
) -> ApiResult<u64> {
    let result = sqlx::query(
        r#"
        UPDATE sessions
        SET revoked_at = now(), revoked_by = $2, revoked_reason = 'revoked by administrator'
        WHERE user_id = $1 AND revoked_at IS NULL
        "#,
    )
    .bind(user_id)
    .bind(revoked_by)
    .execute(pool)
    .await
    .map_err(ApiError::from)?;
    Ok(result.rows_affected())
}

// ---------------------------------------------------------------------------
// JWT access tokens
// ---------------------------------------------------------------------------

#[derive(serde::Serialize, serde::Deserialize)]
pub struct AccessClaims {
    /// user id
    pub sub: Uuid,
    /// session id — revocation binds here
    pub sid: Uuid,
    pub iat: i64,
    pub exp: i64,
}

pub fn issue_access_token(config: &Config, user_id: Uuid, session_id: Uuid) -> ApiResult<String> {
    let now = Utc::now().timestamp();
    let claims = AccessClaims {
        sub: user_id,
        sid: session_id,
        iat: now,
        exp: now + config.access_ttl_secs,
    };
    // jsonwebtoken 12: key constructors are fallible.
    let key = jsonwebtoken::EncodingKey::from_secret(config.jwt_secret.as_bytes())
        .map_err(|e| ApiError::internal(format!("jwt key build failed: {e}")))?;
    jsonwebtoken::encode(&jsonwebtoken::Header::default(), &claims, &key)
        .map_err(|e| ApiError::internal(format!("jwt encode failed: {e}")))
}

pub fn decode_access_token(config: &Config, token: &str) -> ApiResult<AccessClaims> {
    let key = jsonwebtoken::DecodingKey::from_secret(config.jwt_secret.as_bytes())
        .map_err(|_| ApiError::Unauthorized)?;
    jsonwebtoken::decode::<AccessClaims>(token, &key, &jsonwebtoken::Validation::default())
        .map(|d| d.claims)
        .map_err(|_| ApiError::Unauthorized)
}

// ---------------------------------------------------------------------------
// Login helpers
// ---------------------------------------------------------------------------

pub struct LoginOutcome {
    pub user_id: Uuid,
    pub username: String,
    pub must_change_password: bool,
    pub locked: bool,
    pub bad_credentials: bool,
    pub inactive: bool,
}

/// Progressive lockout duration (ROS-SEC-003): the first lock after five
/// consecutive failures lasts one minute and doubles up to a 15-minute cap, so
/// a few mistyped passwords do not take an account out of service for long.
pub(crate) fn lockout_duration(failures: i32) -> Duration {
    let extra = (failures - 5).clamp(0, 4) as u32;
    Duration::seconds(60 * (1_i64 << extra)).min(Duration::minutes(15))
}

/// Verify username+password including lockout bookkeeping.
/// Lockout: after 5 consecutive failures the account is locked progressively.
pub async fn verify_password_login(
    pool: &PgPool,
    username: &str,
    password: &str,
) -> ApiResult<LoginOutcome> {
    let row: Option<(
        Uuid,
        String,
        Option<String>,
        bool,
        bool,
        Option<chrono::DateTime<Utc>>,
        i32,
        bool,
    )> = sqlx::query_as(
        r#"
            SELECT id, username, password_hash, is_active, must_change_password,
                   locked_until, failed_login_attempts, deleted_at IS NOT NULL AS deleted
            FROM users WHERE lower(username) = lower($1) AND deleted_at IS NULL
            "#,
    )
    .bind(username)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;

    let Some((user_id, uname, hash, is_active, must_change, locked_until, failed, deleted)) = row
    else {
        // Uniform failure — do not reveal whether the username exists.
        return Ok(LoginOutcome {
            user_id: Uuid::nil(),
            username: username.to_string(),
            must_change_password: false,
            locked: false,
            bad_credentials: true,
            inactive: false,
        });
    };
    let _ = deleted;

    if let Some(until) = locked_until {
        if until > Utc::now() {
            return Ok(LoginOutcome {
                user_id,
                username: uname,
                must_change_password: must_change,
                locked: true,
                bad_credentials: false,
                inactive: false,
            });
        }
        // Lock expired: clear the counter, otherwise the next single mistake
        // re-locks the account immediately (same rule as the PIN path).
        sqlx::query(
            "UPDATE users SET failed_login_attempts = 0, locked_until = NULL WHERE id = $1",
        )
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
    }

    let ok = hash
        .as_deref()
        .map(|h| verify_secret(password, h))
        .unwrap_or(false);
    if !ok {
        let failures = failed + 1;
        let lock_until = if failures >= 5 {
            Some(Utc::now() + lockout_duration(failures))
        } else {
            None
        };
        sqlx::query("UPDATE users SET failed_login_attempts = $2, locked_until = $3 WHERE id = $1")
            .bind(user_id)
            .bind(failures)
            .bind(lock_until)
            .execute(pool)
            .await
            .map_err(ApiError::from)?;
        return Ok(LoginOutcome {
            user_id,
            username: uname,
            must_change_password: must_change,
            locked: false,
            bad_credentials: true,
            inactive: false,
        });
    }

    if !is_active {
        return Ok(LoginOutcome {
            user_id,
            username: uname,
            must_change_password: must_change,
            locked: false,
            bad_credentials: false,
            inactive: true,
        });
    }

    sqlx::query(
        "UPDATE users SET failed_login_attempts = 0, locked_until = NULL, last_login_at = now() WHERE id = $1",
    )
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(LoginOutcome {
        user_id,
        username: uname,
        must_change_password: must_change,
        locked: false,
        bad_credentials: false,
        inactive: false,
    })
}

/// Verify username+PIN (POS fast-login). Same lockout rules apply.
pub async fn verify_pin_login(pool: &PgPool, username: &str, pin: &str) -> ApiResult<LoginOutcome> {
    // PIN lockout uses its own counters: knowing a username must not let
    // someone lock the password login by burning PIN attempts (F-28).
    let row: Option<(Uuid, String, Option<String>, bool, bool, Option<chrono::DateTime<Utc>>, i32)> =
        sqlx::query_as(
            r#"
            SELECT id, username, pin_hash, is_active, must_change_password, pin_locked_until, failed_pin_attempts
            FROM users WHERE lower(username) = lower($1) AND deleted_at IS NULL
            "#,
        )
        .bind(username)
        .fetch_optional(pool)
        .await
        .map_err(ApiError::from)?;

    let Some((user_id, uname, hash, is_active, must_change, locked_until, failed)) = row else {
        return Ok(LoginOutcome {
            user_id: Uuid::nil(),
            username: username.to_string(),
            must_change_password: false,
            locked: false,
            bad_credentials: true,
            inactive: false,
        });
    };

    if let Some(until) = locked_until {
        if until > Utc::now() {
            return Ok(LoginOutcome {
                user_id,
                username: uname,
                must_change_password: must_change,
                locked: true,
                bad_credentials: false,
                inactive: false,
            });
        }
        // Lock expired: clear the counter, otherwise the next single mistake
        // re-locks the account immediately.
        sqlx::query(
            "UPDATE users SET failed_pin_attempts = 0, pin_locked_until = NULL WHERE id = $1",
        )
        .bind(user_id)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
    }

    let ok = hash
        .as_deref()
        .map(|h| verify_secret(pin, h))
        .unwrap_or(false);
    if !ok {
        let failures = failed + 1;
        let lock_until = if failures >= 5 {
            Some(Utc::now() + lockout_duration(failures))
        } else {
            None
        };
        sqlx::query(
            "UPDATE users SET failed_pin_attempts = $2, pin_locked_until = $3 WHERE id = $1",
        )
        .bind(user_id)
        .bind(failures)
        .bind(lock_until)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
        return Ok(LoginOutcome {
            user_id,
            username: uname,
            must_change_password: must_change,
            locked: false,
            bad_credentials: true,
            inactive: false,
        });
    }

    if !is_active {
        return Ok(LoginOutcome {
            user_id,
            username: uname,
            must_change_password: must_change,
            locked: false,
            bad_credentials: false,
            inactive: true,
        });
    }

    sqlx::query(
        "UPDATE users SET failed_pin_attempts = 0, pin_locked_until = NULL, last_login_at = now() WHERE id = $1",
    )
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(ApiError::from)?;

    Ok(LoginOutcome {
        user_id,
        username: uname,
        must_change_password: must_change,
        locked: false,
        bad_credentials: false,
        inactive: false,
    })
}

// ---------------------------------------------------------------------------
// Bootstrap owner account (runs at startup when no users exist)
// ---------------------------------------------------------------------------

pub async fn bootstrap_owner(pool: &PgPool, config: &Config) -> ApiResult<()> {
    let (count,): (i64,) = sqlx::query_as("SELECT count(*) FROM users WHERE deleted_at IS NULL")
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;

    if count > 0 {
        return Ok(());
    }

    let password_hash = hash_secret(&config.admin_password)?;
    let (user_id,): (Uuid,) = sqlx::query_as(
        r#"
        INSERT INTO users (username, full_name, password_hash, is_active)
        VALUES ($1, 'Owner', $2, TRUE)
        RETURNING id
        "#,
    )
    .bind(&config.admin_username)
    .bind(&password_hash)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    sqlx::query(
        r#"
        INSERT INTO user_roles (user_id, role_id, granted_by)
        SELECT $1, r.id, NULL FROM roles r WHERE r.name = 'Owner'
        ON CONFLICT DO NOTHING
        "#,
    )
    .bind(user_id)
    .execute(pool)
    .await
    .map_err(ApiError::from)?;

    tracing::info!(username = %config.admin_username, "bootstrap owner account created (first start)");
    Ok(())
}

// ---------------------------------------------------------------------------
// Device gate (ADR-004): once at least one authorized device exists, logins
// must come from an authorized device presenting its device token.
// ---------------------------------------------------------------------------

/// Valid `devices.app_type` values (migration 0002).
pub const APP_TYPES: [&str; 8] = [
    "pos",
    "kds",
    "waiter",
    "admin",
    "reports",
    "customer_display",
    // Customer-facing order channels (Product Scope v1.1): order creation
    // only — payment always happens at the POS/cashier lane.
    "qr",
    "kiosk",
];

/// Outcome of the device gate: the device bound to the session, the token the
/// client must store when bootstrap issued one, and the device's app type.
pub struct DeviceAuthorization {
    pub device_id: Option<Uuid>,
    pub issued_token: Option<String>,
    pub app_type: String,
}

/// Verify the device gate. Returns the device to bind to the session plus a
/// newly issued device token when bootstrap mode created/authorized one —
/// the first client must receive its token once to reuse on future logins.
pub async fn verify_device_gate(
    pool: &PgPool,
    device_id: Option<Uuid>,
    device_token: Option<&str>,
    app_type: &str,
    device_name: &str,
) -> ApiResult<DeviceAuthorization> {
    let (authorized_count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM devices WHERE status = 'authorized'")
            .fetch_one(pool)
            .await
            .map_err(ApiError::from)?;
    let initialized: Option<chrono::DateTime<Utc>> =
        sqlx::query_scalar("SELECT install_initialized_at FROM restaurant_settings LIMIT 1")
            .fetch_optional(pool)
            .await
            .map_err(ApiError::from)?
            .flatten();

    // Bootstrap is a ONE-TIME installation step. After this flag is set,
    // having zero authorized devices means the administrator revoked them:
    // logins must be refused until an authenticated admin re-authorizes a
    // device — never auto-authorized by whoever logs in next (F-24).
    if authorized_count == 0 && initialized.is_some() {
        return Err(ApiError::Forbidden(
            "no authorized device on this installation; an administrator must re-authorize this device".into(),
        ));
    }

    // First-run bootstrap: no authorized devices and the installation has not
    // been initialized yet.
    if authorized_count == 0 {
        sqlx::query("UPDATE restaurant_settings SET install_initialized_at = now() WHERE install_initialized_at IS NULL")
            .execute(pool)
            .await
            .map_err(ApiError::from)?;
        if let Some(id) = device_id {
            // A registered-but-pending device is auto-authorized on first login
            // only while NO authorized device exists (installation first-run).
            let issued = random_token();
            let updated = sqlx::query(
                "UPDATE devices SET status = 'authorized', authorized_at = now(), device_token_hash = $2 WHERE id = $1 AND status = 'pending'",
            )
            .bind(id)
            .bind(sha256_hex(&issued))
            .execute(pool)
            .await
            .map_err(ApiError::from)?;
            if updated.rows_affected() == 0 {
                return Err(ApiError::Forbidden("device not pending".into()));
            }
            // The device keeps the kind it registered with.
            let (registered_type,): (String,) =
                sqlx::query_as("SELECT app_type FROM devices WHERE id = $1")
                    .bind(id)
                    .fetch_one(pool)
                    .await
                    .map_err(ApiError::from)?;
            return Ok(DeviceAuthorization {
                device_id: Some(id),
                issued_token: Some(issued),
                app_type: registered_type,
            });
        }
        let issued = random_token();
        let (new_id,): (Uuid,) = sqlx::query_as(
            r#"
            INSERT INTO devices (name, app_type, status, device_token_hash, authorized_at)
            VALUES ($1, $2, 'authorized', $3, now())
            RETURNING id
            "#,
        )
        .bind(format!("{device_name} (bootstrap)"))
        .bind(app_type)
        .bind(sha256_hex(&issued))
        .fetch_one(pool)
        .await
        .map_err(ApiError::from)?;
        tracing::info!(device_id = %new_id, "bootstrap device registered and authorized");
        return Ok(DeviceAuthorization {
            device_id: Some(new_id),
            issued_token: Some(issued),
            app_type: app_type.to_string(),
        });
    }

    // Strict mode: device id + token must match an authorized device.
    let Some(id) = device_id else {
        return Err(ApiError::Forbidden(
            "device authorization required: register and authorize this device first".into(),
        ));
    };
    let Some(token) = device_token else {
        return Err(ApiError::Forbidden("device token required".into()));
    };

    let row: Option<(String, String)> = sqlx::query_as(
        "SELECT device_token_hash, app_type FROM devices WHERE id = $1 AND status = 'authorized'",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
    .map_err(ApiError::from)?;

    match row {
        Some((hash, stored_type))
            if constant_time_eq(hash.as_bytes(), sha256_hex(token).as_bytes()) =>
        {
            sqlx::query("UPDATE devices SET last_seen_at = now() WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await
                .map_err(ApiError::from)?;
            Ok(DeviceAuthorization {
                device_id: Some(id),
                issued_token: None,
                app_type: stored_type,
            })
        }
        Some(_) => Err(ApiError::Forbidden("device token mismatch".into())),
        None => Err(ApiError::Forbidden("device not authorized".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::lockout_duration;

    #[test]
    fn lockout_is_progressive_and_capped() {
        assert_eq!(lockout_duration(5).num_seconds(), 60);
        assert_eq!(lockout_duration(6).num_seconds(), 120);
        assert_eq!(lockout_duration(7).num_seconds(), 240);
        assert_eq!(lockout_duration(8).num_seconds(), 480);
        // Never longer than the documented 15-minute ceiling.
        assert_eq!(lockout_duration(9).num_seconds(), 900);
        assert_eq!(lockout_duration(40).num_seconds(), 900);
    }
}
