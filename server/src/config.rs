//! Server configuration loaded from the environment (12-factor style).

use std::env;

/// Deployment mode (ROS-SEC-001). Development permits the convenience
/// defaults; Production refuses to start without an explicit, secure setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Environment {
    Development,
    Production,
}

impl Environment {
    /// Default follows the build profile, so a release binary is Production
    /// unless `ROS_ENV` says otherwise — never silently production-unaware.
    pub fn parse(raw: Option<&str>) -> Result<Environment, String> {
        match raw.map(|v| v.trim().to_ascii_lowercase()) {
            None => Ok(if cfg!(debug_assertions) {
                Environment::Development
            } else {
                Environment::Production
            }),
            Some(v) if v == "development" || v == "dev" => Ok(Environment::Development),
            Some(v) if v == "production" || v == "prod" => Ok(Environment::Production),
            Some(other) => Err(format!(
                "ROS_ENV must be development|production, got '{other}'"
            )),
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Environment::Production)
    }
}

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
    pub device_register_rate_max: usize,
}

/// Boolean environment flag: `1`/`true`/`yes` enable, anything else disables.
fn flag(name: &str) -> bool {
    env::var(name)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn usize_env(name: &str, default: usize) -> usize {
    env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// Parse the `ROS_ALLOWED_ORIGINS` list (ROS-SEC-002). Every entry must be a
/// bare http(s) origin; a typo fails startup instead of being dropped, because
/// a silently shrunk allowlist is a security surprise.
pub(crate) fn parse_origins(raw: &str) -> Result<Vec<String>, String> {
    let mut origins: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let url = url::Url::parse(part)
            .map_err(|e| format!("ROS_ALLOWED_ORIGINS contains an invalid origin '{part}': {e}"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(format!(
                "ROS_ALLOWED_ORIGINS entry '{part}' must use http or https"
            ));
        }
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return Err(format!(
                "ROS_ALLOWED_ORIGINS entry '{part}' must be an origin (scheme://host[:port]), not a path"
            ));
        }
        let origin = url.origin().ascii_serialization();
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    Ok(origins)
}

/// An allowlist is mandatory in Production: an empty list used to mean "any
/// origin", which is fine on a developer's machine and unacceptable in service.
pub(crate) fn validate_origins(environment: Environment, origins: &[String]) -> Result<(), String> {
    if environment.is_production() && origins.is_empty() {
        return Err(
            "ROS_ALLOWED_ORIGINS must list every client origin (for example \
             http://192.168.1.10:5173) in production; an empty list is only allowed \
             in development"
                .to_string(),
        );
    }
    Ok(())
}

/// Encryption policy (ROS-SEC-001): Production requires either native TLS or an
/// explicitly declared TLS-terminating proxy, and clients must reach it over
/// https. There is no silent HTTPS → HTTP fallback.
pub(crate) fn validate_transport(
    environment: Environment,
    native_tls: bool,
    tls_proxy: bool,
    public_url: &str,
) -> Result<(), String> {
    if environment.is_production() && !native_tls && !tls_proxy {
        return Err(
            "production requires TLS: set ROS_TLS_CERT/ROS_TLS_KEY, or set \
             ROS_TLS_PROXY=true when a trusted reverse proxy terminates TLS"
                .to_string(),
        );
    }
    if environment.is_production()
        && !public_url
            .trim()
            .to_ascii_lowercase()
            .starts_with("https://")
    {
        return Err(format!(
            "ROS_PUBLIC_URL must be the https:// address clients use in production, got '{public_url}'"
        ));
    }
    Ok(())
}

/// First-owner bootstrap secret (ROS-OPS-001). The setup wizard decision is
/// made before this runs, so `ROS_SETUP_WIZARD=true` starts without a
/// bootstrap password instead of demanding one it will never use.
pub(crate) fn resolve_admin_password(
    setup_wizard: bool,
    provided: Option<String>,
    allow_insecure_defaults: bool,
) -> Result<String, String> {
    if setup_wizard {
        // No bootstrap owner: /setup creates it with a human-chosen password.
        return Ok(String::new());
    }
    match provided.filter(|p| !p.trim().is_empty()) {
        Some(password) => Ok(password),
        None if allow_insecure_defaults => Ok("ChangeMe.2024".to_string()),
        None => Err(
            "ROS_ADMIN_PASSWORD must be set, or enable the setup wizard (ROS_SETUP_WIZARD=true)"
                .to_string(),
        ),
    }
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

        let environment = Environment::parse(env::var("ROS_ENV").ok().as_deref())?;
        let database_url = env::var("ROS_DATABASE_URL").unwrap_or_else(|_| {
            "postgres://restaurant_os:restaurant_os@localhost:5432/restaurant_os".to_string()
        });
        let bind_addr = env::var("ROS_BIND_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".to_string());
        let public_url =
            env::var("ROS_PUBLIC_URL").unwrap_or_else(|_| "http://localhost:8080".to_string());
        // Development convenience is explicit, not silent: release builds
        // refuse the known default secret (F-34).
        let allow_insecure_defaults = env::var("ROS_ALLOW_INSECURE_DEFAULTS")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(cfg!(debug_assertions));
        let jwt_secret = match env::var("ROS_JWT_SECRET") {
            Ok(secret) => secret,
            Err(_) if allow_insecure_defaults => {
                tracing::warn!("ROS_JWT_SECRET is not set — using the insecure development secret. Never deploy this.");
                "dev-only-secret-change-me".to_string()
            }
            Err(_) => {
                return Err(
                    "ROS_JWT_SECRET must be set (>= 32 random bytes) for a release deployment"
                        .to_string(),
                )
            }
        };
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
        let admin_username = env::var("ROS_ADMIN_USERNAME").unwrap_or_else(|_| "owner".to_string());
        let admin_password = resolve_admin_password(
            setup_wizard,
            env::var("ROS_ADMIN_PASSWORD").ok(),
            allow_insecure_defaults,
        )?;

        let log_level = env::var("ROS_LOG_LEVEL").unwrap_or_else(|_| "info".to_string());
        let alert_webhook = env::var("ROS_ALERT_WEBHOOK")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let trust_proxy_headers = flag("ROS_TRUST_PROXY_HEADERS");
        let printer_host = env::var("ROS_PRINTER_HOST")
            .ok()
            .filter(|h| !h.trim().is_empty());
        let printer_port: u16 = env::var("ROS_PRINTER_PORT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(9100);
        let backup_dir = env::var("ROS_BACKUP_DIR").unwrap_or_else(|_| "./backups".to_string());
        let pg_dump_path = env::var("ROS_PG_DUMP").unwrap_or_else(|_| "pg_dump".to_string());
        let psql_path = env::var("ROS_PSQL").unwrap_or_else(|_| "psql".to_string());

        let (tls_cert, tls_key) =
            tls_pair(env::var("ROS_TLS_CERT").ok(), env::var("ROS_TLS_KEY").ok())?;
        let tls_proxy = flag("ROS_TLS_PROXY");
        validate_transport(environment, tls_cert.is_some(), tls_proxy, &public_url)?;

        let allowed_origins = parse_origins(&env::var("ROS_ALLOWED_ORIGINS").unwrap_or_default())?;
        validate_origins(environment, &allowed_origins)?;

        if jwt_secret.len() < 32 {
            tracing::warn!("ROS_JWT_SECRET is shorter than 32 characters; use at least 32 bytes of entropy in production.");
        }

        Ok(Config {
            database_url,
            bind_addr,
            public_url,
            jwt_secret,
            access_ttl_secs,
            refresh_ttl_secs,
            admin_username,
            admin_password,
            log_level,
            printer_host,
            printer_port,
            backup_dir,
            pg_dump_path,
            psql_path,
            setup_wizard,
            allowed_origins,
            alert_webhook,
            trust_proxy_headers,
            allow_insecure_defaults,
            tls_cert,
            tls_key,
            tls_proxy,
            environment,
            auth_rate_window_secs: usize_env("ROS_AUTH_RATE_WINDOW_SECS", 60) as u64,
            auth_rate_max_requests: usize_env("ROS_AUTH_RATE_MAX", 60),
            login_rate_max: usize_env("ROS_LOGIN_RATE_MAX", 10),
            pin_rate_max: usize_env("ROS_PIN_RATE_MAX", 10),
            refresh_rate_max: usize_env("ROS_REFRESH_RATE_MAX", 30),
            setup_rate_max: usize_env("ROS_SETUP_RATE_MAX", 5),
            device_register_rate_max: usize_env("ROS_DEVICE_REGISTER_RATE_MAX", 10),
        })
    }
}

/// A TLS listener needs both halves or neither: half a pair would silently
/// fall back to plain HTTP, which is exactly the kind of fail-open that the
/// security requirement forbids. Blank values count as unset.
fn tls_pair(
    cert: Option<String>,
    key: Option<String>,
) -> Result<(Option<String>, Option<String>), String> {
    let clean = |value: Option<String>| {
        value
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    };
    match (clean(cert), clean(key)) {
        (Some(cert), Some(key)) => Ok((Some(cert), Some(key))),
        (None, None) => Ok((None, None)),
        (Some(_), None) => {
            Err("ROS_TLS_CERT is set but ROS_TLS_KEY is missing; set both or neither".into())
        }
        (None, Some(_)) => {
            Err("ROS_TLS_KEY is set but ROS_TLS_CERT is missing; set both or neither".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tls_needs_both_halves_or_neither() {
        assert_eq!(tls_pair(None, None).unwrap(), (None, None));
        assert_eq!(
            tls_pair(Some(" cert.pem ".into()), Some("key.pem".into())).unwrap(),
            (Some("cert.pem".into()), Some("key.pem".into()))
        );
        assert!(tls_pair(Some("cert.pem".into()), None).is_err());
        assert!(tls_pair(None, Some("key.pem".into())).is_err());
        assert!(tls_pair(Some("  ".into()), None).unwrap() == (None, None));
    }

    #[test]
    fn production_refuses_to_start_without_tls_and_over_plain_http() {
        let dev = Environment::Development;
        let prod = Environment::Production;
        assert!(validate_transport(dev, false, false, "http://localhost:8080").is_ok());
        assert!(validate_transport(prod, false, false, "http://192.168.1.10:8080").is_err());
        // A declared TLS proxy is an accepted production setup, but clients
        // still have to be given the https address.
        assert!(validate_transport(prod, false, true, "http://192.168.1.10:8080").is_err());
        assert!(validate_transport(prod, false, true, "https://pos.example.com").is_ok());
        assert!(validate_transport(prod, true, false, "https://pos.example.com").is_ok());
        assert!(validate_transport(prod, true, false, "http://pos.example.com").is_err());
    }

    #[test]
    fn cors_allowlist_is_strict_and_required_in_production() {
        let origins = parse_origins("http://localhost:5173, https://192.168.1.10:5173/ ").unwrap();
        assert_eq!(
            origins,
            vec![
                "http://localhost:5173".to_string(),
                "https://192.168.1.10:5173".to_string()
            ]
        );
        // Duplicates collapse to one entry.
        assert_eq!(
            parse_origins("http://a.test,http://a.test").unwrap().len(),
            1
        );
        // A typo must fail startup, never silently shrink the allowlist.
        assert!(parse_origins("http://ok.test,not a url").is_err());
        assert!(parse_origins("http://ok.test/app").is_err());
        assert!(parse_origins("ftp://ok.test").is_err());
        assert!(validate_origins(Environment::Production, &[]).is_err());
        assert!(validate_origins(Environment::Development, &[]).is_ok());
        assert!(validate_origins(Environment::Production, &origins).is_ok());
    }

    #[test]
    fn setup_wizard_removes_the_bootstrap_password_requirement() {
        assert_eq!(
            resolve_admin_password(true, None, false).unwrap(),
            String::new()
        );
        // Setup wizard with a password set still skips the bootstrap owner.
        assert_eq!(
            resolve_admin_password(true, Some("secret".into()), false).unwrap(),
            String::new()
        );
        assert!(resolve_admin_password(false, None, false).is_err());
        assert!(resolve_admin_password(false, Some("   ".into()), false).is_err());
        assert!(resolve_admin_password(false, None, true).is_ok());
        assert_eq!(
            resolve_admin_password(false, Some("long-password".into()), false).unwrap(),
            "long-password"
        );
    }

    #[test]
    fn environment_parsing_is_explicit() {
        assert_eq!(
            Environment::parse(Some(" production ")).unwrap(),
            Environment::Production
        );
        assert_eq!(
            Environment::parse(Some("dev")).unwrap(),
            Environment::Development
        );
        assert!(Environment::parse(Some("staging")).is_err());
    }
}
