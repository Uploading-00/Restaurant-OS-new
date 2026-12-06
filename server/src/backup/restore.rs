use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::audit::record;
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::{created, ok};
use crate::state::{AppState, RequestId};

use super::actor;
use super::wire::{RestoreDrillStatus, RestoreDrillVerification};

/// Replace the database name in the connection URL.
fn with_database_url(database_url: &str, database: &str) -> ApiResult<String> {
    let mut url = url::Url::parse(database_url)
        .map_err(|e| ApiError::Internal(format!("database url: {e}")))?;
    url.set_path(&format!("/{database}"));
    Ok(url.to_string())
}

/// The same URL with the password stripped: the credential travels to `psql`
/// via `PGPASSWORD`, never as part of a command-line argument (argv is
/// readable to every process on the machine).
fn passwordless_url(database_url: &str, database: &str) -> ApiResult<String> {
    let mut url = url::Url::parse(database_url)
        .map_err(|e| ApiError::Internal(format!("database url: {e}")))?;
    url.set_path(&format!("/{database}"));
    url.set_password(None).map_err(|_| {
        ApiError::Internal("cannot strip the password from a cannot-be-a-base URL".into())
    })?;
    Ok(url.to_string())
}

/// Raw body of `POST /system/backups/{id}/verify-restore`.
#[derive(Deserialize)]
pub(super) struct DrillBody {
    #[serde(default)]
    notes: Option<String>,
}

pub(super) async fn verify_restore(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(backup_id): Path<Uuid>,
    body: Option<Json<DrillBody>>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let notes = body.and_then(|Json(b)| b.notes);

    #[derive(sqlx::FromRow)]
    struct Row {
        filename: String,
        status: String,
    }
    let backup: Row = sqlx::query_as("SELECT filename, status FROM backups WHERE id = $1")
        .bind(backup_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("backup not found".into()))?;
    if backup.status != "completed" {
        return Err(ApiError::Conflict(
            "backup did not complete — nothing to verify".into(),
        ));
    }
    let dump_path = std::path::Path::new(&state.config.backup_dir).join(&backup.filename);
    if !dump_path.exists() {
        return Err(ApiError::NotFound("backup file missing on disk".into()));
    }

    // A scratch database distinguishes "the file looks fine" from "PostgreSQL
    // accepted every statement". Requires CREATEDB for the server's role.
    // The helper always drops the scratch database, success or failure.
    let scratch = format!("ros_restore_verify_{}", Utc::now().format("%Y%m%d%H%M%S"));
    let started = std::time::Instant::now();
    let StagingInspect {
        schema_version,
        users,
        tables,
        rows,
        psql_error,
    } = restore_into_scratch(
        &state.config.database_url,
        &state.config.psql_path,
        &dump_path,
        &scratch,
        false,
    )
    .await?;

    let current_schema: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

    let mut problems: Vec<String> = Vec::new();
    if let Some(err) = &psql_error {
        problems.push(format!("psql restore failed: {err}"));
    }
    if psql_error.is_none() {
        if schema_version != current_schema {
            problems.push(format!(
                "schema version {schema_version} in the dump, {current_schema} on the server"
            ));
        }
        if users < 1 {
            problems.push("restored database has no active user".into());
        }
        if tables < 10 {
            problems.push(format!("only {tables} tables restored"));
        }
    }
    let passed = problems.is_empty();
    let duration_ms = started.elapsed().as_millis() as i32;

    let drill_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO restore_drills
            (backup_id, status, target_database, schema_version, tables_checked,
             rows_checked, duration_ms, details, error, performed_by, notes)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id
        "#,
    )
    .bind(backup_id)
    .bind(if passed { "passed" } else { "failed" })
    .bind(&scratch)
    .bind(schema_version)
    .bind(tables as i32)
    .bind(rows)
    .bind(duration_ms)
    .bind(json!({ "problems": problems, "verified_schema_version": current_schema }))
    .bind(problems.first())
    .bind(auth.user_id)
    .bind(notes.as_deref())
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.restore_drill",
        "backup",
        Some(backup_id),
        json!({ "passed": passed, "drill_id": drill_id }),
    )
    .await?;

    let payload = RestoreDrillVerification {
        id: drill_id,
        backup_id,
        status: if passed {
            RestoreDrillStatus::Passed
        } else {
            RestoreDrillStatus::Failed
        },
        schema_version,
        tables_checked: tables,
        rows_checked: rows,
        duration_ms,
        problems,
        restored_into: scratch,
        note: "the scratch database was dropped after verification; the live database was never touched"
            .into(),
        restart_required: false,
    };

    if passed {
        Ok(created(&request_id.to_string(), payload))
    } else {
        // The drill itself was recorded; the outcome is a failure, not a
        // broken request. 200 keeps the recorded evidence visible to clients.
        Ok(ok(&request_id.to_string(), payload))
    }
}

