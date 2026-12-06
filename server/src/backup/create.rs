use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::Config;
use crate::error::{ApiError, ApiResult};

fn safe_filename(base: &str) -> String {
    // Milliseconds keep two dumps in the same second from sharing one path
    // (the scheduler tick and a manual click used to collide).
    let now = chrono::Utc::now();
    format!(
        "{}-{}-{:03}",
        base,
        now.format("%Y%m%d-%H%M%S"),
        now.timestamp_subsec_millis()
    )
}

// ---------------------------------------------------------------------------
// Dump creation (shared by the manual endpoint and the scheduler)
// ---------------------------------------------------------------------------

pub struct DumpResult {
    pub id: Uuid,
    pub filename: String,
    pub size_bytes: i64,
    pub sha256: String,
    pub duration_ms: i32,
}

/// Run pg_dump into `config.backup_dir`, record the archive, and fan it out to
/// the enabled extra destinations. A failed dump is recorded with status
/// `failed` and returned as an error — never silently swallowed.
pub async fn create_dump(
    pool: &PgPool,
    config: &Config,
    kind: &str,
    created_by: Option<Uuid>,
) -> ApiResult<DumpResult> {
    std::fs::create_dir_all(&config.backup_dir)
        .map_err(|e| ApiError::Internal(format!("backup dir: {e}")))?;

    let url = url::Url::parse(&config.database_url)
        .map_err(|e| ApiError::Internal(format!("database url: {e}")))?;
    let host = url.host_str().unwrap_or("localhost").to_string();
    let port = url.port().unwrap_or(5432);
    let dbname = url.path().trim_start_matches('/').to_string();
    let username = url.username().to_string();
    let password = url.password().unwrap_or("").to_string();

    let filename = safe_filename("restaurant-os-backup");
    let path = std::path::Path::new(&config.backup_dir).join(&filename);

    let started = std::time::Instant::now();
    let mut cmd = tokio::process::Command::new(&config.pg_dump_path);
    cmd.arg("--host")
        .arg(&host)
        .arg("--port")
        .arg(port.to_string())
        .arg("--username")
        .arg(&username)
        .arg("--format=plain")
        .arg("--no-owner")
        .arg("--file")
        .arg(&path)
        .arg(&dbname)
        .env("PGPASSWORD", &password)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());

    let output = cmd
        .output()
        .await
        .map_err(|e| ApiError::Internal(format!("pg_dump spawn: {e}")))?;
    let duration_ms = started.elapsed().as_millis() as i32;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr)
            .lines()
            .last()
            .unwrap_or("pg_dump failed")
            .to_string();
        sqlx::query(
            "INSERT INTO backups (filename, size_bytes, sha256, kind, status, error, duration_ms, created_by) VALUES ($1, 0, '', $2, 'failed', $3, $4, $5)",
        )
        .bind(&filename)
        .bind(kind)
        .bind(&err)
        .bind(duration_ms)
        .bind(created_by)
        .execute(pool)
        .await
        .map_err(ApiError::from)?;
        tracing::error!(filename = %filename, error = %err, "backup failed");
        return Err(ApiError::Internal(format!("backup failed: {err}")));
    }

    let bytes =
        std::fs::read(&path).map_err(|e| ApiError::Internal(format!("backup read: {e}")))?;
    let size = bytes.len() as i64;
    let sha = hex::encode(Sha256::digest(&bytes));

    let id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO backups (filename, size_bytes, sha256, kind, status, duration_ms, created_by)
        VALUES ($1, $2, $3, $4, 'completed', $5, $6) RETURNING id
        "#,
    )
    .bind(&filename)
    .bind(size)
    .bind(&sha)
    .bind(kind)
    .bind(duration_ms)
    .bind(created_by)
    .fetch_one(pool)
    .await
    .map_err(ApiError::from)?;

    copy_to_destinations(pool, config, id, &filename, &sha).await;

    Ok(DumpResult {
        id,
        filename,
        size_bytes: size,
        sha256: sha,
        duration_ms,
    })
}

