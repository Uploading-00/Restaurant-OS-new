//! Restaurant OS central server entrypoint.
//!
//! Startup sequence: load config → tracing → connect PostgreSQL → run
//! embedded migrations → verify schema version → bootstrap owner account →
//! serve REST + WebSocket on the LAN.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use tracing_subscriber::prelude::*; // Layered::with for registry().with(layer)
use tracing_subscriber::EnvFilter;

use ros_server::{auth, config::Config, events::EventHub, state::AppState};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let started_at = Instant::now();
    // A bad configuration is reported as the readable Arabic list the loader
    // produced; `?` would print it through Debug and escape the Arabic text.
    let config = match Config::from_env() {
        Ok(config) => config,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    };

    // Structured logging (spec 14.2: system/application logs here; audit &
    // security events go to the audit_logs table). ROS_LOG_DIR adds a
    // daily-rotated file alongside the console — the installer sets it so
    // operators can read yesterday's lines without a terminal. The guard
    // stays alive for the whole run and flushes on shutdown.
    let log_filter =
        EnvFilter::try_new(&config.log_level).unwrap_or_else(|_| EnvFilter::new("info"));
    let _log_guard = match config.log_dir.as_deref() {
        Some(dir) => {
            let (file_writer, guard) = tracing_appender::non_blocking(
                tracing_appender::rolling::daily(dir, "ros-server.log"),
            );
            // Console AND rotated file, sharing one EnvFilter layer placed
            // outermost so it filters both sinks.
            tracing_subscriber::registry()
                .with(
                    tracing_subscriber::fmt::layer()
                        .with_target(false)
                        .compact(),
                )
                .with(
                    tracing_subscriber::fmt::layer()
                        .with_writer(file_writer)
                        .with_ansi(false),
                )
                .with(log_filter)
                .init();
            Some(guard)
        }
        None => {
            tracing_subscriber::fmt()
                .with_env_filter(log_filter)
                .with_target(false)
                .compact()
                .init();
            None
        }
    };

    // Config-time notices were collected before the subscriber existed —
    // logging them any earlier meant they never reached the console.
    for warning in &config.warnings {
        tracing::warn!("{warning}");
    }

    tracing::info!(
        "Restaurant OS server v{} starting ({:?} mode)",
        ros_server::VERSION,
        config.environment
    );

    let bind_addr: SocketAddr = config
        .bind_addr
        .parse()
        .map_err(|e| format!("invalid ROS_BIND_ADDR {}: {e}", config.bind_addr))?;

    // PostgreSQL (connection pooling, spec 20).
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(20)
        .min_connections(2)
        .acquire_timeout(std::time::Duration::from_secs(10))
        .connect(&config.database_url)
        .await?;

    // Migrations (spec 5.3: schema changes only through migrations).
    static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
    MIGRATOR.run(&pool).await?;
    let (schema_version,): (i64,) =
        sqlx::query_as("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await?;
    let expected_version = MIGRATOR
        .migrations
        .iter()
        .map(|m| m.version)
        .max()
        .unwrap_or(0);
    tracing::info!(
        schema_version,
        expected_version,
        "database migrations applied"
    );

    // Schema version gate at startup (spec 5.3): every migration this binary
    // knows about must be applied, not just the Phase-3 baseline.
    if schema_version < expected_version {
        return Err(format!(
            "database schema {schema_version} is older than the server expects ({expected_version}); run migrations first"
        )
        .into());
    }

    // Bootstrap owner account on first start. With ROS_SETUP_WIZARD=true the
    // owner is created by a human through /setup instead, so no default
    // password ever ships with a packaged installation.
    if config.setup_wizard {
        let (users,): (i64,) =
            sqlx::query_as("SELECT count(*) FROM users WHERE deleted_at IS NULL")
                .fetch_one(&pool)
                .await?;
        if users == 0 {
            tracing::warn!("setup wizard is enabled and no owner exists yet — open /api/v1/setup to finish the installation");
        }
    } else if config.admin_password.is_empty() {
        // Defensive: config already refuses this combination.
        return Err("no bootstrap password and the setup wizard is disabled".into());
    } else {
        auth::service::bootstrap_owner(&pool, &config).await?;
    }

    // Captured before the config moves into the shared state below.
    let tls_material = config.tls_cert.clone().zip(config.tls_key.clone());

    let state = AppState {
        pool,
        hub: EventHub::new(),
        config: Arc::new(config),
        started_at,
        version: ros_server::VERSION,
        auth_rate: std::sync::Arc::default(),
    };

    // Phase 9: in-process scheduled backups + retention (still one deployable).
    tokio::spawn(ros_server::backup::scheduler_loop(state.clone()));
    tracing::info!("backup scheduler started (interval is configured in the database)");

    // Keep the sessions table bounded (expired/revoked rows past the audit
    // window are deleted every 6 hours; recent rows stay for auditing).
    tokio::spawn(ros_server::system::session_prune_loop(state.clone()));
    tracing::info!("session prune loop started");

    let app = ros_server::build_router(state);

    match tls_material {
        Some((cert, key)) => {
            // Native TLS: HTTPS for REST and WSS for the event stream, so the
            // whole LAN conversation is encrypted without a proxy (D-20).
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(&cert, &key)
                .await
                .map_err(|e| {
                    format!(
                        "could not load TLS material (ROS_TLS_CERT={cert}, ROS_TLS_KEY={key}): {e}"
                    )
                })?;
            tracing::info!(
                %bind_addr, cert = %cert,
                "listening with TLS — HTTPS /api/v1 and WSS /api/v1/ws"
            );
            let handle = axum_server::Handle::new();
            let shutdown_handle = handle.clone();
            tokio::spawn(async move {
                shutdown_signal().await;
                shutdown_handle.graceful_shutdown(Some(std::time::Duration::from_secs(10)));
            });
            axum_server::bind_rustls(bind_addr, tls)
                .handle(handle)
                .serve(app.into_make_service_with_connect_info::<SocketAddr>())
                .await?;
        }
        None => {
            let listener = tokio::net::TcpListener::bind(bind_addr).await?;
            tracing::info!(%bind_addr, "listening on LAN — REST /api/v1 and WebSocket /api/v1/ws");
            axum::serve(
                listener,
                app.into_make_service_with_connect_info::<SocketAddr>(),
            )
            .with_graceful_shutdown(shutdown_signal())
            .await?;
        }
    }

    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(e) => {
                tracing::warn!(error = %e, "could not install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {}
        _ = terminate => {}
    }
    tracing::info!("shutdown signal received");
}
