//! Configuration rules that span more than one value. Each rule returns its
//! problems instead of stopping at the first, so one start attempt reports
//! every setting the operator has to fix. Split out of `config`.

use super::environment::Environment;

/// Parse the `ROS_ALLOWED_ORIGINS` list (ROS-SEC-002). Every entry must be a
/// bare http(s) origin; a typo fails startup instead of being dropped, because
/// a silently shrunk allowlist is a security surprise. All bad entries are
/// reported together.
pub(super) fn parse_origins(raw: &str) -> Result<Vec<String>, Vec<String>> {
    let mut origins: Vec<String> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let url = match url::Url::parse(part) {
            Ok(url) => url,
            Err(e) => {
                problems.push(format!(
                    "ROS_ALLOWED_ORIGINS يحتوي أصلاً غير صالح '{part}': {e}"
                ));
                continue;
            }
        };
        if !matches!(url.scheme(), "http" | "https") {
            problems.push(format!(
                "ROS_ALLOWED_ORIGINS: الأصل '{part}' يجب أن يستخدم http أو https"
            ));
            continue;
        }
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            problems.push(format!(
                "ROS_ALLOWED_ORIGINS: الأصل '{part}' يجب أن يكون أصلاً فقط (scheme://host[:port]) بلا مسار"
            ));
            continue;
        }
        let origin = url.origin().ascii_serialization();
        if !origins.contains(&origin) {
            origins.push(origin);
        }
    }
    if problems.is_empty() {
        Ok(origins)
    } else {
        Err(problems)
    }
}

/// An allowlist is mandatory in Production: an empty list used to mean "any
/// origin", which is fine on a developer's machine and unacceptable in service.
pub(super) fn validate_origins(environment: Environment, origins: &[String]) -> Option<String> {
    if environment.is_production() && origins.is_empty() {
        return Some(
            "ROS_ALLOWED_ORIGINS مطلوب في وضع production ويسرد كل أصل يصل إلى الخادم \
             (مثل http://192.168.1.10:5173)؛ القائمة الفارغة مسموحة في development فقط"
                .to_string(),
        );
    }
    None
}

/// Encryption policy (ROS-SEC-001): Production requires either native TLS or an
/// explicitly declared TLS-terminating proxy, and clients must reach it over
/// https. There is no silent HTTPS → HTTP fallback. Both problems are reported
/// together when both are present.
pub(super) fn validate_transport(
    environment: Environment,
    native_tls: bool,
    tls_proxy: bool,
    public_url: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    if environment.is_production() && !native_tls && !tls_proxy {
        problems.push(
            "production يتطلب TLS: عيّن ROS_TLS_CERT/ROS_TLS_KEY، أو ROS_TLS_PROXY=true إذا كان \
             وكيل عكسي موثوق ينهي TLS"
                .to_string(),
        );
    }
    if environment.is_production()
        && !public_url
            .trim()
            .to_ascii_lowercase()
            .starts_with("https://")
    {
        problems.push(format!(
            "ROS_PUBLIC_URL يجب أن يكون عنوان https:// الذي يستخدمه العملاء في production، والقيمة الحالية '{public_url}'"
        ));
    }
    problems
}

/// First-owner bootstrap secret (ROS-OPS-001). The setup wizard decision is
/// made before this runs, so `ROS_SETUP_WIZARD=true` starts without a
/// bootstrap password instead of demanding one it will never use.
pub(super) fn resolve_admin_password(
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
            "ROS_ADMIN_PASSWORD مطلوب، أو فعّل معالج التثبيت (ROS_SETUP_WIZARD=true)".to_string(),
        ),
    }
}

/// Development placeholders published in a public repository. "Guessing the
/// secret" is not an assumption here — every reader of the repo knows them,
/// so production refuses them even when an operator copies them into `.env`
/// explicitly (fail-closed, ROS-SEC-001).
const PUBLISHED_JWT_SECRET: &str = "dev-only-secret-change-me";
const PUBLISHED_ADMIN_PASSWORD: &str = "ChangeMe.2024";

/// Minimum bootstrap-password length: the rule the installation wizard
/// already enforces and `server/.env.example` documents.
pub(super) const MIN_ADMIN_PASSWORD_LEN: usize = 10;

/// Production may not run on published placeholders or a too-short bootstrap
/// password. Every problem is reported so the operator fixes the file once.
pub(super) fn validate_secrets(
    environment: Environment,
    setup_wizard: bool,
    jwt_secret: &str,
    admin_password: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    if !environment.is_production() {
        return problems;
    }
    if jwt_secret.trim() == PUBLISHED_JWT_SECRET {
        problems.push(
            "ROS_JWT_SECRET لا يجوز أن يبقى على القيمة المنشورة في production — \
             استخدم 32 بايتاً عشوائياً على الأقل"
                .to_string(),
        );
    }
    // The wizard owns the first owner account; there is no bootstrap password
    // to judge (the wizard enforces this minimum itself at /setup).
    if !setup_wizard {
        if admin_password.trim() == PUBLISHED_ADMIN_PASSWORD {
            problems.push(
                "ROS_ADMIN_PASSWORD لا يجوز أن يبقى على القيمة المنشورة في production — \
                 استخدم كلمة مرور خاصة، أو فعّل معالج التثبيت (ROS_SETUP_WIZARD=true)"
                    .to_string(),
            );
        }
        if !admin_password.is_empty() && admin_password.chars().count() < MIN_ADMIN_PASSWORD_LEN {
            problems.push(format!(
                "ROS_ADMIN_PASSWORD يجب ألا يقل عن {MIN_ADMIN_PASSWORD_LEN} أحرف \
                 (الحد الموثق في server/.env.example والمفروض في المعالج)"
            ));
        }
    }
    problems
}