/// Copy a completed archive to every enabled destination. Failures are
/// recorded per destination and logged; they never invalidate the primary
/// backup, which already succeeded.
async fn copy_to_destinations(
    pool: &PgPool,
    config: &Config,
    backup_id: Uuid,
    filename: &str,
    sha: &str,
) {
    let dests: Vec<(Uuid, String, String)> =
        match sqlx::query_as("SELECT id, label, path FROM backup_destinations WHERE enabled")
            .fetch_all(pool)
            .await
        {
            Ok(rows) => rows,
            Err(e) => {
                tracing::warn!(error = %e, "could not load backup destinations");
                return;
            }
        };

    let source = std::path::Path::new(&config.backup_dir).join(filename);
    for (id, label, dest_path) in dests {
        let target_dir = std::path::Path::new(&dest_path);
        // P9: with a passphrase configured, the destination copy is an age
        // file (`<filename>.age`); the primary copy stays plaintext so the
        // drill and the guided restore keep working unchanged. The sha256
        // recorded per copy is of the bytes that actually traveled.
        let target_name = if config.backup_copy_passphrase.is_some() {
            format!("{filename}.age")
        } else {
            filename.to_string()
        };
        let target = target_dir.join(&target_name);
        let result = async {
            tokio::fs::create_dir_all(target_dir)
                .await
                .map_err(|e| e.to_string())?;
            let copied = match &config.backup_copy_passphrase {
                Some(passphrase) => {
                    let plain = tokio::fs::read(&source).await.map_err(|e| e.to_string())?;
                    let encryptor = age::Encryptor::with_user_passphrase(
                        secrecy::SecretString::from(passphrase.clone()),
                    );
                    let mut writer = encryptor
                        .wrap_output(std::fs::File::create(&target).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                    std::io::Write::write_all(&mut writer, &plain).map_err(|e| e.to_string())?;
                    writer
                        .finish()
                        .map_err(|e| e.to_string())?
                        .sync_all()
                        .map_err(|e| e.to_string())?;
                    tokio::fs::read(&target).await.map_err(|e| e.to_string())?
                }
                None => {
                    tokio::fs::copy(&source, &target)
                        .await
                        .map_err(|e| e.to_string())?;
                    tokio::fs::read(&target).await.map_err(|e| e.to_string())?
                }
            };
            let copied_sha = hex::encode(Sha256::digest(&copied));
            if config.backup_copy_passphrase.is_none() && copied_sha != sha {
                return Err(format!("checksum mismatch after copy to {label}"));
            }
            Ok::<String, String>(copied_sha)
        }
        .await;

        match result {
            Ok(copied_sha) => {
                let _ = sqlx::query(
                    r#"
                    INSERT INTO backup_copies (backup_id, destination_id, status, sha256)
                    VALUES ($1, $2, 'copied', $3)
                    ON CONFLICT (backup_id, destination_id)
                    DO UPDATE SET status = 'copied', sha256 = EXCLUDED.sha256, error = NULL, copied_at = now()
                    "#,
                )
                .bind(backup_id)
                .bind(id)
                .bind(copied_sha)
                .execute(pool)
                .await;
                let _ = sqlx::query("UPDATE backup_destinations SET last_copy_at = now(), last_error = NULL WHERE id = $1")
                    .bind(id)
                    .execute(pool)
                    .await;
            }
            Err(err) => {
                tracing::warn!(destination = %label, error = %err, "backup copy failed");
                let _ = sqlx::query(
                    r#"
                    INSERT INTO backup_copies (backup_id, destination_id, status, error)
                    VALUES ($1, $2, 'failed', $3)
                    ON CONFLICT (backup_id, destination_id)
                    DO UPDATE SET status = 'failed', error = EXCLUDED.error, copied_at = now()
                    "#,
                )
                .bind(backup_id)
                .bind(id)
                .bind(&err)
                .execute(pool)
                .await;
                let _ = sqlx::query("UPDATE backup_destinations SET last_error = $2 WHERE id = $1")
                    .bind(id)
                    .bind(&err)
                    .execute(pool)
                    .await;
            }
        }
    }
}
