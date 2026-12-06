//! Standard response envelope (spec 6.3):
//! `{ "success": true, "data": ..., "meta": { "request_id": "uuid" } }`
//!
//! These structs are the single source of truth for the wire shape: the server
//! serializes them directly and `cargo test export_bindings` writes the matching
//! TypeScript into `packages/types/src/generated/` (ts-rs). Never hand-edit the
//! generated files — CI fails when they drift from the Rust types.

use axum::response::{IntoResponse, Response};
use serde::Serialize;
use ts_rs::TS;

/// `meta` block carried by every response.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ApiMeta {
    pub request_id: String,
}

/// Success envelope; `success` is always `true`.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ApiSuccess<T> {
    #[ts(type = "true")]
    pub success: bool,
    pub data: T,
    pub meta: ApiMeta,
}

/// Serialize `data` into the standard success envelope with the request id.
pub fn ok<T: Serialize>(request_id: &str, data: T) -> Response {
    let body = ApiSuccess {
        success: true,
        data,
        meta: ApiMeta {
            request_id: request_id.to_string(),
        },
    };
    (axum::http::StatusCode::OK, axum::Json(body)).into_response()
}

pub fn created<T: Serialize>(request_id: &str, data: T) -> Response {
    let body = ApiSuccess {
        success: true,
        data,
        meta: ApiMeta {
            request_id: request_id.to_string(),
        },
    };
    (axum::http::StatusCode::CREATED, axum::Json(body)).into_response()
}

/// Paginated list payload used by list endpoints (spec 20: pagination).
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct Paged<T> {
    pub items: Vec<T>,
    // JSON numbers, not TS `bigint`: these counts stay far below 2^53.
    #[ts(type = "number")]
    pub page: i64,
    #[ts(type = "number")]
    pub page_size: i64,
    #[ts(type = "number")]
    pub total: i64,
}
