//! Typed configuration sections. Each one reads its own environment variables
//! and appends every problem it finds to the shared error list, so a single
//! start attempt can report all of them. `Config` stays flat on purpose: the
//! sections are the parsing layer, and the public field names are unchanged
//! for every caller and for the integration fixture.

use std::env;

use super::env::{flag, tls_pair, usize_env, var_or};
use super::environment::Environment;
use super::validation::{
    parse_origins, resolve_admin_password, validate_origins, validate_transport,
};

/// Where the server listens and how clients reach it (ROS-SEC-001/002, D-20).
pub(super) struct HttpSection {
    pub bind_addr: String,
    pub public_url: String,
    pub allowed_origins: Vec<String>,
    pub tls_cert: Option<String>,
    pub tls_key: Option<String>,
    pub tls_proxy: bool,
}

impl HttpSection {
    pub(super) fn load(environment: Environment, errors: &mut Vec<String>) -> Self {
        let bind_addr = var_or("ROS_BIND_ADDR", "0.0.0.0:8080");
        let public_url = var_or("ROS_PUBLIC_URL", "http://localhost:8080");

        // A half pair is an error, not a silent fallback to plain HTTP.
        let (tls_cert, tls_key) =
            match tls_pair(env::var("ROS_TLS_CERT").ok(), env::var("ROS_TLS_KEY").ok()) {
                Ok(pair) => pair,
                Err(problem) => {
                    errors.push(problem);
                    (None, None)
                }
            };
        let tls_proxy = flag("ROS_TLS_PROXY");
        errors.extend(validate_transport(
            environment,
            tls_cert.is_some(),
            tls_proxy,
            &public_url,
        ));

        // A malformed list is already reported entry by entry; the emptiness
        // rule is only meaningful for a list that parsed.
        let raw_origins = env::var("ROS_ALLOWED_ORIGINS").unwrap_or_default();
        let allowed_origins = match parse_origins(&raw_origins) {
            Ok(origins) => {
                if let Some(problem) = validate_origins(environment, &origins) {
                    errors.push(problem);
                }
                origins
            }
            Err(mut problems) => {
                errors.append(&mut problems);
                Vec::new()
            }
        };

        Self {
            bind_addr,
            public_url,
            allowed_origins,
            tls_cert,
            tls_key,
            tls_proxy,
        }
    }
}

/// Identity, tokens and throttling (ROS-OPS-001, ROS-SEC-003).
pub(super) struct AuthSection {
    pub jwt_secret: String,
    pub access_ttl_secs: i64,
    pub refresh_ttl_secs: i64,
    pub admin_username: String,
    pub admin_password: String,
    pub setup_wizard: bool,
    pub allow_insecure_defaults: bool,
    pub trust_proxy_headers: bool,
    pub auth_rate_window_secs: u64,
    pub auth_rate_max_requests: usize,
    pub login_rate_max: usize,
    pub pin_rate_max: usize,
    pub refresh_rate_max: usize,
    pub setup_rate_max: usize,
    pub recovery_rate_max: usize,
    pub device_register_rate_max: usize,
}

