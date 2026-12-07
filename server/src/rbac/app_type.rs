//! Device `app_type` as an access boundary (F-29).
//!
//! The device gate already proves *which* device is calling. This module adds
//! *what that kind of device* may call, so an authorized KDS screen or a
//! customer display cannot reuse its user's full permission set against
//! administrative routes.
//!
//! Only the purpose-built clients are restricted: `admin`, `pos`, `waiter` and
//! `reports` keep permission-based access (their roles decide). `kds` and
//! `customer_display` are deliberately narrow, because those screens are
//! unattended and display customer-facing data.

use crate::error::{ApiError, ApiResult};

/// Route prefixes a KDS terminal may call (path after `/api/v1`).
const KDS_PREFIXES: &[&str] = &["/kds", "/auth", "/system/health", "/ws"];

/// Customer-facing order channels (QR menu / self-service kiosk). They may
/// read the MENU, create ONE order, and read back THAT order's status — but
/// never list other customers' orders, never pay, never touch admin routes.
const ORDER_CHANNEL_PREFIXES: &[&str] = &[
    "/products",
    "/categories",
    "/modifiers",
    "/orders",
    "/auth",
    "/system/health",
    "/ws",
];

fn order_channel_allows(method: &str, path: &str) -> bool {
    if !ORDER_CHANNEL_PREFIXES.iter().any(|p| under(path, p)) {
        return false;
    }
    // Privacy (scope v1.1 §2.3): a public QR/kiosk identity must not be able
    // to enumerate other customers' orders — only create one, or read the
    // specific order it created (/orders/{id}).
    if path == "/orders" && method.eq_ignore_ascii_case("GET") {
        return false;
    }
    // Payment is cashier-only; the channel can never pay or settle.
    if path.starts_with("/orders/")
        && path.ends_with("/payments")
        && !method.eq_ignore_ascii_case("GET")
    {
        return false;
    }
    // No order mutations after creation (items, submit, transfer, …) —
    // customer edits happen in the cart BEFORE the order is created, and
    // status changes are kitchen-side. POST is allowed ONLY on /orders
    // (creation); every deeper POST is denied — there is no polling
    // exception, so a future route whose path merely CONTAINS "/status"
    // can never silently reopen mutations for these channels.
    if path != "/orders" && method.eq_ignore_ascii_case("POST") {
        return false;
    }
    // Reports/exports and admin routes are excluded by the prefix list.
    true
}

/// Read-only routes a customer display may call.
const DISPLAY_GET_PREFIXES: &[&str] = &["/orders", "/tables", "/auth", "/system/health", "/ws"];

/// Path as seen by the protected router, without the `/api/v1` mount prefix.
fn normalized(path: &str) -> &str {
    let path = path.strip_prefix("/api/v1").unwrap_or(path);
    if path.is_empty() {
        "/"
    } else {
        path
    }
}

/// True when `path` matches `prefix` at a path-segment boundary.
fn under(path: &str, prefix: &str) -> bool {
    path == prefix || path.starts_with(&format!("{prefix}/"))
}

/// Decision function (pure, unit-tested).
pub fn allows(app_type: Option<&str>, method: &str, path: &str) -> bool {
    let path = normalized(path);
    match app_type {
        // A session without a device predates the gate; permissions still apply.
        None => true,
        Some("kds") => KDS_PREFIXES.iter().any(|p| under(path, p)),
        Some("qr") | Some("kiosk") => order_channel_allows(method, path),
        Some("customer_display") => {
            method.eq_ignore_ascii_case("GET")
                && DISPLAY_GET_PREFIXES.iter().any(|p| under(path, p))
        }
        Some(_) => true,
    }
}

/// Enforce the boundary inside the auth middleware (403 on a mismatch).
pub fn enforce(app_type: Option<&str>, method: &str, path: &str) -> ApiResult<()> {
    if allows(app_type, method, path) {
        Ok(())
    } else {
        Err(ApiError::Forbidden(format!(
            "device app type '{}' may not call {} {}",
            app_type.unwrap_or("unknown"),
            method,
            normalized(path)
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrestricted_types_keep_permission_based_access() {
        for app in ["admin", "pos", "waiter", "reports"] {
            assert!(allows(Some(app), "GET", "/api/v1/users"), "{app}");
            assert!(allows(Some(app), "POST", "/ledger/entries"), "{app}");
        }
        assert!(allows(None, "GET", "/users"));
    }

    #[test]
    fn kds_is_limited_to_kitchen_routes() {
        assert!(allows(Some("kds"), "GET", "/api/v1/kds/tickets"));
        assert!(allows(Some("kds"), "POST", "/kds/tickets/1/status"));
        assert!(allows(Some("kds"), "GET", "/api/v1/auth/session"));
        assert!(!allows(Some("kds"), "GET", "/api/v1/users"));
        assert!(!allows(Some("kds"), "GET", "/api/v1/kdsx"));
        assert!(!allows(Some("kds"), "POST", "/api/v1/ledger/entries"));
    }

    #[test]
    fn order_channels_can_order_but_not_list_or_pay() {
        for app in ["qr", "kiosk"] {
            // menu + order creation + own-order read-back
            assert!(allows(Some(app), "GET", "/api/v1/products"));
            assert!(allows(Some(app), "GET", "/api/v1/categories"));
            assert!(allows(Some(app), "GET", "/api/v1/products/9/modifiers"));
            assert!(allows(Some(app), "POST", "/api/v1/orders"));
            assert!(allows(Some(app), "GET", "/api/v1/orders/9"));
            assert!(allows(Some(app), "GET", "/api/v1/auth/session"));
            // privacy: no listing of other customers' orders
            assert!(!allows(Some(app), "GET", "/api/v1/orders"));
            // payment is cashier-only
            assert!(!allows(Some(app), "POST", "/api/v1/orders/9/payments"));
            // no post-creation mutations
            assert!(!allows(Some(app), "POST", "/api/v1/orders/9/items"));
            assert!(!allows(Some(app), "POST", "/api/v1/orders/9/submit"));
            // status is kitchen-side: no POST on the polling path or any
            // variant — regression guard for the removed "/status" carve-out
            // (a past exception let POST through any path CONTAINING it)
            assert!(!allows(Some(app), "POST", "/api/v1/orders/9/status"));
            assert!(!allows(
                Some(app),
                "POST",
                "/api/v1/orders/9/status/anything"
            ));
            assert!(!allows(
                Some(app),
                "POST",
                "/api/v1/orders/9/status-history"
            ));
            // no admin routes
            assert!(!allows(Some(app), "GET", "/api/v1/users"));
            assert!(!allows(Some(app), "POST", "/api/v1/ledger/entries"));
            assert!(!allows(Some(app), "GET", "/api/v1/reports/export"));
        }
    }

    #[test]
    fn customer_display_is_read_only() {
        assert!(allows(Some("customer_display"), "GET", "/api/v1/orders/9"));
        assert!(allows(Some("customer_display"), "GET", "/api/v1/tables"));
        assert!(!allows(
            Some("customer_display"),
            "POST",
            "/api/v1/orders/9/items"
        ));
        assert!(!allows(Some("customer_display"), "GET", "/api/v1/users"));
    }
}
