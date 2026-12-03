//! Standard response envelope (spec 6.3):
//! `{ "success": true, "data": ..., "meta": { "request_id": "uuid" } }`

use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::{json, Value};

/// Serialize `data` into the standard success envelope with the request id.
pub fn ok<T: Serialize>(request_id: &str, data: T) -> Response {
    let body = json!({
        "success": true,
        "data": serde_json::to_value(data).unwrap_or(Value::Null),
        "meta": { "request_id": request_id }
    });
    (axum::http::StatusCode::OK, axum::Json(body)).into_response()
}

pub fn created<T: Serialize>(request_id: &str, data: T) -> Response {
    let body = json!({
        "success": true,
        "data": serde_json::to_value(data).unwrap_or(Value::Null),
        "meta": { "request_id": request_id }
    });
    (axum::http::StatusCode::CREATED, axum::Json(body)).into_response()
}

/// Paginated list payload used by list endpoints (spec 20: pagination).
#[derive(Debug, Serialize)]
pub struct Paged<T> {
    pub items: Vec<T>,
    pub page: i64,
    pub page_size: i64,
    pub total: i64,
}