// ---------------------------------------------------------------------------
// Guided live restore — stage, validate, then swap under the live name (C1)
// ---------------------------------------------------------------------------

/// What `restore_into_scratch` reports about one staged restore.
pub(super) struct StagingInspect {
    pub schema_version: i64,
    pub users: i64,
    pub tables: i64,
    pub rows: i64,
    pub psql_error: Option<String>,
}

/// Restore a dump into a scratch database with psql (argv carries no
/// password; PGPASSWORD delivers it) and inspect what actually landed.
/// `keep_scratch=false` drops the scratch database before returning (a
/// drill needs nothing else); `true` keeps it on disk for the caller to
/// swap into place (the guided live restore). Requires CREATEDB for the
/// server's role.
pub(super) async fn restore_into_scratch(
    database_url: &str,
    psql_path: &str,
    dump_path: &std::path::Path,
    scratch: &str,
    keep_scratch: bool,
) -> ApiResult<StagingInspect> {
    let admin_url = with_database_url(database_url, "postgres")?;
    let scratch_url = with_database_url(database_url, scratch)?;

    let admin = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url)
        .await
        .map_err(|e| {
            ApiError::Conflict(format!(
                "cannot open an administrative connection to create the scratch database: {e}"
            ))
        })?;

    sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
        .execute(&admin)
        .await
        .map_err(ApiError::from)?;
    sqlx::query(&format!("CREATE DATABASE {scratch}"))
        .execute(&admin)
        .await
        .map_err(|e| {
            ApiError::Conflict(format!(
                "cannot create the scratch database (does the server role have CREATEDB?): {e}"
            ))
        })?;

    let scratch_arg = passwordless_url(database_url, scratch)?;
    let mut cmd = tokio::process::Command::new(psql_path);
    cmd.arg("--no-psqlrc")
        .arg("--quiet")
        .arg("-v")
        .arg("ON_ERROR_STOP=1")
        .arg("-f")
        .arg(dump_path)
        .arg(&scratch_arg)
        .env(
            "PGPASSWORD",
            url::Url::parse(database_url)
                .ok()
                .and_then(|u| u.password().map(str::to_string))
                .unwrap_or_default(),
        )
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let output = match cmd.output().await {
        Ok(out) => out,
        Err(e) => {
            let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
                .execute(&admin)
                .await;
            return Err(ApiError::Conflict(format!(
                "psql could not be started ({psql_path}): {e}"
            )));
        }
    };

    let psql_error = if output.status.success() {
        None
    } else {
        Some(
            String::from_utf8_lossy(&output.stderr)
                .lines()
                .last()
                .unwrap_or("psql failed")
                .to_string(),
        )
    };

    // Inspect what was actually restored, then always drop the scratch DB.
    let inspect = if psql_error.is_none() {
        let verify = async {
            let pool = sqlx::postgres::PgPoolOptions::new()
                .max_connections(1)
                .connect(&scratch_url)
                .await
                .map_err(|e| e.to_string())?;
            let schema_version: i64 =
                sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
                    .fetch_one(&pool)
                    .await
                    .map_err(|e| e.to_string())?;
            let users: i64 =
                sqlx::query_scalar("SELECT count(*) FROM users WHERE deleted_at IS NULL")
                    .fetch_one(&pool)
                    .await
                    .map_err(|e| e.to_string())?;
            let tables: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM information_schema.tables WHERE table_schema = 'public'",
            )
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            let rows: i64 = sqlx::query_scalar(
                r#"
                SELECT COALESCE((SELECT count(*) FROM orders), 0)
                     + COALESCE((SELECT count(*) FROM invoices), 0)
                     + COALESCE((SELECT count(*) FROM ledger_entries), 0)
                "#,
            )
            .fetch_one(&pool)
            .await
            .map_err(|e| e.to_string())?;
            pool.close().await;
            Ok::<StagingInspect, String>(StagingInspect {
                schema_version,
                users,
                tables,
                rows,
                psql_error: None,
            })
        }
        .await;
        match verify {
            Ok(values) => values,
            Err(e) => {
                let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
                    .execute(&admin)
                    .await;
                return Err(ApiError::Internal(format!(
                    "the dump restored but could not be inspected: {e}"
                )));
            }
        }
    } else {
        StagingInspect {
            schema_version: 0,
            users: 0,
            tables: 0,
            rows: 0,
            psql_error,
        }
    };

    // A drill cleans up after itself; the guided restore keeps the scratch
    // copy so the swap can rename it under the live name.
    if !keep_scratch {
        let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
            .execute(&admin)
            .await;
    }
    admin.close().await;
    Ok(inspect)
}

