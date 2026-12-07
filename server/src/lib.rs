//! Restaurant OS central server — local modular monolith.
//!
//! Phases 1–3: Foundation (API core, logging), Security & Administration
//! (auth, RBAC, devices, sessions, audit), POS Core (products, categories,
//! orders, tables, payments, invoices, discounts).
//!
//! Architecture rules (see .github/skills/restaurant-os-architecture):
//! - Clients never touch the database; every read/write goes through REST/WS.
//! - Domain rules live in module services, not in API handlers.
//! - Financial operations run inside PostgreSQL transactions with
//!   duplicate-posting protection.

// `sqlx::query_as` row tuples are inherently long and a named alias per
// query would add noise without safety; both lints are style-only and are
// allowed here so CI can deny every other warning (`-D warnings`).
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

pub mod audit;
pub mod auth;
pub mod backup;
pub mod catalog;
pub mod config;
pub mod error;
pub mod events;
pub mod host;
pub mod hr;
pub mod invoices;
pub mod kds;
pub mod ledger;
pub mod money;
pub mod orders;
pub mod payments;
pub mod printing;
pub mod rbac;
pub mod reports;
pub mod response;
pub mod settings;
pub mod shifts;
pub mod state;
pub mod system;
/// Backwards-compatible path after the move into `system/`.
pub use system::install;
pub mod time;

pub use config::Config;
pub use state::AppState;

/// Backwards-compatible paths after the `reports/` re-grouping:
/// `reports_center` was the module now at `reports::center`, and `finreports`
/// the one now at `reports::financial`.
pub use reports::{center as reports_center, financial as finreports};

/// Backwards-compatible paths after the `catalog/` re-grouping.
pub use catalog::{inventory, products, purchasing, tables};

/// Server release version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Full API router (spec 6): base path `/api/v1`, standard envelope,
/// request-id propagation, central auth on protected routes, rate limiting
/// on sensitive auth endpoints.
pub fn build_router(state: AppState) -> axum::Router {
    let protected = axum::Router::new()
        .merge(rbac::router())
        .merge(catalog::products::router())
        .merge(tables::router())
        .merge(orders::router())
        .merge(payments::router())
        .merge(invoices::router())
        .merge(kds::router())
        .merge(printing::router())
        .merge(catalog::inventory::router())
        .merge(catalog::purchasing::router())
        .merge(reports::sales::router())
        .merge(reports::center::router())
        .merge(reports::financial::router())
        .merge(ledger::router())
        .merge(hr::router())
        .merge(shifts::router())
        .merge(backup::router())
        .merge(settings::router())
        .merge(system::protected_router())
        .merge(auth::protected_router())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            rbac::middleware::auth_mw,
        ));

    let public = axum::Router::new()
        .merge(auth::router())
        .merge(rbac::public_router())
        .merge(orders::device_channel::router())
        .merge(install::router())
        .merge(system::recovery::router())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::auth_rate_limit_mw,
        ));

    let open = system::open_router();

    // CORS (ROS-SEC-002): an explicit origin allowlist is mandatory in
    // production. The permissive LAN mode exists only where config loading
    // accepted it — development, where it is logged.
    let mut cors = tower_http::cors::CorsLayer::new()
        .allow_methods([
            axum::http::Method::GET,
            axum::http::Method::POST,
            axum::http::Method::PATCH,
            axum::http::Method::PUT,
            axum::http::Method::DELETE,
        ])
        .allow_headers([
            axum::http::header::AUTHORIZATION,
            axum::http::header::CONTENT_TYPE,
            axum::http::header::HeaderName::from_static("x-request-id"),
            // Device-channel identity headers (qr/kiosk — scope v1.1): the
            // browser preflight must allow them or customers see
            // "Failed to fetch" on every call.
            axum::http::HeaderName::from_static("x-device-id"),
            axum::http::HeaderName::from_static("x-device-token"),
        ]);
    if state.config.allowed_origins.is_empty() {
        tracing::warn!(
            "ROS_ALLOWED_ORIGINS is empty — allowing any origin on the LAN. Set it in production."
        );
        cors = cors.allow_origin(tower_http::cors::Any);
    } else {
        // Every entry was validated when the config was loaded, so a failed
        // parse here would be a bug, not a runtime configuration choice.
        let origins: Vec<axum::http::HeaderValue> = state
            .config
            .allowed_origins
            .iter()
            .map(|o| {
                o.parse::<axum::http::HeaderValue>()
                    .expect("origins are validated during config load")
            })
            .collect();
        cors = cors.allow_origin(origins);
    }

    axum::Router::new()
        .nest("/api/v1", protected)
        .nest("/api/v1", public)
        .nest("/api/v1", open)
        .fallback(|| async { crate::error::ApiError::NotFound("unknown API route".into()) })
        .merge(web_router(&state))
        .layer(axum::middleware::from_fn(state::request_id_mw))
        .layer(cors)
        .layer(
            tower_http::trace::TraceLayer::new_for_http().make_span_with(
                |request: &axum::http::Request<axum::body::Body>| {
                    tracing::info_span!(
                        "http_request",
                        method = %request.method(),
                        uri = %redact_query(request.uri()),
                        version = ?request.version(),
                    )
                },
            ),
        )
        .with_state(state)
}

