//! Server configuration loaded from the environment (12-factor style).
//!
//! The domain is split by responsibility: `environment` (the deployment mode),
//! `env` (single-value readers), `validation` (rules that span several values)
//! and `sections` (typed parsing groups). `Config::from_env` runs them once,
//! collects every problem they report and refuses to start with a single
//! Arabic report listing all of them — an operator fixes the whole file in one
//! pass instead of one variable per restart.
//!
//! `Config` itself stays flat: the sections are the parsing layer, and every
//! public field (and the integration fixture that builds it) is unchanged.

mod env;
mod environment;
mod sections;
mod validation;

#[cfg(test)]
mod tests;

pub use environment::Environment;

use sections::{AuthSection, HttpSection, RuntimeSection};

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: String,
    pub public_url: String,
    pub jwt_secret: String,
    pub access_ttl_secs: i64,
    pub refresh_ttl_secs: i64,
    pub admin_username: String,
    /// Empty when the setup wizard owns the first owner account.
    pub admin_password: String,
    pub log_level: String,
    /// Phase 4 printing: LAN ESC/POS printer, optional. When unset, print
    /// jobs stay `pending` until a print agent or manual reprint consumes
    /// them via /print/jobs/{id}/raw.
    pub printer_host: Option<String>,
    pub printer_port: u16,
    /// Phase 6 backups: target directory for pg_dump archives.
    pub backup_dir: String,
    /// Path to the pg_dump binary.
    pub pg_dump_path: String,
    /// Phase 9 restore drills: path to the psql binary used to restore a dump
    /// into a scratch database and verify it.
    pub psql_path: String,
    /// Phase 9 install wizard: when true the server does NOT bootstrap the
    /// owner from the environment and instead waits for POST /setup/initialize.
    pub setup_wizard: bool,
    /// Explicit browser/desktop origins allowed by CORS (ROS-SEC-002).
    /// Production requires a non-empty, fully valid list.
    pub allowed_origins: Vec<String>,
    /// Optional webhook endpoint (ROS_ALERT_WEBHOOK). When set, the backup
    /// scheduler POSTs a JSON alert on every scheduled-backup failure and on
    /// recovery after a failure. Best-effort; failures never block backups.
    pub alert_webhook: Option<String>,
    /// Trust X-Forwarded-For for rate-limit keying (ROS_TRUST_PROXY_HEADERS).
    /// Enable ONLY when the server sits behind a reverse proxy you control —
    /// otherwise clients can spoof their throttle identity.
    pub trust_proxy_headers: bool,
    /// Debug builds tolerate the development secret/password defaults;
    /// release builds refuse to start without real secrets.
    pub allow_insecure_defaults: bool,
    /// Native TLS (spec §security: encrypt LAN traffic). PEM certificate and
    /// private key paths; both set together. Unset means plain HTTP unless a
    /// trusted reverse proxy terminates TLS (`ROS_TLS_PROXY=true`).
    pub tls_cert: Option<String>,
    pub tls_key: Option<String>,
    /// Production alternative to native TLS: a trusted, declared reverse proxy
    /// terminates TLS in front of this server. This is fail-closed: without
    /// either this flag or a certificate pair, Production refuses to start.
    pub tls_proxy: bool,
    pub environment: Environment,
    /// Auth rate limiting (ROS-SEC-003): IP sliding window plus a separate
    /// limit per operation class.
    pub auth_rate_window_secs: u64,
    pub auth_rate_max_requests: usize,
    pub login_rate_max: usize,
    pub pin_rate_max: usize,
    pub refresh_rate_max: usize,
    pub setup_rate_max: usize,
    pub recovery_rate_max: usize,
    pub device_register_rate_max: usize,
    /// Non-fatal notices collected while parsing (e.g. "falling back to the
    /// insecure development secret"). Emitted by `main` AFTER the logging
    /// subscriber is initialised — warnings logged earlier were lost.
    pub warnings: Vec<String>,
    /// Optional directory for daily-rotated server logs (`ROS_LOG_DIR`).
    /// Unset keeps the stdout-only behavior; the All-in-One installer sets it
    /// so operators can read yesterday's lines without a terminal.
    pub log_dir: Option<String>,
    /// Optional passphrase (P9, `ROS_BACKUP_COPY_PASSPHRASE`): when set, the
    /// copies fanned out to extra destinations (USB/NAS) are age-encrypted
    /// with it, and losing it loses those archives — that warning ships with
    /// the UI badge. The primary local copy stays plaintext so drills and
    /// the guided restore keep working unchanged.
    pub backup_copy_passphrase: Option<String>,
    /// C4 (`ROS_EMBEDDED_PG`): provision and run a bundled PostgreSQL 17.
    /// Only meaningful in `--features embedded-pg` builds (the installer);
    /// without the feature the flag is ignored at startup.
    pub embedded_pg: bool,
    /// Data directory for the embedded PostgreSQL (`ROS_EMBEDDED_PG_DATA_DIR`).
    pub embedded_pg_data_dir: Option<String>,
    /// Directory holding the built web bundles (`admin/`, `pos/`, `kds/`,
    /// `qr/`, `kiosk/` subdirectories with a Vite build each, `base: './'`).
    /// When set, the server serves them under their path prefixes so LAN
    /// browsers need nothing but the server address (C1, `ROS_WEB_DIR`).
    /// Unset keeps the API-only surface (JSON 404 everywhere else).
    pub web_dir: Option<String>,
    /// C2: advertise `_ros._tcp` over mDNS (`ROS_MDNS_DISABLE` turns it off).
    pub mdns_enabled: bool,
}

