use axum::extract::{Path, State};
use axum::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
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
    let scratch = format!("ros_restore_verify_{}", Utc::now().format("%Y%m%d%H%M%S"));
    let admin_url = with_database_url(&state.config.database_url, "postgres")?;
    let scratch_url = with_database_url(&state.config.database_url, &scratch)?;

    let admin = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url)
        .await
        .map_err(|e| {
            ApiError::Conflict(format!(
                "cannot open an administrative connection to create the scratch database: {e}"
            ))
        })?;

    let started = std::time::Instant::now();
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

    // Restore with psql, exactly as an operator would — but the connection
    // string on argv carries no password; PGPASSWORD delivers it.
    let scratch_arg = passwordless_url(&state.config.database_url, &scratch)?;
    let mut cmd = tokio::process::Command::new(&state.config.psql_path);
    cmd.arg("--no-psqlrc")
        .arg("--quiet")
        .arg("-v")
        .arg("ON_ERROR_STOP=1")
        .arg("-f")
        .arg(&dump_path)
        .arg(&scratch_arg)
        .env(
            "PGPASSWORD",
            url::Url::parse(&state.config.database_url)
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
                "psql could not be started ({}): {e}",
                state.config.psql_path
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
    let (schema_version, users, tables, rows) = if psql_error.is_none() {
        let verify = async {
            let pool = sqlx::postgres::PgPoolOptions::new()
                .max_connections(1)
                .connect(&scratch_url)
                .await
                .map_err(|e| e.to_string())?;
            let schema: i64 =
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
            Ok::<(i64, i64, i64, i64), String>((schema, users, tables, rows))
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
        (0, 0, 0, 0)
    };

    let _ = sqlx::query(&format!("DROP DATABASE IF EXISTS {scratch} WITH (FORCE)"))
        .execute(&admin)
        .await;
    admin.close().await;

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
    };

    if passed {
        Ok(created(&request_id.to_string(), payload))
    } else {
        // The drill itself was recorded; the outcome is a failure, not a
        // broken request. 200 keeps the recorded evidence visible to clients.
        Ok(ok(&request_id.to_string(), payload))
    }
}