/// Body of `POST /system/backups/{id}/restore` — a live restore, like an
/// invoice cancellation, needs a written reason.
#[derive(Deserialize)]
pub(super) struct RestoreBody {
    reason: String,
}

/// A scripted rename only ever touches simple, generated names.
fn valid_db_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 63
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$')
}

#[allow(clippy::too_many_arguments)]
async fn record_restore_row(
    pool: &sqlx::PgPool,
    drill_id: Uuid,
    passed: bool,
    live_db: &str,
    schema_version: i64,
    tables: i32,
    rows: i64,
    duration_ms: i32,
    details: serde_json::Value,
    error: Option<&str>,
) -> ApiResult<()> {
    sqlx::query(
        r#"
        UPDATE restore_drills
        SET status = $2, target_database = $3, schema_version = $4,
            tables_checked = $5, rows_checked = $6, duration_ms = $7,
            details = $8, error = $9
        WHERE id = $1
        "#,
    )
    .bind(drill_id)
    .bind(if passed { "passed" } else { "failed" })
    .bind(live_db)
    .bind(schema_version)
    .bind(tables)
    .bind(rows)
    .bind(duration_ms)
    .bind(details)
    .bind(error)
    .execute(pool)
    .await
    .map_err(ApiError::from)?;
    Ok(())
}