/// One message, every problem: the operator sees the whole list at once.
fn report(problems: &[String]) -> String {
    let mut message = String::from("إعداد الخادم غير صالح — صحّح الإعدادات التالية:");
    for problem in problems {
        message.push_str("\n- ");
        message.push_str(problem);
    }
    message
}

impl Config {
    /// Load configuration from process environment. `server/.env` is loaded
    /// first when present so local runs need no shell setup.
    pub fn from_env() -> Result<Config, String> {
        // Best-effort: a missing .env is fine when variables are exported, but a
        // malformed/unreadable one is surfaced instead of silently ignored.
        match dotenvy::dotenv() {
            Ok(_) => {}
            Err(e) if e.not_found() => {}
            Err(e) => eprintln!("warning: could not load server/.env: {e}"),
        }

        let mut problems: Vec<String> = Vec::new();

        // An unreadable mode is reported, and the strict mode is assumed while
        // the remaining settings are checked: never fail open on a typo.
        let environment = match Environment::parse(std::env::var("ROS_ENV").ok().as_deref()) {
            Ok(environment) => environment,
            Err(problem) => {
                problems.push(problem);
                Environment::Production
            }
        };

        let http = HttpSection::load(environment, &mut problems);
        let mut warnings: Vec<String> = Vec::new();
        let auth = AuthSection::load(&mut problems, &mut warnings);
        let runtime = RuntimeSection::load();

        // Published placeholders and a too-short bootstrap password are
        // refused in production even when set explicitly — knowing the
        // secret is not an assumption when the repo is public.
        problems.extend(validation::validate_secrets(
            environment,
            auth.setup_wizard,
            &auth.jwt_secret,
            &auth.admin_password,
        ));

        if !problems.is_empty() {
            return Err(report(&problems));
        }

        Ok(Config {
            warnings,
            web_dir: runtime.web_dir,
            mdns_enabled: runtime.mdns_enabled,
            database_url: runtime.database_url,
            bind_addr: http.bind_addr,
            public_url: http.public_url,
            jwt_secret: auth.jwt_secret,
            access_ttl_secs: auth.access_ttl_secs,
            refresh_ttl_secs: auth.refresh_ttl_secs,
            admin_username: auth.admin_username,
            admin_password: auth.admin_password,
            log_level: runtime.log_level,
            log_dir: runtime.log_dir,
            backup_copy_passphrase: runtime.backup_copy_passphrase,
            embedded_pg: runtime.embedded_pg,
            embedded_pg_data_dir: runtime.embedded_pg_data_dir,
            printer_host: runtime.printer_host,
            printer_port: runtime.printer_port,
            backup_dir: runtime.backup_dir,
            pg_dump_path: runtime.pg_dump_path,
            psql_path: runtime.psql_path,
            setup_wizard: auth.setup_wizard,
            allowed_origins: http.allowed_origins,
            alert_webhook: runtime.alert_webhook,
            trust_proxy_headers: auth.trust_proxy_headers,
            allow_insecure_defaults: auth.allow_insecure_defaults,
            tls_cert: http.tls_cert,
            tls_key: http.tls_key,
            tls_proxy: http.tls_proxy,
            environment,
            auth_rate_window_secs: auth.auth_rate_window_secs,
            auth_rate_max_requests: auth.auth_rate_max_requests,
            login_rate_max: auth.login_rate_max,
            pin_rate_max: auth.pin_rate_max,
            refresh_rate_max: auth.refresh_rate_max,
            setup_rate_max: auth.setup_rate_max,
            recovery_rate_max: auth.recovery_rate_max,
            device_register_rate_max: auth.device_register_rate_max,
        })
    }
}