impl AuthSection {
    /// `warnings` collects non-fatal notices for the caller to emit AFTER the
    /// logging subscriber exists — warnings logged before `tracing` is
    /// initialised (config loads first for the log level) used to vanish.
    pub(super) fn load(errors: &mut Vec<String>, warnings: &mut Vec<String>) -> Self {
        // Development convenience is explicit, not silent: release builds
        // refuse the known default secret (F-34).
        let allow_insecure_defaults = env::var("ROS_ALLOW_INSECURE_DEFAULTS")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(cfg!(debug_assertions));

        let jwt_secret = match env::var("ROS_JWT_SECRET") {
            Ok(secret) => secret,
            Err(_) if allow_insecure_defaults => {
                warnings.push(
                    "ROS_JWT_SECRET غير مضبوط — يُستخدم سرّ التطوير غير الآمن؛ لا تنشر هكذا أبداً"
                        .to_string(),
                );
                "dev-only-secret-change-me".to_string()
            }
            Err(_) => {
                errors.push(
                    "ROS_JWT_SECRET مطلوب لنشر release (32 بايتاً عشوائياً على الأقل)".to_string(),
                );
                String::new()
            }
        };
        if !jwt_secret.is_empty() && jwt_secret.len() < 32 {
            warnings.push(
                "ROS_JWT_SECRET أقصر من 32 حرفاً — استخدم 32 بايتاً من العشوائية على الأقل"
                    .to_string(),
            );
        }

        let access_ttl_secs: i64 = env::var("ROS_ACCESS_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(900); // 15 minutes
        let refresh_ttl_secs: i64 = env::var("ROS_REFRESH_TTL_SECS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(43_200); // 12 hours

        // Order matters (ROS-OPS-001): the wizard mode decides whether a
        // bootstrap password is needed at all.
        let setup_wizard = flag("ROS_SETUP_WIZARD");
        let admin_username = var_or("ROS_ADMIN_USERNAME", "owner");
        let admin_password = match resolve_admin_password(
            setup_wizard,
            env::var("ROS_ADMIN_PASSWORD").ok(),
            allow_insecure_defaults,
        ) {
            Ok(password) => password,
            Err(problem) => {
                errors.push(problem);
                String::new()
            }
        };

        Self {
            jwt_secret,
            access_ttl_secs,
            refresh_ttl_secs,
            admin_username,
            admin_password,
            setup_wizard,
            allow_insecure_defaults,
            trust_proxy_headers: flag("ROS_TRUST_PROXY_HEADERS"),
            auth_rate_window_secs: usize_env("ROS_AUTH_RATE_WINDOW_SECS", 60) as u64,
            auth_rate_max_requests: usize_env("ROS_AUTH_RATE_MAX", 60),
            login_rate_max: usize_env("ROS_LOGIN_RATE_MAX", 10),
            pin_rate_max: usize_env("ROS_PIN_RATE_MAX", 10),
            refresh_rate_max: usize_env("ROS_REFRESH_RATE_MAX", 30),
            setup_rate_max: usize_env("ROS_SETUP_RATE_MAX", 5),
            recovery_rate_max: usize_env("ROS_RECOVERY_RATE_MAX", 5),
            device_register_rate_max: usize_env("ROS_DEVICE_REGISTER_RATE_MAX", 10),
        }
    }
}

/// Datastore, printer, backups and logging — the operational settings that
/// need no cross-field validation.
pub(super) struct RuntimeSection {
    pub database_url: String,
    pub log_level: String,
    /// Optional directory for daily-rotated log files (ROS_LOG_DIR). Unset
    /// keeps stdout-only logging; set by the installer so an operator can
    /// read yesterday's lines without a terminal.
    pub log_dir: Option<String>,
    pub alert_webhook: Option<String>,
    pub printer_host: Option<String>,
    pub printer_port: u16,
    pub backup_dir: String,
    pub pg_dump_path: String,
    pub psql_path: String,
    /// Optional passphrase (P9): when set, every extra-destination copy is
    /// age-encrypted with it. Unset keeps plaintext copies.
    pub backup_copy_passphrase: Option<String>,
    /// C4 (`ROS_EMBEDDED_PG`): provision and run a bundled PostgreSQL 17
    /// instead of expecting an external server. Only meaningful in builds
    /// with the `embedded-pg` feature (the All-in-One installer).
    pub embedded_pg: bool,
    /// Data directory for the embedded PostgreSQL (`ROS_EMBEDDED_PG_DATA_DIR`).
    pub embedded_pg_data_dir: Option<String>,
    pub web_dir: Option<String>,
    /// C2: announce `_ros._tcp` over mDNS so LAN stations can discover the
    /// server without typing an IP. On by default; `ROS_MDNS_DISABLE=true`
    /// turns it off for networks that forbid multicast.
    pub mdns_enabled: bool,
}

impl RuntimeSection {
    pub(super) fn load() -> Self {
        Self {
            database_url: var_or(
                "ROS_DATABASE_URL",
                "postgres://restaurant_os:restaurant_os@localhost:5432/restaurant_os",
            ),
            log_level: var_or("ROS_LOG_LEVEL", "info"),
            log_dir: env::var("ROS_LOG_DIR")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            alert_webhook: env::var("ROS_ALERT_WEBHOOK")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            embedded_pg: flag("ROS_EMBEDDED_PG"),
            embedded_pg_data_dir: env::var("ROS_EMBEDDED_PG_DATA_DIR")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            printer_host: env::var("ROS_PRINTER_HOST")
                .ok()
                .filter(|h| !h.trim().is_empty()),
            printer_port: env::var("ROS_PRINTER_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(9100),
            backup_dir: var_or("ROS_BACKUP_DIR", "./backups"),
            pg_dump_path: var_or("ROS_PG_DUMP", "pg_dump"),
            psql_path: var_or("ROS_PSQL", "psql"),
            backup_copy_passphrase: env::var("ROS_BACKUP_COPY_PASSPHRASE")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            web_dir: env::var("ROS_WEB_DIR")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            mdns_enabled: !flag("ROS_MDNS_DISABLE"),
        }
    }
}
