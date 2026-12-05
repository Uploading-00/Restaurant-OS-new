//! Reading single values from the process environment. Split out of `config`;
//! the parsing rules are unchanged (no trimming, no coercion beyond the type).

use std::env;

/// Raw value with a default: an absent variable takes the default, a present
/// one is used as-is (same rule as before the split).
pub(super) fn var_or(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_string())
}

/// Boolean environment flag: `1`/`true`/`yes` enable, anything else disables.
pub(super) fn flag(name: &str) -> bool {
    env::var(name)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

pub(super) fn usize_env(name: &str, default: usize) -> usize {
    env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

/// A TLS listener needs both halves or neither: half a pair would silently
/// fall back to plain HTTP, which is exactly the kind of fail-open that the
/// security requirement forbids. Blank values count as unset.
pub(super) fn tls_pair(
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
            Err("ROS_TLS_CERT مُعرَّف بدون ROS_TLS_KEY: عيّن الاثنين معاً أو لا تعيّن أياً منهما".into())
        }
        (None, Some(_)) => {
            Err("ROS_TLS_KEY مُعرَّف بدون ROS_TLS_CERT: عيّن الاثنين معاً أو لا تعيّن أياً منهما".into())
        }
    }
}
