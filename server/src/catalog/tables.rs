//! Dining tables & sections (Phase 3). Table status transitions are
//! server-controlled and recorded in table_status_history (order-workflows
//! skill: auditable state changes).

use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::audit::{record, AuditActor};
use crate::error::{ApiError, ApiResult};
use crate::rbac::middleware::AuthContext;
use crate::response::ok;
use crate::state::{AppState, RequestId};

// ---------------------------------------------------------------------------
// Sections
// ---------------------------------------------------------------------------

async fn list_sections(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let rows: Vec<(Uuid, String, i32, bool)> = sqlx::query_as(
        "SELECT id, name, sort_order, is_active FROM table_sections ORDER BY sort_order, name",
    )
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, name, sort_order, is_active)| json!({ "id": id, "name": name, "sort_order": sort_order, "is_active": is_active }))
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

#[derive(Deserialize)]
struct CreateSectionBody {
    name: String,
    #[serde(default)]
    sort_order: i32,
}

async fn create_section(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateSectionBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.configuration")?;
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO table_sections (name, sort_order) VALUES ($1, $2) RETURNING id",
    )
    .bind(body.name.trim())
    .bind(body.sort_order)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;
    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "table_section.created",
        "table_section",
        Some(id),
        json!({ "name": body.name }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id }),
    ))
}

// ---------------------------------------------------------------------------
// Tables
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow, serde::Serialize)]
pub struct TableRow {
    pub id: Uuid,
    pub section_id: Option<Uuid>,
    pub name: String,
    pub seats: i32,
    pub status: String,
    pub current_order_id: Option<Uuid>,
}

#[derive(Deserialize)]
struct TableQuery {
    #[serde(default)]
    section_id: Option<Uuid>,
}