/// Static hosting of the built web bundles (C1, `ROS_WEB_DIR`). When the
/// directory is configured, every built app found there is served under its
/// own path prefix (`/admin/`, `/pos/`, …) with `index.html` as the SPA
/// fallback, and `/` redirects to Administration — a LAN browser then needs
/// nothing but the server address. Unconfigured or missing bundles change
/// nothing: the JSON 404 fallback above stays in charge.
fn web_router(state: &AppState) -> axum::Router<AppState> {
    const APPS: [&str; 5] = ["admin", "pos", "kds", "qr", "kiosk"];
    let Some(web_dir) = state.config.web_dir.as_deref() else {
        return axum::Router::new();
    };
    let root = std::path::PathBuf::from(web_dir);
    let mut router = axum::Router::<AppState>::new();
    let mut mounted: Vec<&str> = Vec::new();
    for name in APPS {
        let dir = root.join(name);
        if !dir.is_dir() {
            continue;
        }
        let index = dir.join("index.html");
        router = router
            .route(
                &format!("/{name}"),
                axum::routing::get(move || async move {
                    axum::response::Redirect::temporary(&format!("/{name}/"))
                }),
            )
            .nest_service(
                &format!("/{name}/"),
                tower_http::services::ServeDir::new(&dir)
                    .append_index_html_on_directories(true)
                    .fallback(tower_http::services::ServeFile::new(&index)),
            );
        mounted.push(name);
    }
    if mounted.is_empty() {
        tracing::warn!(
            "ROS_WEB_DIR='{web_dir}' set but no app bundles were found inside — nothing is served"
        );
        return axum::Router::new();
    }
    tracing::info!(
        "serving static web bundles from {web_dir}: {}",
        mounted.join(", ")
    );
    if mounted.contains(&"admin") {
        router = router.route(
            "/",
            axum::routing::get(|| async { axum::response::Redirect::temporary("/admin/") }),
        );
    }
    router
}

/// Redact secret query parameters (the WebSocket access token arrives as
/// `?token=…`) so the request line never lands in the logs with a live JWT.
fn redact_query(uri: &axum::http::Uri) -> String {
    let Some(query) = uri.query() else {
        return uri.path().to_string();
    };
    let sanitized: Vec<&str> = query
        .split('&')
        .map(|pair| {
            if pair.starts_with("token=") {
                "token=[redacted]"
            } else {
                pair
            }
        })
        .collect();
    if sanitized.is_empty() {
        uri.path().to_string()
    } else {
        format!("{}?{}", uri.path(), sanitized.join("&"))
    }
}