/// `POST /system/backups/{id}/restore` — the guided live restore (C1 §7.5):
/// checksum gate → mandatory safety dump → staged restore + validation →
/// atomic rename swap → recorded + audited, with "restart the server now"
/// as the operator's last step.
pub(super) async fn restore_live(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(backup_id): Path<Uuid>,
    Json(body): Json<RestoreBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.backup")?;
    let reason = body.reason.trim().to_string();
    if reason.is_empty() {
        return Err(ApiError::Unprocessable(
            "a written reason is required for a live restore".into(),
        ));
    }

    #[derive(sqlx::FromRow)]
    struct Row {
        filename: String,
        status: String,
        sha256: String,
    }
    let backup: Row = sqlx::query_as("SELECT filename, status, sha256 FROM backups WHERE id = $1")
        .bind(backup_id)
        .fetch_optional(&state.pool)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::NotFound("backup not found".into()))?;
    if backup.status != "completed" {
        return Err(ApiError::Conflict(
            "backup did not complete — nothing to restore".into(),
        ));
    }
    let dump_path = std::path::Path::new(&state.config.backup_dir).join(&backup.filename);
    if !dump_path.exists() {
        return Err(ApiError::NotFound("backup file missing on disk".into()));
    }

    // 1. Integrity gate: hash the archive and match the registry value.
    let bytes = std::fs::read(&dump_path)
        .map_err(|e| ApiError::Internal(format!("cannot read the archive: {e}")))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let digest = hex::encode(hasher.finalize());
    drop(bytes);
    if digest != backup.sha256 {
        return Err(ApiError::Conflict(
            "archive checksum mismatch — refusing to restore a corrupted file".into(),
        ));
    }

    // 2. Safety net (R10): dump the live database before anything moves.
    let safety = super::create::create_dump(
        &state.pool,
        &state.config,
        "pre_restore",
        Some(auth.user_id),
    )
    .await?;

    let live_db = url::Url::parse(&state.config.database_url)
        .map_err(|e| ApiError::Internal(format!("database url: {e}")))?
        .path()
        .trim_start_matches('/')
        .to_string();
    if !valid_db_name(&live_db) {
        return Err(ApiError::Internal(format!(
            "live database name '{live_db}' is not a simple name — refusing a scripted swap"
        )));
    }
    let ts = Utc::now().format("%Y%m%d%H%M%S");
    let staging = format!("ros_restore_staging_{ts}");
    let guard = format!("ros_pre_restore_{ts}");

    // The attempt is recorded BEFORE anything moves: a process that dies
    // mid-swap leaves an honest `failed` row with the phase it reached.
    let drill_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO restore_drills
            (backup_id, status, target_database, details, performed_by, notes)
        VALUES ($1, 'failed', $2, $3, $4, $5)
        RETURNING id
        "#,
    )
    .bind(backup_id)
    .bind(&live_db)
    .bind(json!({ "kind": "restore", "phase": "preparing", "reason": reason }))
    .bind(auth.user_id)
    .bind(Some(&reason))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let started = std::time::Instant::now();

    // 3. Stage + validate. The staging copy is kept on disk for the swap;
    //    any failure here leaves the live database untouched, and the
    //    staging copy is dropped below before returning.
    let inspect = restore_into_scratch(
        &state.config.database_url,
        &state.config.psql_path,
        &dump_path,
        &staging,
        true,
    )
    .await;

    let inspect = match inspect {
        Ok(inspect) => inspect,
        Err(e) => {
            // The staging copy may still be on disk — the helper only drops
            // it on its own success path when keep_scratch=true.
            let admin_url = with_database_url(&state.config.database_url, "postgres")?;
            if let Ok(admin) = sqlx::postgres::PgPoolOptions::new()
                .max_connections(1)
                .connect(&admin_url)
                .await
            {
                let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {staging} WITH (FORCE)"))
                    .execute(&admin)
                    .await;
                admin.close().await;
            }
            record_restore_row(
                &state.pool,
                drill_id,
                false,
                &live_db,
                0,
                0,
                0,
                started.elapsed().as_millis() as i32,
                json!({ "kind": "restore", "phase": "staging", "reason": reason }),
                Some(&e.to_string()),
            )
            .await?;
            return Err(e);
        }
    };

    let current_schema: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&state.pool)
            .await
            .map_err(ApiError::from)?;

    let mut problems: Vec<String> = Vec::new();
    if let Some(err) = &inspect.psql_error {
        problems.push(format!("psql restore failed: {err}"));
    }
    if inspect.psql_error.is_none() {
        if inspect.schema_version != current_schema {
            problems.push(format!(
                "schema version {} in the dump, {current_schema} on the server",
                inspect.schema_version
            ));
        }
        if inspect.users < 1 {
            problems.push("restored database has no active user".into());
        }
        if inspect.tables < 10 {
            problems.push(format!("only {} tables restored", inspect.tables));
        }
    }
    if !problems.is_empty() {
        let joined = problems.join("; ");
        // Validation failed: drop the staging copy, touch nothing live.
        let admin_url = with_database_url(&state.config.database_url, "postgres")?;
        if let Ok(admin) = sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect(&admin_url)
            .await
        {
            let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {staging} WITH (FORCE)"))
                .execute(&admin)
                .await;
            admin.close().await;
        }
        record_restore_row(
            &state.pool,
            drill_id,
            false,
            &live_db,
            inspect.schema_version,
            inspect.tables as i32,
            inspect.rows,
            started.elapsed().as_millis() as i32,
            json!({ "kind": "restore", "phase": "validation", "reason": reason, "problems": problems }),
            Some(&joined),
        )
        .await?;
        return Err(ApiError::Conflict(format!(
            "the archive failed validation — the live database is untouched: {joined}"
        )));
    }

    // 4. The swap: kill sessions on the two databases, rename live → guard,
    //    staging → live. On any failure the first rename is rolled back.
    let admin_url = with_database_url(&state.config.database_url, "postgres")?;
    let admin = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url)
        .await
        .map_err(|e| {
            ApiError::Conflict(format!("cannot open the administrative connection: {e}"))
        })?;

    let swap = async {
        sqlx::query("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = ANY($1) AND pid <> pg_backend_pid()")
            .bind(vec![live_db.clone(), staging.clone()])
            .execute(&admin)
            .await?;
        sqlx::query(&format!("ALTER DATABASE {live_db} RENAME TO {guard}"))
            .execute(&admin)
            .await?;
        sqlx::query(&format!("ALTER DATABASE {staging} RENAME TO {live_db}"))
            .execute(&admin)
            .await?;
        Ok::<(), sqlx::Error>(())
    }
    .await;

    if let Err(e) = swap {
        // Roll the first rename back if it landed and the second failed.
        let _ = sqlx::query(&format!("ALTER DATABASE {guard} RENAME TO {live_db}"))
            .execute(&admin)
            .await;
        let message = format!("the swap failed and was rolled back: {e}");
        record_restore_row(
            &state.pool,
            drill_id,
            false,
            &live_db,
            inspect.schema_version,
            inspect.tables as i32,
            inspect.rows,
            started.elapsed().as_millis() as i32,
            json!({ "kind": "restore", "phase": "swap", "reason": reason }),
            Some(&message),
        )
        .await?;
        return Err(ApiError::Conflict(message));
    }
    admin.close().await;

    // 5. Finalize the record INSIDE the swapped-in database: the swap carried
    //    the attempt row away with the guard copy, so the durable record of
    //    the restore must be INSERTed here (a fresh id — the old id lives on
    //    honestly in the guard database as the pre-swap trail). The server's
    //    own pool connections were terminated; sqlx re-establishes them
    //    lazily against the renamed-into-place live database.
    let duration_ms = started.elapsed().as_millis() as i32;
    let details = json!({
        "kind": "restore",
        "phase": "swapped",
        "reason": reason,
        // The swapped-in database is the backup's own snapshot — it cannot
        // contain the registry row of the very backup being restored, so
        // backup_id stays NULL and the linkage lives here in details.
        "backup_id": backup_id,
        "safety_dump_id": safety.id,
        "safety_dump_filename": safety.filename,
        "guard_database": guard,
        "schema_version": inspect.schema_version,
        "pre_swap_attempt_id": drill_id,
    });
    let final_id: Uuid = sqlx::query_scalar(
        r#"
        INSERT INTO restore_drills
            (backup_id, status, target_database, schema_version, tables_checked,
             rows_checked, duration_ms, details, performed_by, notes)
        VALUES ($1, 'passed', $2, $3, $4, $5, $6, $7, $8, $9)
        RETURNING id
        "#,
    )
    .bind(Option::<Uuid>::None)
    .bind(&live_db)
    .bind(inspect.schema_version)
    .bind(inspect.tables as i32)
    .bind(inspect.rows)
    .bind(duration_ms)
    .bind(details)
    .bind(auth.user_id)
    .bind(Some(&reason))
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    record(
        &state.pool,
        request_id,
        &actor(&auth),
        "system.restore",
        "backup",
        Some(backup_id),
        json!({
            "drill_id": final_id,
            "pre_swap_attempt_id": drill_id,
            "safety_dump_id": safety.id,
            "guard_database": guard,
        }),
    )
    .await?;

    let payload = RestoreDrillVerification {
        id: final_id,
        backup_id,
        status: RestoreDrillStatus::Passed,
        schema_version: inspect.schema_version,
        tables_checked: inspect.tables,
        rows_checked: inspect.rows,
        duration_ms,
        problems: Vec::new(),
        restored_into: live_db.clone(),
        note: format!(
            "the live database was swapped in place; the previous one is kept as '{guard}'. \
             Restart the server now, then verify with a drill."
        ),
        restart_required: true,
    };
    Ok(created(&request_id.to_string(), payload))
}