async fn list_tables(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Query(q): Query<TableQuery>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let rows: Vec<TableRow> = sqlx::query_as(
        r#"
        SELECT id, section_id, name, seats, status, current_order_id
        FROM dining_tables
        WHERE ($1::UUID IS NULL OR section_id = $1)
        ORDER BY name
        "#,
    )
    .bind(q.section_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;
    Ok(ok(&request_id.to_string(), json!({ "items": rows })))
}

#[derive(Deserialize)]
struct CreateTableBody {
    name: String,
    seats: i32,
    #[serde(default)]
    section_id: Option<Uuid>,
}

async fn create_table(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Json(body): Json<CreateTableBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.configuration")?;
    if body.seats <= 0 {
        return Err(ApiError::Validation("seats must be positive".into()));
    }
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO dining_tables (name, seats, section_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(body.name.trim())
    .bind(body.seats)
    .bind(body.section_id)
    .fetch_one(&state.pool)
    .await
    .map_err(ApiError::from)?;

    sqlx::query("INSERT INTO table_status_history (table_id, from_status, to_status, changed_by) VALUES ($1, NULL, 'available', $2)")
        .bind(id)
        .bind(auth.user_id)
        .execute(&state.pool)
        .await
        .map_err(ApiError::from)?;

    let actor = AuditActor {
        user_id: Some(auth.user_id),
        username: Some(auth.username.clone()),
        ip: None,
    };
    record(
        &state.pool,
        request_id,
        &actor,
        "table.created",
        "table",
        Some(id),
        json!({ "name": body.name }),
    )
    .await?;
    Ok(crate::response::created(
        &request_id.to_string(),
        json!({ "id": id }),
    ))
}

#[derive(Deserialize)]
struct UpdateTableBody {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    seats: Option<i32>,
    #[serde(default)]
    section_id: Option<Option<Uuid>>,
}

async fn update_table(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(table_id): Path<Uuid>,
    Json(body): Json<UpdateTableBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("system.configuration")?;
    if let Some(seats) = body.seats {
        if seats <= 0 {
            return Err(ApiError::Validation("seats must be positive".into()));
        }
    }
    let result = sqlx::query(
        r#"
        UPDATE dining_tables SET
            name = COALESCE($2, name),
            seats = COALESCE($3, seats),
            section_id = COALESCE($4, section_id),
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(table_id)
    .bind(body.name.as_deref().map(str::trim))
    .bind(body.seats)
    .bind(body.section_id.flatten())
    .execute(&state.pool)
    .await
    .map_err(ApiError::from)?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("table not found".into()));
    }
    Ok(ok(&request_id.to_string(), json!({ "updated": true })))
}

#[derive(Deserialize)]
struct ChangeTableStatusBody {
    /// available | reserved | out_of_service (occupied is controlled by orders)
    status: String,
    #[serde(default)]
    reason: Option<String>,
}

async fn change_table_status(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(table_id): Path<Uuid>,
    Json(body): Json<ChangeTableStatusBody>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.edit")?;
    if !["available", "reserved", "out_of_service"].contains(&body.status.as_str()) {
        return Err(ApiError::Validation(
            "status must be available|reserved|out_of_service".into(),
        ));
    }

    let mut tx = state.pool.begin().await.map_err(ApiError::from)?;
    let current: Option<(String, Option<Uuid>)> = sqlx::query_as(
        "SELECT status, current_order_id FROM dining_tables WHERE id = $1 FOR UPDATE",
    )
    .bind(table_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    let Some((from, current_order)) = current else {
        return Err(ApiError::NotFound("table not found".into()));
    };
    if from == "occupied" {
        return Err(ApiError::Conflict(
            "table is occupied; move or close its order instead".into(),
        ));
    }
    if current_order.is_some() {
        return Err(ApiError::Conflict(
            "table still references an open order".into(),
        ));
    }

    sqlx::query("UPDATE dining_tables SET status = $2, updated_at = now() WHERE id = $1")
        .bind(table_id)
        .bind(&body.status)
        .execute(&mut *tx)
        .await
        .map_err(ApiError::from)?;

    sqlx::query(
        "INSERT INTO table_status_history (table_id, from_status, to_status, changed_by, reason) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(table_id)
    .bind(&from)
    .bind(&body.status)
    .bind(auth.user_id)
    .bind(&body.reason)
    .execute(&mut *tx)
    .await
    .map_err(ApiError::from)?;

    tx.commit().await.map_err(ApiError::from)?;

    state.hub.publish(crate::events::Event::new(
        "tables.status.changed",
        request_id,
        json!({ "table_id": table_id, "from": from, "to": body.status }),
    ));

    Ok(ok(&request_id.to_string(), json!({ "changed": true })))
}

async fn table_history(
    State(state): State<AppState>,
    RequestId(request_id): RequestId,
    auth: AuthContext,
    Path(table_id): Path<Uuid>,
) -> ApiResult<axum::response::Response> {
    auth.require("orders.view")?;
    let rows: Vec<(
        Uuid,
        Option<String>,
        String,
        Option<Uuid>,
        Option<String>,
        chrono::DateTime<chrono::Utc>,
    )> = sqlx::query_as(
        r#"
            SELECT id, from_status, to_status, order_id, reason, changed_at
            FROM table_status_history WHERE table_id = $1
            ORDER BY changed_at DESC LIMIT 200
            "#,
    )
    .bind(table_id)
    .fetch_all(&state.pool)
    .await
    .map_err(ApiError::from)?;

    let items: Vec<serde_json::Value> = rows
        .into_iter()
        .map(|(id, from, to, order_id, reason, changed_at)| {
            json!({ "id": id, "from_status": from, "to_status": to, "order_id": order_id,
                    "reason": reason, "changed_at": changed_at })
        })
        .collect();
    Ok(ok(&request_id.to_string(), json!({ "items": items })))
}

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/table-sections", get(list_sections).post(create_section))
        .route("/tables", get(list_tables).post(create_table))
        .route("/tables/{id}", axum::routing::patch(update_table))
        .route("/tables/{id}/status", post(change_table_status))
        .route("/tables/{id}/history", get(table_history))
}
