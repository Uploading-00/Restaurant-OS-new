//! mDNS service announcement (C2 slice 2): the server advertises itself on
//! the LAN as `_ros._tcp` so a second station can find it — and any browser
//! can reach the served web bundles — without anyone typing an IP address
//! (MASTER-PLAN §3, step 1; the shells' discovery consumes this record).
//!
//! Pure-Rust `mdns-sd` (no async runtime dependency): its daemon runs on its
//! own OS thread and the registration lives until the process exits — the
//! same lifecycle as every other background loop in this server. An operator
//! who does not want the announcement sets `ROS_MDNS_DISABLE=true`.

use std::collections::HashMap;

use mdns_sd::{ServiceDaemon, ServiceInfo};

use crate::state::AppState;

/// Service type advertised (and later discovered by the shells).
pub const SERVICE_TYPE: &str = "_ros._tcp.local.";

/// Fixed, stable host label. Addresses are published with `enable_addr_auto()`
/// (the machine's real interface IPs), so this label is only the cosmetic
/// `.local` name; one installation per LAN is the documented deployment (D-1).
const HOST_LABEL: &str = "restaurantos.local.";

/// What gets advertised. Pure data, so building it is unit-tested without
/// any network.
pub struct Announcement {
    pub instance: String,
    pub host: String,
    pub port: u16,
    /// Restaurant display name (UTF-8) — clients show this; the DNS instance
    /// label above stays ASCII.
    pub restaurant_name: String,
    pub version: String,
    /// Whether `ROS_WEB_DIR` bundles are being served (so a station knows the
    /// browser surface exists without probing).
    pub web_hosted: bool,
}

/// Collapse the restaurant name into a legal, stable DNS label: ASCII
/// alphanumeric plus dashes (whitespace becomes a dash, everything else —
/// Arabic, punctuation, dots — is dropped), ≤63 chars, no leading/trailing
/// dash, never empty (`restaurant-os` fallback).
fn instance_label(name: &str) -> String {
    let raw: String = name
        .chars()
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                Some(c)
            } else if c.is_whitespace() {
                Some('-')
            } else {
                None
            }
        })
        .collect();
    let capped: String = raw.trim_matches('-').chars().take(63).collect();
    let label = capped.trim_matches('-');
    if label.is_empty() {
        "restaurant-os".to_string()
    } else {
        label.to_string()
    }
}

pub fn build_announcement(
    restaurant_name: &str,
    port: u16,
    version: &str,
    web_hosted: bool,
) -> Announcement {
    Announcement {
        instance: instance_label(restaurant_name),
        host: HOST_LABEL.to_string(),
        port,
        restaurant_name: restaurant_name.to_string(),
        version: version.to_string(),
        web_hosted,
    }
}

/// Construct the mDNS record. `enable_addr_auto()` publishes the machine's
/// real interface addresses (the empty IP argument is how it is selected).
pub fn service_info(a: &Announcement) -> Result<ServiceInfo, mdns_sd::Error> {
    let props = HashMap::from([
        ("version".to_string(), a.version.clone()),
        ("api".to_string(), "/api/v1".to_string()),
        ("name".to_string(), a.restaurant_name.clone()),
        (
            "web".to_string(),
            if a.web_hosted { "1" } else { "0" }.to_string(),
        ),
    ]);
    ServiceInfo::new(SERVICE_TYPE, &a.instance, &a.host, "", a.port, props)
        .map(|info| info.enable_addr_auto())
}

/// Long-lived announcement task (spawned next to the other background loops).
/// It only ends when mDNS itself is unavailable on this machine — otherwise
/// the daemon answers LAN queries until the process exits.
pub async fn announce_loop(state: AppState) {
    if !state.config.mdns_enabled {
        tracing::info!("mDNS announcement disabled (ROS_MDNS_DISABLE)");
        return;
    }
    let port: u16 = state
        .config
        .bind_addr
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8080);
    let name: Option<String> =
        sqlx::query_scalar("SELECT restaurant_name FROM restaurant_settings LIMIT 1")
            .fetch_optional(&state.pool)
            .await
            .ok()
            .flatten();
    let announcement = build_announcement(
        name.as_deref().unwrap_or("Restaurant OS"),
        port,
        state.version,
        state.config.web_dir.is_some(),
    );

    let daemon = match ServiceDaemon::new() {
        Ok(daemon) => daemon,
        Err(e) => {
            tracing::warn!(error = %e, "mDNS daemon unavailable — discovery stays off");
            return;
        }
    };
    let info = match service_info(&announcement) {
        Ok(info) => info,
        Err(e) => {
            tracing::warn!(error = %e, "mDNS record invalid — discovery stays off");
            return;
        }
    };
    match daemon.register(info) {
        Ok(()) => tracing::info!(
            service = SERVICE_TYPE,
            instance = %announcement.instance,
            port,
            "mDNS announcement active — stations can discover the server"
        ),
        Err(e) => {
            tracing::warn!(error = %e, "mDNS registration failed — discovery stays off");
            return;
        }
    }
    // Park this task forever: dropping the daemon handle would tear down the
    // announcement while the server is still serving.
    std::future::pending::<()>().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arabic_only_name_falls_back_to_the_fixed_label() {
        // All-Arabic names drop to nothing legal → the fixed fallback.
        let a = build_announcement("مطعم الأصيل", 8080, "1.4.0", true);
        assert_eq!(a.instance, "restaurant-os");
        // The real display name still travels in the TXT record.
        assert_eq!(a.restaurant_name, "مطعم الأصيل");
    }

    #[test]
    fn ascii_names_collapse_whitespace_and_strip_noise() {
        let a = build_announcement("Al Asil Restaurant", 8080, "1.4.0", false);
        assert_eq!(a.instance, "Al-Asil-Restaurant");
        let b = build_announcement("مطعم TEA؟ حان.  ", 8080, "1.4.0", false);
        // The Arabic words drop entirely; only the ASCII run survives.
        assert_eq!(b.instance, "TEA");
        let c = build_announcement("   ***   ", 8080, "1.4.0", false);
        assert_eq!(c.instance, "restaurant-os");
    }

    #[test]
    fn long_names_cap_at_a_legal_label_length() {
        let long = "r".repeat(200);
        assert!(instance_label(&long).len() <= 63);
    }

    #[test]
    fn service_info_carries_the_discovery_contract() {
        let a = build_announcement("مطعم الأصيل", 8080, env!("CARGO_PKG_VERSION"), true);
        let info = service_info(&a).expect("valid service info");
        // mdns-sd fullnames are "<instance>.<service>.<proto>.<domain>".
        let fullname = info.get_fullname();
        assert!(fullname.contains("restaurant-os"));
        assert!(fullname.ends_with("_ros._tcp.local."));
        assert_eq!(info.get_port(), 8080);
        // 0.22 stores properties as `TxtProperty`; the value lives in `.val`.
        assert_eq!(
            info.get_properties()
                .get("name")
                .map(|p| p.val_str()),
            Some("مطعم الأصيل")
        );
        assert_eq!(
            info.get_properties().get("web").map(|p| p.val_str()),
            Some("1")
        );
        assert_eq!(
            info.get_properties().get("api").map(|p| p.val_str()),
            Some("/api/v1")
        );
        let off = service_info(&build_announcement("x", 9090, "1.4.0", false)).unwrap();
        assert_eq!(
            off.get_properties().get("web").map(|p| p.val_str()),
            Some("0")
        );
    }
}
