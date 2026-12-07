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

#[cfg(all(windows, feature = "winsvc"))]
mod winsvc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // C4: when the Windows service control manager launches us, this never
    // returns — the dispatcher runs the whole server under SCM control. From
    // a console (StartServiceCtrlDispatcher fails to connect) we fall
    // through to the normal interactive startup.
    #[cfg(all(windows, feature = "winsvc"))]
    winsvc::try_service_dispatch();

    run_server(shutdown_signal()).await
}

/// Everything the server does, parameterized by where the stop signal comes
/// from: Ctrl-C/SIGTERM in console mode, the SCM stop control as a service.
async fn run_server(
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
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
    // The embedded-PG path (C4) repoints database_url — it exists only in
    // feature builds, so plain builds keep the binding immutable.
    #[cfg(feature = "embedded-pg")]
    let mut config = config;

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

    // C4 (P1): `ROS_EMBEDDED_PG=true` provisions and runs a bundled
    // PostgreSQL 17 for the All-in-One deployment. Only compiled into builds
    // with `--features embedded-pg`; the flag is ignored elsewhere. The
    // connection URL keeps its credentials and database name but is pointed
    // at the embedded instance (loopback, OS-assigned port).
    #[cfg(feature = "embedded-pg")]
    let mut embedded_pg: Option<postgresql_embedded::PostgreSQL> = None;
    #[cfg(feature = "embedded-pg")]
    if config.embedded_pg {
        let settings = postgresql_embedded::Settings {
            version: postgresql_embedded::VersionReq::parse("=17")
                .map_err(|e| format!("embedded PostgreSQL version: {e}"))?,
            data_dir: std::path::PathBuf::from(
                config
                    .embedded_pg_data_dir
                    .clone()
                    .unwrap_or_else(|| "./ros-embedded-pg/data".to_string()),
            ),
            // The default 5-second command timeout kills initdb on anything
            // but the fastest disk — first initialization is minutes of work.
            timeout: None,
            ..postgresql_embedded::Settings::default()
        };
        // The crate initializes the superuser as its fixed bootstrap name
        // (settings.username is what initdb writes), so the embedded mode
        // always connects as that superuser: the URL's user is overridden.
        // The password must survive restarts (initdb only runs once), so it
        // is persisted in a sibling of the data directory: first run takes
        // the URL's password when given (or generates one — never logged),
        // every later run reads the file back.
        let url = url::Url::parse(&config.database_url)
            .map_err(|e| format!("invalid ROS_DATABASE_URL for embedded mode: {e}"))?;
        let mut settings = settings;
        let password_file = settings.data_dir.with_file_name("superuser-password");
        settings.password = match std::fs::read_to_string(&password_file) {
            Ok(stored) => stored.trim().to_string(),
            Err(_) => {
                let generated = url
                    .password()
                    .map(str::to_string)
                    .unwrap_or_else(ros_server::auth::service::random_token);
                if let Some(parent) = password_file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                std::fs::write(&password_file, &generated)
                    .map_err(|e| format!("cannot persist the embedded superuser password: {e}"))?;
                generated
            }
        };
        let database_name = url.path().trim_start_matches('/').to_string();
        let database_name = if database_name.is_empty() {
            postgresql_embedded::BOOTSTRAP_DATABASE.to_string()
        } else {
            database_name
        };

        let mut pg = postgresql_embedded::PostgreSQL::new(settings);
        pg.setup()
            .await
            .map_err(|e| format!("embedded PostgreSQL setup (download/initdb): {e}"))?;
        pg.start()
            .await
            .map_err(|e| format!("embedded PostgreSQL start: {e}"))?;
        // A fresh embedded cluster only has the bootstrap database — create
        // the one the URL names so migrations can run on it.
        if !pg
            .database_exists(&database_name)
            .await
            .map_err(|e| format!("embedded PostgreSQL probe: {e}"))?
        {
            pg.create_database(&database_name)
                .await
                .map_err(|e| format!("embedded PostgreSQL create database: {e}"))?;
        }
        let port = pg.settings().port;
        let mut new_url = url;
        let _ = new_url.set_username(&pg.settings().username);
        let _ = new_url.set_password(Some(&pg.settings().password));
        let _ = new_url.set_host(Some("127.0.0.1"));
        let _ = new_url.set_port(Some(port));
        config.database_url = new_url.to_string();
        tracing::info!(
            port,
            data = %config.embedded_pg_data_dir.as_deref().unwrap_or("./ros-embedded-pg/data"),
            "embedded PostgreSQL 17 ready"
        );
        embedded_pg = Some(pg);
    }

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

    // C2: advertise `_ros._tcp` on the LAN so stations never need a typed IP
    // (the loop logs its own disabled/unavailable/active outcome).
    tokio::spawn(ros_server::system::discovery::announce_loop(state.clone()));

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
                shutdown.await;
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
            .with_graceful_shutdown(shutdown)
            .await?;
        }
    }

    // Stop the embedded PostgreSQL on the way out — the data directory is
    // durable, so the next start with `ROS_EMBEDDED_PG=true` reuses it.
    #[cfg(feature = "embedded-pg")]
    if let Some(pg) = embedded_pg.take() {
        if let Err(e) = pg.stop().await {
            tracing::warn!("embedded PostgreSQL stop: {e}");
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
