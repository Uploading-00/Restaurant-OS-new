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

/// One construction point for list-endpoint paging (spec 20): page ≥ 1 and
/// page_size clamped to the endpoint's own ceiling. The default and ceiling
/// stay explicit arguments on purpose — each endpoint keeps its published
/// policy (50→100 for the wide lists, 25→100 for the journals and spools,
/// 100→200 for the catalog) and the call sites stay diff-able.
///
/// Returns `(page, page_size)` so callers keep their existing variable names;
/// the SQL offset comes from [`page_offset`] instead of hand-rolled arithmetic
/// at every `.bind(...)` site.
pub fn resolve_page(
    page: Option<i64>,
    page_size: Option<i64>,
    default_size: i64,
    max_size: i64,
) -> (i64, i64) {
    (
        page.unwrap_or(1).max(1),
        page_size.unwrap_or(default_size).clamp(1, max_size),
    )
}

/// The SQL `OFFSET` for a 1-based page. Pure and clamped, so a caller that
/// resolved through [`resolve_page`] can never produce a negative offset.
pub fn page_offset(page: i64, page_size: i64) -> i64 {
    (page.max(1) - 1) * page_size
}

#[cfg(test)]
mod paging_tests {
    use super::*;

    #[test]
    fn resolve_applies_each_endpoint_policy_exactly() {
        // Wide lists: default 50, ceiling 100.
        assert_eq!(resolve_page(None, None, 50, 100), (1, 50));
        // Journals/spools: default 25, ceiling 100.
        assert_eq!(resolve_page(None, None, 25, 100), (1, 25));
        // Catalog: default 100, ceiling 200.
        assert_eq!(resolve_page(None, None, 100, 200), (1, 100));
        // Explicit values pass through while inside the policy.
        assert_eq!(resolve_page(Some(3), Some(7), 50, 100), (3, 7));
    }

    #[test]
    fn resolve_clamps_hostile_input_like_the_old_hand_rolled_lines() {
        // page floors at 1; page_size clamps into [1, max] from both sides.
        assert_eq!(resolve_page(Some(0), Some(0), 50, 100), (1, 1));
        assert_eq!(resolve_page(Some(-5), Some(-9), 25, 100), (1, 1));
        assert_eq!(resolve_page(Some(1), Some(10_000), 50, 100), (1, 100));
        assert_eq!(resolve_page(Some(1), Some(10_000), 100, 200), (1, 200));
    }

    #[test]
    fn offset_is_zero_on_the_first_page_and_advances_by_page_size() {
        assert_eq!(page_offset(1, 50), 0);
        assert_eq!(page_offset(3, 25), 50);
        // Defensive even for a hostile page: never negative.
        assert_eq!(page_offset(0, 50), 0);
    }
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
