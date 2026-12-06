//! Unit tests for the configuration rules. They exercise the pure helpers, so
//! they never mutate the process environment (tests share it).

use super::env::tls_pair;
use super::environment::Environment;
use super::report;
use super::validation::{
    parse_origins, resolve_admin_password, validate_origins, validate_secrets, validate_transport,
};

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
    assert!(validate_transport(dev, false, false, "http://localhost:8080").is_empty());
    assert!(!validate_transport(prod, false, false, "http://192.168.1.10:8080").is_empty());
    // A declared TLS proxy is an accepted production setup, but clients
    // still have to be given the https address.
    assert!(!validate_transport(prod, false, true, "http://192.168.1.10:8080").is_empty());
    assert!(validate_transport(prod, false, true, "https://pos.example.com").is_empty());
    assert!(validate_transport(prod, true, false, "https://pos.example.com").is_empty());
    assert!(!validate_transport(prod, true, false, "http://pos.example.com").is_empty());
}

#[test]
fn transport_reports_both_problems_at_once() {
    // No TLS and a plain-http public URL: the old loader stopped at the first,
    // the collector must hand the operator both in one report.
    let problems = validate_transport(
        Environment::Production,
        false,
        false,
        "http://192.168.1.10:8080",
    );
    assert_eq!(problems.len(), 2);
    let message = report(&problems);
    assert!(message.contains("TLS"));
    assert!(message.contains("ROS_PUBLIC_URL"));
    // Arabic report, one bullet per problem.
    assert!(message.starts_with("إعداد الخادم غير صالح"));
    assert_eq!(message.matches("\n- ").count(), 2);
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
    // Every bad entry is reported, not just the first one.
    assert_eq!(
        parse_origins("nope,also-bad,ftp://x.test")
            .unwrap_err()
            .len(),
        3
    );
    assert!(validate_origins(Environment::Production, &[]).is_some());
    assert!(validate_origins(Environment::Development, &[]).is_none());
    assert!(validate_origins(Environment::Production, &origins).is_none());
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

#[test]
fn production_refuses_published_placeholders_even_when_set_explicitly() {
    let prod = Environment::Production;
    // The whole point: a copy-pasted placeholder is still the published
    // value everyone can read, so explicit setting changes nothing.
    let problems = validate_secrets(prod, false, "dev-only-secret-change-me", "ChangeMe.2024");
    assert_eq!(problems.len(), 2);
    assert!(problems.iter().any(|p| p.contains("ROS_JWT_SECRET")));
    assert!(problems.iter().any(|p| p.contains("ROS_ADMIN_PASSWORD")));

    // A real secret and password pass.
    assert!(validate_secrets(
        prod,
        false,
        "a'.repeat(32).len-is-fine-secret!!",
        "MyPrivate.2026"
    )
    .is_empty());
    // Development keeps its freedoms.
    assert!(validate_secrets(
        Environment::Development,
        false,
        "dev-only-secret-change-me",
        "ChangeMe.2024"
    )
    .is_empty());
}

#[test]
fn bootstrap_password_minimum_applies_in_production_and_skips_the_wizard() {
    let prod = Environment::Production;
    // Too short, not a published value: still refused with the documented rule.
    let problems = validate_secrets(prod, false, "x".repeat(32).as_str(), "short");
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("ROS_ADMIN_PASSWORD"));

    // Wizard mode: no bootstrap password exists, so the password rules are
    // skipped — but the published JWT secret is still refused (the wizard
    // never excuses a secret the whole internet can read).
    assert_eq!(
        validate_secrets(prod, true, "dev-only-secret-change-me", "").len(),
        1
    );
    assert!(validate_secrets(prod, true, "z".repeat(32).as_str(), "").is_empty());
    // Exactly at the minimum is accepted.
    assert!(validate_secrets(prod, false, "y".repeat(32).as_str(), "0123456789").is_empty());
}
