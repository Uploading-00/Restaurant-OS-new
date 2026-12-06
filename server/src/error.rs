//! Unified API error type. Every error becomes the standard failure envelope
//! with a stable machine-readable `code` and a safe human message. Internal
//! details (SQL errors, stack traces) are logged server-side, never returned
//! to clients (spec 6.3, api-realtime skill).

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use ts_rs::TS;

use crate::response::ApiMeta;

/// Machine-readable failure detail block; `details` is a list of extra hints.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
    #[ts(type = "Array<unknown>")]
    pub details: Vec<serde_json::Value>,
}

/// Failure envelope; `success` is always `false`.
#[derive(Debug, Serialize, TS)]
#[ts(export, export_to = "../../packages/types/src/generated/")]
pub struct ApiFailure {
    #[ts(type = "false")]
    pub success: bool,
    pub error: ApiErrorBody,
    pub meta: ApiMeta,
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("{0}")]
    Validation(String),

    #[error("authentication required")]
    Unauthorized,

    #[error("permission denied: {0}")]
    Forbidden(String),

    #[error("{0}")]
    NotFound(String),

    #[error("{0}")]
    Conflict(String),

    /// Semantically invalid but well-formed request (e.g. an unbalanced
    /// journal entry). Maps to HTTP 422 so clients can tell it apart from a
    /// plain validation error and a state conflict.
    #[error("{0}")]
    Unprocessable(String),

    #[error("state conflict: {0}")]
    Stale(String),

    #[error("too many requests, retry later")]
    RateLimited,

    /// Internal failures carry details for server logs only.
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(db) = &e {
            // If the service layer has not handled a constraint violation
            // explicitly, surface it as a friendly conflict (never raw SQL).
            if db.constraint().is_some() {
                return ApiError::Conflict("operation violates a database constraint".into());
            }
        }
        tracing::error!(error = %e, "database error");
        ApiError::Internal(e.to_string())
    }
}

impl ApiError {
    /// Log-and-wrap for unexpected internal failures.
    pub fn internal(m: impl Into<String>) -> Self {
        let m = m.into();
        tracing::error!(error = %m, "internal error");
        ApiError::Internal(m)
    }

    pub fn code(&self) -> &'static str {
        match self {
            ApiError::Validation(_) => "VALIDATION_ERROR",
            ApiError::Unauthorized => "UNAUTHORIZED",
            ApiError::Forbidden(_) => "FORBIDDEN",
            ApiError::NotFound(_) => "NOT_FOUND",
            ApiError::Conflict(_) => "CONFLICT",
            ApiError::Unprocessable(_) => "UNPROCESSABLE",
            ApiError::Stale(_) => "STALE_VERSION",
            ApiError::RateLimited => "RATE_LIMITED",
            ApiError::Internal(_) => "INTERNAL_ERROR",
        }
    }

    pub fn status(&self) -> StatusCode {
        match self {
            ApiError::Validation(_) => StatusCode::BAD_REQUEST,
            ApiError::Unauthorized => StatusCode::UNAUTHORIZED,
            ApiError::Forbidden(_) => StatusCode::FORBIDDEN,
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::Unprocessable(_) => StatusCode::UNPROCESSABLE_ENTITY,
            ApiError::Stale(_) => StatusCode::CONFLICT,
            ApiError::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ApiError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    /// Safe message for the client — internal details are never exposed.
    pub fn message(&self) -> String {
        match self {
            ApiError::Validation(m)
            | ApiError::Conflict(m)
            | ApiError::Unprocessable(m)
            | ApiError::Stale(m)
            | ApiError::NotFound(m)
            | ApiError::Forbidden(m) => m.clone(),
            ApiError::Unauthorized => "authentication required".to_string(),
            ApiError::RateLimited => "too many requests, retry later".to_string(),
            ApiError::Internal(_) => "internal server error".to_string(),
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = self.status();
        // The request id lives in a task-local set by `request_id_mw`; a plain
        // `IntoResponse` has no access to request extensions, so reading it here
        // is what makes `meta.request_id` truthful on error envelopes too.
        let request_id = crate::state::current_request_id()
            .map(|id| id.to_string())
            .unwrap_or_default();
        let body = ApiFailure {
            success: false,
            error: ApiErrorBody {
                code: self.code().to_string(),
                message: self.message(),
                details: Vec::new(),
            },
            meta: ApiMeta { request_id },
        };
        (status, axum::Json(body)).into_response()
    }
}

pub type ApiResult<T> = Result<T, ApiError>;
