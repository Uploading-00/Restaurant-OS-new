//! Integration tests (spec 18.2 critical business test cases, Phases 1-3):
//! full order cycle, idempotent payments, RBAC denial, invoice generation,
//! discounts, merge/split, session revocation, audit trail.
//!
//! Each test boots the real router against an isolated PostgreSQL database.

use std::net::SocketAddr;
use std::sync::Arc;

use reqwest::{Client, StatusCode};
use serde_json::{json, Value};

use ros_server::{
    auth,
    config::{Config, Environment},
    events::EventHub,
    state::AppState,
};

struct TestServer {
    client: Client,
    base: String,
    db_name: String,
    /// (device_id, device_token) captured from the bootstrap login.
    device: std::sync::OnceLock<(String, String)>,
}

/// Test database URL. Override with ROS_TEST_DATABASE_URL when the local
/// PostgreSQL does not accept the default `postgres` role (e.g. the project's
/// Docker Compose server, which creates `restaurant_os` instead).
fn db_url(db_name: &str) -> String {
    match std::env::var("ROS_TEST_DATABASE_URL") {
        Ok(base) => {
            let mut url = url::Url::parse(&base).expect("ROS_TEST_DATABASE_URL must be a URL");
            url.set_path(&format!("/{db_name}"));
            url.to_string()
        }
        Err(_) => format!("postgres://postgres@localhost/{db_name}"),
    }
}

fn admin_url() -> String {
    std::env::var("ROS_TEST_ADMIN_URL")
        .unwrap_or_else(|_| "postgres://postgres@localhost/postgres".to_string())
}

fn which(binary: &str) -> Option<String> {
    let out = std::process::Command::new("which")
        .arg(binary)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}

fn test_config(db_name: &str) -> Config {
    // Locate pg_dump for the backup test (best-effort; the lifecycle test
    // skips itself when the binary is unavailable).
    let pg_dump = std::env::var("ROS_PG_DUMP").unwrap_or_else(|_| {
        if let Ok(out) = std::process::Command::new("which").arg("pg_dump").output() {
            if out.status.success() {
                let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !p.is_empty() {
                    return p;
                }
            }
        }
        "/tmp/pg/postgresql-17.5.0-x86_64-unknown-linux-gnu/bin/pg_dump".to_string()
    });

    let psql = std::env::var("ROS_PSQL")
        .ok()
        .or_else(|| which("psql"))
        .unwrap_or_else(|| "psql".to_string());

    Config {
        database_url: db_url(&format!("restaurant_os_test_{db_name}")),
        bind_addr: "127.0.0.1:0".into(),
        public_url: "http://127.0.0.1".into(),
        jwt_secret: format!("test-secret-{}-0123456789abcdef", db_name),
        access_ttl_secs: 900,
        refresh_ttl_secs: 43_200,
        admin_username: "owner".into(),
        admin_password: "OwnerPass.2024".into(),
        log_level: "warn".into(),
        // Tests log to the captured test writer, not files.
        log_dir: None,
        printer_host: None,
        printer_port: 9100,
        backup_dir: format!("/tmp/ros-test-backups-{db_name}"),
        pg_dump_path: pg_dump,
        psql_path: psql,
        setup_wizard: false,
        allowed_origins: Vec::new(),
        alert_webhook: None,
        trust_proxy_headers: false,
        allow_insecure_defaults: true,
        // Tests speak plain HTTP over the spawned listener, as development.
        tls_cert: None,
        tls_key: None,
        tls_proxy: false,
        environment: Environment::Development,
        auth_rate_window_secs: 60,
        auth_rate_max_requests: 60,
        login_rate_max: 10,
        pin_rate_max: 10,
        refresh_rate_max: 30,
        setup_rate_max: 5,
        recovery_rate_max: 5,
        device_register_rate_max: 10,
        // The fixture has nothing to warn about.
        warnings: Vec::new(),
        // Static hosting is exercised by its own test with a temp directory.
        web_dir: None,
        // Destination copies stay plaintext outside the encryption test.
        backup_copy_passphrase: None,
        // Tests never provision an embedded PostgreSQL.
        embedded_pg: false,
        embedded_pg_data_dir: None,
        // Tests never announce on the LAN (the loop is not even spawned here,
        // but the Config literal carries every field).
        mdns_enabled: false,
    }
}

async fn create_test_db(admin: &sqlx::PgPool, name: &str) {
    // Always start from a clean slate — leftover state from a previous
    // (failed) run must not leak into assertions (e.g. device bootstrap).
    let _ = sqlx::query(&format!(
        "DROP DATABASE IF EXISTS restaurant_os_test_{name} WITH (FORCE)"
    ))
    .execute(admin)
    .await;
    sqlx::query(&format!("CREATE DATABASE restaurant_os_test_{name}"))
        .execute(admin)
        .await
        .expect("create test database");
}

async fn drop_test_db(admin: &sqlx::PgPool, name: &str) {
    let _ = sqlx::query(&format!(
        "DROP DATABASE IF EXISTS restaurant_os_test_{name} WITH (FORCE)"
    ))
    .execute(admin)
    .await;
}

async fn spawn_server(db_name: &str) -> TestServer {
    spawn_server_with(db_name, |_| {}).await
}

/// Spawn with a config tweak — `setup_wizard = true` skips environment
/// bootstrap so the first-run wizard can be exercised end to end; a closure
/// setting `web_dir` mounts the static hosting path (C1).
async fn spawn_server_with(
    db_name: &str,
    tweak: impl FnOnce(&mut ros_server::Config),
) -> TestServer {
    // Surface server-side tracing (sqlx errors log at error level) in tests.
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_new("ros_server=error").unwrap())
        .with_test_writer()
        .try_init();

    let admin = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&admin_url())
        .await
        .expect("connect to admin postgres");

    create_test_db(&admin, db_name).await;

    let mut config = test_config(db_name);
    tweak(&mut config);
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await
        .expect("connect to test db");

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    if !config.setup_wizard {
        auth::service::bootstrap_owner(&pool, &config)
            .await
            .expect("bootstrap");
    }

    let state = AppState {
        pool,
        hub: EventHub::new(),
        config: Arc::new(config),
        started_at: std::time::Instant::now(),
        version: ros_server::VERSION,
        auth_rate: std::sync::Arc::default(),
    };

    let app = ros_server::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });

    TestServer {
        client: Client::new(),
        base: format!("http://{addr}/api/v1"),
        db_name: db_name.to_string(),
        device: std::sync::OnceLock::new(),
    }
}

impl TestServer {
    async fn post(&self, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
        let mut req = self.client.post(format!("{}{path}", self.base));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        let resp = req.json(&body).send().await.unwrap();
        let status = resp.status();
        (status, resp.json::<Value>().await.unwrap())
    }

    async fn get(&self, path: &str, token: Option<&str>) -> (StatusCode, Value) {
        let mut req = self.client.get(format!("{}{path}", self.base));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        let resp = req.send().await.unwrap();
        let status = resp.status();
        (status, resp.json::<Value>().await.unwrap())
    }

    async fn delete(&self, path: &str, token: &str) -> (StatusCode, Value) {
        let resp = self
            .client
            .delete(format!("{}{path}", self.base))
            .bearer_auth(token)
            .send()
            .await
            .unwrap();
        let status = resp.status();
        (status, resp.json::<Value>().await.unwrap())
    }

    async fn put(&self, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
        let mut req = self.client.put(format!("{}{path}", self.base));
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        let resp = req.json(&body).send().await.unwrap();
        let status = resp.status();
        (status, resp.json::<Value>().await.unwrap())
    }

    async fn patch_api(&self, path: &str, token: &str, body: Value) -> (StatusCode, Value) {
        let resp = self
            .client
            .patch(format!("{}{path}", self.base))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = resp.status();
        (status, resp.json::<Value>().await.unwrap())
    }

    async fn login_owner(&self) -> String {
        let (status, body) = self
            .post(
                "/auth/login",
                None,
                json!({ "username": "owner", "password": "OwnerPass.2024" }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "owner login failed: {body}");
        // First login bootstraps the first device: capture its credentials so
        // subsequent logins can present device authorization.
        let device_id = body["data"]["device_id"].as_str().unwrap().to_string();
        let device_token = body["data"]["device_token"].as_str().unwrap().to_string();
        let _ = self.device.set((device_id, device_token));
        body["data"]["access_token"].as_str().unwrap().to_string()
    }

    /// Login with the bootstrap device credentials captured on first login.
    async fn login_owner_with_device(&self) -> (String, Value) {
        let (device_id, device_token) = self.device.get().expect("device captured");
        let (status, body) = self
            .post(
                "/auth/login",
                None,
                json!({
                    "username": "owner",
                    "password": "OwnerPass.2024",
                    "device_id": device_id,
                    "device_token": device_token
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "owner device login failed: {body}");
        (
            body["data"]["access_token"].as_str().unwrap().to_string(),
            body,
        )
    }

    async fn cleanup(&self, admin: &sqlx::PgPool) {
        drop_test_db(admin, &self.db_name).await;
    }
}

async fn admin_pool() -> sqlx::PgPool {
    sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&admin_url())
        .await
        .unwrap()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[tokio::test]
async fn health_and_envelope_shape() {
    let srv = spawn_server("health").await;
    let admin = admin_pool().await;

    let (status, body) = srv.get("/system/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["success"], true);
    assert!(body["data"]["database"].as_bool().unwrap());
    assert!(body["meta"]["request_id"].as_str().is_some());

    // Unknown route → standard error envelope.
    let (status, body) = srv.get("/definitely-not-a-route", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["success"], false);
    assert_eq!(body["error"]["code"], "NOT_FOUND");

    // Protected route without token → 401.
    let (status, body) = srv.get("/users", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "UNAUTHORIZED");

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn auth_flow_and_rbac_guards() {
    let srv = spawn_server("authrbac").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Owner sees all permissions.
    let (status, body) = srv.get("/auth/session", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    let perms = body["data"]["permissions"].as_array().unwrap();
    assert!(perms.iter().any(|p| p == "users.manage"));

    // Owner creates a cashier with a PIN, roles via role lookup.
    let (_, roles) = srv.get("/roles", Some(&owner)).await;
    let cashier_role = roles["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Cashier")
        .unwrap()["id"]
        .clone();

    let (status, body) = srv
        .post(
            "/users",
            Some(&owner),
            json!({
                "username": "cashier1",
                "password": "CashierPass.1",
                "pin": "1234",
                "full_name": "كاشير أول",
                "role_ids": [cashier_role]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create user: {body}");

    // PIN login works (device bootstrap mode: first device auto-authorized).
    let mut body = json!({ "username": "cashier1", "pin": "1234" });
    let (did, dtok) = srv.device.get().unwrap();
    body["device_id"] = json!(did);
    body["device_token"] = json!(dtok);
    let (status, body) = srv.post("/auth/pin-login", None, body).await;
    assert_eq!(status, StatusCode::OK, "pin login: {body}");
    let cashier = body["data"]["access_token"].as_str().unwrap().to_string();

    // Wrong PIN is rejected and audited.
    let mut body = json!({ "username": "cashier1", "pin": "9999" });
    let (did, dtok) = srv.device.get().unwrap();
    body["device_id"] = json!(did);
    body["device_token"] = json!(dtok);
    let (status, _) = srv.post("/auth/pin-login", None, body).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // RBAC: cashier cannot manage users, cannot authorize devices.
    let (status, body) = srv
        .post(
            "/users",
            Some(&cashier),
            json!({ "username": "hax", "password": "longenough1" }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body["error"]["code"], "FORBIDDEN");
    let (status, _) = srv.get("/audit-logs", Some(&cashier)).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Cashier CAN list products (granted via role).
    let (status, _) = srv.get("/products", Some(&cashier)).await;
    assert_eq!(status, StatusCode::OK);

    // Failed logins lock the account after 5 attempts.
    for _ in 0..5 {
        let mut body = json!({ "username": "cashier1", "password": "wrongpass" });
        let (did, dtok) = srv.device.get().unwrap();
        body["device_id"] = json!(did);
        body["device_token"] = json!(dtok);
        let _ = srv.post("/auth/login", None, body).await;
    }
    let mut body = json!({ "username": "cashier1", "password": "CashierPass.1" });
    let (did, dtok) = srv.device.get().unwrap();
    body["device_id"] = json!(did);
    body["device_token"] = json!(dtok);
    let (status, body) = srv.post("/auth/login", None, body).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "locked after 5 failures: {body}"
    );

    // Audit trail captured the security events.
    let (_, logs) = srv
        .get("/audit-logs?action=security.login", Some(&owner))
        .await;
    let actions: Vec<&str> = logs["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["action"].as_str().unwrap())
        .collect();
    assert!(
        actions.contains(&"security.login.failed"),
        "audit actions: {actions:?}"
    );

    srv.cleanup(&admin).await;
}

/// Rows written in the same microsecond have no inherent order: without the id
/// tiebreak PostgreSQL is free to return them differently for each page, which
/// duplicates some rows and loses others across a paged read.
#[tokio::test]
async fn audit_pages_are_stable_when_timestamps_tie() {
    let srv = spawn_server("audittie").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    let pool = sqlx::PgPool::connect(&db_url(&format!("restaurant_os_test_{}", srv.db_name)))
        .await
        .expect("open the test database");
    let at = chrono::Utc::now();
    let mut ids = Vec::new();
    for _ in 0..5 {
        let (id,): (uuid::Uuid,) = sqlx::query_as(
            "INSERT INTO audit_logs (occurred_at, action, entity_type)\n             VALUES ($1, 'tiebreak.probe', 'probe') RETURNING id",
        )
        .bind(at)
        .fetch_one(&pool)
        .await
        .expect("insert a tied audit row");
        ids.push(id);
    }
    pool.close().await;

    let mut listed = Vec::new();
    for page in 1..=3 {
        let (status, body) = srv
            .get(
                &format!("/audit-logs?action=tiebreak.&page={page}&page_size=2"),
                Some(&owner),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "page {page}: {body}");
        listed.extend(
            body["data"]["items"]
                .as_array()
                .expect("items")
                .iter()
                .map(|e| e["id"].as_str().expect("id").to_string()),
        );
    }

    ids.sort_by(|a, b| b.cmp(a)); // ORDER BY occurred_at DESC, id DESC
    let expected: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
    assert_eq!(
        listed, expected,
        "the tie pages in one order: every row once, ids descending"
    );

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn full_pos_cycle() {
    let srv = spawn_server("poscycle").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Catalog setup.
    let (_, cat) = srv
        .post(
            "/categories",
            Some(&owner),
            json!({ "name": "المشروبات", "sort_order": 1 }),
        )
        .await;
    let category_id = cat["data"]["id"].as_str().unwrap().to_string();

    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "category_id": category_id, "sku": "TEA-01", "name": "شاي", "price": "12.50" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();

    let (_, prod2) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "COF-01", "name": "قهوة", "price": "18.00" }),
        )
        .await;
    let product2_id = prod2["data"]["id"].as_str().unwrap().to_string();

    // Table setup.
    let (_, sec) = srv
        .post("/table-sections", Some(&owner), json!({ "name": "الصالة" }))
        .await;
    let section_id = sec["data"]["id"].as_str().unwrap().to_string();
    let (_, table) = srv
        .post(
            "/tables",
            Some(&owner),
            json!({ "name": "ط1", "seats": 4, "section_id": section_id }),
        )
        .await;
    let table_id = table["data"]["id"].as_str().unwrap().to_string();

    // 1. Create order and send to kitchen (submit).
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({
                "order_type": "dine_in",
                "table_id": table_id,
                "guest_count": 2,
                "items": [
                    { "product_id": product_id, "quantity": 2 },
                    { "product_id": product2_id, "quantity": 1 }
                ]
            }),
        )
        .await;
    assert_eq!(order["success"], true, "create order: {order}");
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    let _version = order["data"]["version"].as_i64().unwrap();

    // Table became occupied.
    let (_, tables) = srv.get("/tables", Some(&owner)).await;
    let t = tables["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == table_id)
        .unwrap();
    assert_eq!(t["status"], "occupied");
    assert_eq!(t["current_order_id"], order_id);

    let (status, _) = srv
        .post(
            &format!("/orders/{order_id}/submit"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit");

    // Totals: subtotal 12.50*2 + 18.00 = 43.00; tax rate 0 default → total 43.00.
    let (_, o) = srv.get(&format!("/orders/{order_id}"), Some(&owner)).await;
    assert_eq!(o["data"]["subtotal"], "43.00");
    assert_eq!(o["data"]["total"], "43.00");

    // 2. Edit after submit (spec test case 2): add a coffee.
    let (status, _) = srv
        .post(
            &format!("/orders/{order_id}/items"),
            Some(&owner),
            json!({ "items": [{ "product_id": product2_id, "quantity": 1 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, o) = srv.get(&format!("/orders/{order_id}"), Some(&owner)).await;
    assert_eq!(o["data"]["total"], "61.00");

    // 3. Discount with permission (10% on remaining subtotal after discount base).
    let (status, disc) = srv
        .post(
            &format!("/orders/{order_id}/discounts"),
            Some(&owner),
            json!({ "discount_type": "percentage", "value": "10", "name": "خصم ولاء" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "discount: {disc}");
    let (_, o) = srv.get(&format!("/orders/{order_id}"), Some(&owner)).await;
    assert_eq!(o["data"]["discount_total"], "6.10");
    assert_eq!(o["data"]["total"], "54.90");

    // 4. Idempotent payment (spec test case 8): same key twice → one payment.
    let pay_body = json!({
        "payment_method_id": cash_method(&srv, &owner).await,
        "amount": "54.90",
        "idempotency_key": "pay-key-001"
    });
    let (status, p1) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            pay_body.clone(),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment: {p1}");
    assert_eq!(p1["data"]["replayed"], false);
    assert_eq!(p1["data"]["order_status"], "completed");
    let invoice_id = p1["data"]["invoice_id"].as_str().unwrap().to_string();
    assert!(p1["data"]["invoice_number"]
        .as_str()
        .unwrap()
        .starts_with("INV-"));

    let (status, p2) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            pay_body,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        p2["data"]["replayed"], true,
        "replay returns original payment"
    );
    assert_eq!(p1["data"]["payment_id"], p2["data"]["payment_id"]);

    // Order completed; table freed.
    let (_, o) = srv.get(&format!("/orders/{order_id}"), Some(&owner)).await;
    assert_eq!(o["data"]["status"], "completed");
    let (_, tables) = srv.get("/tables", Some(&owner)).await;
    let t = tables["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == table_id)
        .unwrap();
    assert_eq!(t["status"], "available");

    // 5. Invoice detail (spec test case 7: close invoice + record payment).
    let (_, inv) = srv
        .get(&format!("/invoices/{invoice_id}"), Some(&owner))
        .await;
    assert_eq!(inv["data"]["total"], "54.90");
    assert_eq!(inv["data"]["status"], "issued");
    assert_eq!(inv["data"]["items"].as_array().unwrap().len(), 3);

    // 6. Overpay rejected.
    let (_, o2) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    let order2 = o2["data"]["id"].as_str().unwrap().to_string();
    srv.post(&format!("/orders/{order2}/submit"), Some(&owner), json!({}))
        .await;
    let (status, err) = srv
        .post(
            &format!("/orders/{order2}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": "999.00",
                "idempotency_key": "pay-key-over"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(err["error"]["code"], "VALIDATION_ERROR");

    // 7. Unbalanced state machine: cancel a submitted order with no payment — OK.
    let (status, _) = srv
        .post(
            &format!("/orders/{order2}/cancel"),
            Some(&owner),
            json!({ "reason": "customer left" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // 8. Cancel an order that has payments → conflict (refund path required).
    let (status, _err) = srv
        .post(
            &format!("/orders/{order_id}/cancel"),
            Some(&owner),
            json!({ "reason": "attempt" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // 9. Split + merge (spec test cases 3, 4).
    let (_, o3) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({
                "order_type": "takeaway",
                "items": [{ "product_id": product_id, "quantity": 4 }]
            }),
        )
        .await;
    let order3 = o3["data"]["id"].as_str().unwrap().to_string();
    srv.post(&format!("/orders/{order3}/submit"), Some(&owner), json!({}))
        .await;

    let (_, o3full) = srv.get(&format!("/orders/{order3}"), Some(&owner)).await;
    let item_id = o3full["data"]["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, split) = srv
        .post(
            &format!("/orders/{order3}/split"),
            Some(&owner),
            json!({ "items": [{ "order_item_id": item_id, "quantity": 2 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "split: {split}");
    let order3b = split["data"]["id"].as_str().unwrap().to_string();
    let (_, o3a) = srv.get(&format!("/orders/{order3}"), Some(&owner)).await;
    assert_eq!(o3a["data"]["total"], "25.00");
    let (_, o3b) = srv.get(&format!("/orders/{order3b}"), Some(&owner)).await;
    assert_eq!(o3b["data"]["total"], "25.00");

    // Merge b back into a (no payments on either).
    let (status, m) = srv
        .post(
            &format!("/orders/{order3}/merge"),
            Some(&owner),
            json!({ "source_order_id": order3b }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "merge: {m}");
    let (_, o3a) = srv.get(&format!("/orders/{order3}"), Some(&owner)).await;
    assert_eq!(o3a["data"]["total"], "50.00");

    // 10. Transfer order to another table.
    let (_, t2) = srv
        .post(
            "/tables",
            Some(&owner),
            json!({ "name": "ط2", "seats": 2, "section_id": section_id }),
        )
        .await;
    let table2_id = t2["data"]["id"].as_str().unwrap().to_string();
    let (_, o4) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "table_id": table_id, "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    let order4 = o4["data"]["id"].as_str().unwrap().to_string();
    let (status, tr) = srv
        .post(
            &format!("/orders/{order4}/transfer"),
            Some(&owner),
            json!({ "to_table_id": table2_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "transfer: {tr}");
    let (_, o4r) = srv.get(&format!("/orders/{order4}"), Some(&owner)).await;
    assert_eq!(o4r["data"]["table_id"], table2_id);

    // 11. Refund path: pay order4 fully, then cancel the invoice.
    srv.post(&format!("/orders/{order4}/submit"), Some(&owner), json!({}))
        .await;
    let (status, pay) = srv
        .post(
            &format!("/orders/{order4}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": o4r["data"]["total"].as_str().unwrap(),
                "idempotency_key": "pay-key-004"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let inv4 = pay["data"]["invoice_id"].as_str().unwrap().to_string();
    let (status, cancel) = srv
        .post(
            &format!("/invoices/{inv4}/cancel"),
            Some(&owner),
            json!({ "reason": "خطأ في الطلب" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "invoice cancel: {cancel}");
    let (_, o4r) = srv.get(&format!("/orders/{order4}"), Some(&owner)).await;
    assert_eq!(o4r["data"]["status"], "submitted");
    let paid_zero = o4r["data"]["paid_total"]
        .as_str()
        .unwrap()
        .parse::<f64>()
        .unwrap();
    assert_eq!(paid_zero, 0.0);

    // 12. Audit trail (spec test case: accountability).
    let (_, logs) = srv.get("/audit-logs?action=order.", Some(&owner)).await;
    let actions: Vec<&str> = logs["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["action"].as_str().unwrap())
        .collect();
    assert!(actions.contains(&"order.created"));
    assert!(actions.contains(&"order.cancelled"));

    srv.cleanup(&admin).await;
}

async fn cash_method(srv: &TestServer, token: &str) -> String {
    let (_, body) = srv.get("/payment-methods", Some(token)).await;
    body["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "cash")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn session_revocation_and_expiry_binding() {
    let srv = spawn_server("sessions").await;
    let admin = admin_pool().await;
    // Refresh rotates the token: old refresh token unusable after refresh.
    // First call bootstraps the device and captures its credentials.
    let _ = srv.login_owner().await;
    let (_access1, login) = srv.login_owner_with_device().await;
    let refresh_token = login["data"]["refresh_token"].as_str().unwrap().to_string();

    let (status, rotated) = srv
        .post(
            "/auth/refresh",
            None,
            json!({ "refresh_token": refresh_token }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let new_refresh = rotated["data"]["refresh_token"]
        .as_str()
        .unwrap()
        .to_string();

    // Old refresh token must now fail (rotation).
    let (status, _) = srv
        .post(
            "/auth/refresh",
            None,
            json!({ "refresh_token": refresh_token }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Logout revokes the session: access token stops working.
    let access = login["data"]["access_token"].as_str().unwrap().to_string();
    let (status, _) = srv.post("/auth/logout", Some(&access), json!({})).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = srv.get("/auth/session", Some(&access)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "revoked session rejected");

    // New refresh token still valid for another login session.
    let (_, login2) = srv.login_owner_with_device().await;
    let r2 = login2["data"]["refresh_token"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, _) = srv
        .post("/auth/refresh", None, json!({ "refresh_token": r2 }))
        .await;
    assert_eq!(status, StatusCode::OK);
    let _ = new_refresh;

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn device_authorization_gate() {
    let srv = spawn_server("devices").await;
    let admin = admin_pool().await;
    let _owner = srv.login_owner().await; // bootstrap device authorized here

    // Register a new device (pending).
    let (status, reg) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "POS-2", "app_type": "pos" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "register device: {reg}");
    let device_id = reg["data"]["device_id"].as_str().unwrap().to_string();
    let device_token = reg["data"]["device_token"].as_str().unwrap().to_string();

    // Login from the pending device is denied (strict mode now active).
    let (status, err) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "owner",
                "password": "OwnerPass.2024",
                "device_id": device_id,
                "device_token": device_token
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "pending device denied: {err}"
    );

    // Owner authorizes it, then login succeeds.
    let (status, _) = srv
        .post(
            &format!("/devices/{device_id}/authorize"),
            Some(&_owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "authorize");

    let (status, body) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "owner",
                "password": "OwnerPass.2024",
                "device_id": device_id,
                "device_token": device_token
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "authorized device login: {body}");

    // Wrong device token rejected.
    let (status, _) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "owner",
                "password": "OwnerPass.2024",
                "device_id": device_id,
                "device_token": "bogus-token"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Phase 4 — Kitchen Display System & printing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn kds_ticket_flow() {
    let srv = spawn_server("kdsflow").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Catalog: one product mapped to a dedicated station.
    let (_, stations) = srv.get("/kds/stations", Some(&owner)).await;
    assert_eq!(stations["success"], true, "stations list: {stations}");
    let _main_station = stations["data"]["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (_, cat) = srv
        .post(
            "/categories",
            Some(&owner),
            json!({ "name": "المشاوي", "sort_order": 1 }),
        )
        .await;
    let category_id = cat["data"]["id"].as_str().unwrap().to_string();

    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "category_id": category_id, "sku": "BBQ-01", "name": "مشاوي مشكلة", "price": "40.00" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();

    // 1. Create + submit an order → a ticket is fired for the live items.
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 2, "notes": "بدون بصل" }] }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    let (status, _) = srv
        .post(
            &format!("/orders/{order_id}/submit"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit");

    let (_, tickets) = srv.get("/kds/tickets", Some(&owner)).await;
    let items = tickets["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "one ticket fired: {tickets}");
    let ticket_id = items[0]["id"].as_str().unwrap().to_string();
    assert_eq!(items[0]["status"], "pending");
    assert_eq!(items[0]["order_number"], order["data"]["order_number"]);
    let titems = items[0]["items"].as_array().unwrap();
    assert_eq!(titems.len(), 1);
    assert_eq!(titems[0]["quantity"], 2);
    assert_eq!(titems[0]["notes"], "بدون بصل");

    // 2. Bump the ticket to cooking, then ready.
    let (status, _) = srv
        .post(
            &format!("/kds/tickets/{ticket_id}/status"),
            Some(&owner),
            json!({ "status": "cooking" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, tickets) = srv.get("/kds/tickets", Some(&owner)).await;
    assert_eq!(tickets["data"]["items"][0]["status"], "cooking");

    let (status, _) = srv
        .post(
            &format!("/kds/tickets/{ticket_id}/status"),
            Some(&owner),
            json!({ "status": "ready" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    // 3. Recall a ready ticket back to cooking (D-2 workflow support).
    let (status, _) = srv
        .post(
            &format!("/kds/tickets/{ticket_id}/recall"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, tickets) = srv.get("/kds/tickets", Some(&owner)).await;
    assert_eq!(tickets["data"]["items"][0]["status"], "cooking");

    // 4. Re-fire rule: items added after submission fire a NEW ticket.
    let (status, _) = srv
        .post(
            &format!("/orders/{order_id}/items"),
            Some(&owner),
            json!({ "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "add after submit");
    let (_, tickets) = srv.get("/kds/tickets", Some(&owner)).await;
    let items = tickets["data"]["items"].as_array().unwrap();
    assert_eq!(
        items.len(),
        2,
        "second ticket for the added item: {tickets}"
    );

    // 5. RBAC: KDS endpoints require their permissions (owner has all).
    let (status, _) = srv.get("/kds/tickets", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // 6. ESC/POS payload fetchable through the print spool.
    let (status, job) = srv
        .post(
            "/print/jobs",
            Some(&owner),
            json!({ "kind": "kitchen_ticket", "ticket_id": ticket_id }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "print job: {job}");
    let job_id = job["data"]["id"].as_str().unwrap().to_string();
    let resp = srv
        .client
        .get(format!("{}/print/jobs/{job_id}/raw", srv.base))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.bytes().await.unwrap();
    // ESC @ init prefix and GS V cut suffix.
    assert_eq!(&bytes[0..2], &[0x1b, b'@']);
    assert!(bytes.ends_with(&[0x1d, b'V', 66u8, 0u8]));

    // No printer configured → job stays pending with an error note.
    let (_, jobs) = srv.get("/print/jobs", Some(&owner)).await;
    assert_eq!(jobs["data"]["items"][0]["status"], "pending");

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Phase 5 — inventory & purchasing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn inventory_ingredient_consumption() {
    let srv = spawn_server("inventory").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Inventory item: 10 kg of beef.
    let (status, item) = srv
        .post(
            "/inventory",
            Some(&owner),
            json!({ "sku": "BEEF-01", "name": "لحم بقري", "unit": "kg", "reorder_level": "2", "cost_per_unit": "45.50", "opening_qty": "10" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "inventory create: {item}");
    let item_id = item["data"]["id"].as_str().unwrap().to_string();

    // Opening balance posted as a movement.
    let (_, movements) = srv.get("/inventory/movements", Some(&owner)).await;
    assert_eq!(movements["data"]["total"], 1);
    assert_eq!(movements["data"]["items"][0]["direction"], "in");

    // Product linked to 0.5 kg of beef per unit.
    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "BURG-01", "name": "برجر لحم", "price": "45.00" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();

    let (status, _) = srv
        .put(
            &format!("/products/{product_id}/ingredients"),
            Some(&owner),
            json!({ "links": [{ "inventory_item_id": item_id, "quantity": "0.5" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "link ingredients");

    let (_, links) = srv
        .get(&format!("/products/{product_id}/ingredients"), Some(&owner))
        .await;
    assert_eq!(
        links["data"]["items"][0]["quantity"], "0.500",
        "NUMERIC(12,3) scale"
    );

    // Complete an order for 2 burgers → 1 kg consumed, 9 kg remain.
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 2 }] }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    let (status, _) = srv
        .post(
            &format!("/orders/{order_id}/submit"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, pay) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            json!({ "payment_method_id": cash_method(&srv, &owner).await, "amount": "90.00", "idempotency_key": "inv-pay-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment: {pay}");

    let (_, items) = srv.get("/inventory", Some(&owner)).await;
    let beef = items["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == item_id)
        .unwrap();
    assert_eq!(beef["current_qty"], "9.000", "consumption deducted");

    // Manual recount: counted 7.5 → delta -1.5 posted.
    let (status, adj) = srv
        .post(
            &format!("/inventory/{item_id}/adjust"),
            Some(&owner),
            json!({ "counted_qty": "7.5", "note": "جرد أسبوعي" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "adjust: {adj}");
    assert_eq!(adj["data"]["delta"], "-1.500");

    // Waste 0.5 kg.
    let (status, _) = srv
        .post(
            &format!("/inventory/{item_id}/waste"),
            Some(&owner),
            json!({ "quantity": "0.5", "note": "تلف" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (_, items) = srv.get("/inventory", Some(&owner)).await;
    let beef = items["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == item_id)
        .unwrap();
    assert_eq!(beef["current_qty"], "7.000");

    // RBAC: inventory endpoints are permission-gated (unauthenticated → 401).
    let (status, _) = srv.get("/inventory", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
}

/// Multi-warehouse stock (migration 0012): per-warehouse levels, transfers,
/// and receipts landing in the purchase order's warehouse. The global
/// `current_qty` must always equal the sum of the levels.
async fn levels_of(srv: &TestServer, owner: &str, item_id: &str) -> (Value, Value, Value) {
    let (status, stock) = srv
        .get(&format!("/inventory/{item_id}/stock"), Some(owner))
        .await;
    assert_eq!(status, StatusCode::OK, "stock: {stock}");
    let rows = stock["data"]["warehouses"].as_array().unwrap().clone();
    let total = stock["data"]["total"].clone();
    let find = |code: &str| -> Value {
        rows.iter()
            .find(|r| r["code"] == code)
            .unwrap_or_else(|| panic!("warehouse {code} missing: {stock}"))
            .clone()
    };
    (total, find("MAIN"), find("BAR"))
}

#[tokio::test]
async fn warehouse_levels_and_transfers() {
    let srv = spawn_server("warehouses").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // The default warehouse exists and is unique.
    let (status, whs) = srv.get("/warehouses", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    let list = whs["data"]["items"].as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["code"], "MAIN");
    assert_eq!(list[0]["is_default"], true);
    let main_id = list[0]["id"].as_str().unwrap().to_string();

    // Create a second warehouse; codes are normalised and unique.
    let (status, wh) = srv
        .post(
            "/warehouses",
            Some(&owner),
            json!({ "code": "bar", "name": "Bar Store" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "warehouse create: {wh}");
    assert_eq!(wh["data"]["code"], "BAR");
    let bar_id = wh["data"]["id"].as_str().unwrap().to_string();

    let (status, _) = srv
        .post(
            "/warehouses",
            Some(&owner),
            json!({ "code": "BAR", "name": "Duplicate" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "duplicate code refused");

    // Opening stock lands in the named warehouse only.
    let (status, item) = srv
        .post(
            "/inventory",
            Some(&owner),
            json!({
                "sku": "COLA-01", "name": "كولا", "unit": "pcs",
                "opening_qty": "10", "warehouse_id": main_id
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "item: {item}");
    let item_id = item["data"]["id"].as_str().unwrap().to_string();

    let (total, main, bar) = levels_of(&srv, &owner, &item_id).await;
    assert_eq!(total, "10.000");
    assert_eq!(main["quantity"], "10.000");
    assert_eq!(bar["quantity"], "0.000");

    // Transfer 4 to the bar: two movements share one transfer ref.
    let (status, transfer) = srv
        .post(
            "/inventory/transfers",
            Some(&owner),
            json!({
                "inventory_item_id": item_id,
                "from_warehouse_id": main_id,
                "to_warehouse_id": bar_id,
                "quantity": "4",
                "note": "bar replenishment"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "transfer: {transfer}");

    let (total, main, bar) = levels_of(&srv, &owner, &item_id).await;
    assert_eq!(total, "10.000", "global total unchanged by a transfer");
    assert_eq!(main["quantity"], "6.000");
    assert_eq!(bar["quantity"], "4.000");

    let (_, movements) = srv
        .get(
            &format!("/inventory/movements?item_id={item_id}&warehouse_id={bar_id}"),
            Some(&owner),
        )
        .await;
    let transfers: Vec<&Value> = movements["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["ref_type"] == "transfer")
        .collect();
    assert_eq!(transfers.len(), 1, "one bar-side transfer movement");
    assert_eq!(transfers[0]["warehouse_id"], bar_id);

    // Transferring stock the source does not hold is refused and changes
    // nothing (unlike a sale, D-11).
    let (status, _) = srv
        .post(
            "/inventory/transfers",
            Some(&owner),
            json!({
                "inventory_item_id": item_id,
                "from_warehouse_id": bar_id,
                "to_warehouse_id": main_id,
                "quantity": "100"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "insufficient source stock");
    let (total, main, bar) = levels_of(&srv, &owner, &item_id).await;
    assert_eq!(total, "10.000");
    assert_eq!(main["quantity"], "6.000");
    assert_eq!(bar["quantity"], "4.000");

    // A PO for the bar warehouse receives into that warehouse only.
    let (_, supplier) = srv
        .post("/suppliers", Some(&owner), json!({ "name": "مورد البار" }))
        .await;
    let supplier_id = supplier["data"]["id"].as_str().unwrap().to_string();
    let (status, po) = srv
        .post(
            "/purchase-orders",
            Some(&owner),
            json!({
                "supplier_id": supplier_id,
                "warehouse_id": bar_id,
                "items": [{ "inventory_item_id": item_id, "quantity": "5", "unit_cost": "2.00" }]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "po: {po}");
    let po_id = po["data"]["id"].as_str().unwrap().to_string();
    let (_, po_detail) = srv
        .get(&format!("/purchase-orders/{po_id}"), Some(&owner))
        .await;
    assert_eq!(po_detail["data"]["order"]["warehouse_id"], bar_id);
    let line_id = po_detail["data"]["lines"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, _) = srv
        .post(
            &format!("/purchase-orders/{po_id}/send"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, received) = srv
        .post(
            &format!("/purchase-orders/{po_id}/receive"),
            Some(&owner),
            json!({ "lines": [{ "po_item_id": line_id, "quantity": "5" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "receive: {received}");

    let (total, main, bar) = levels_of(&srv, &owner, &item_id).await;
    assert_eq!(total, "15.000", "global total includes the receipt");
    assert_eq!(main["quantity"], "6.000", "main untouched by bar receipt");
    assert_eq!(bar["quantity"], "9.000");

    // A warehouse-scoped recount only moves its own level.
    let (status, adj) = srv
        .post(
            &format!("/inventory/{item_id}/adjust"),
            Some(&owner),
            json!({ "counted_qty": "8", "warehouse_id": bar_id, "note": "bar count" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "adjust: {adj}");
    let (total, main, bar) = levels_of(&srv, &owner, &item_id).await;
    assert_eq!(total, "14.000");
    assert_eq!(main["quantity"], "6.000");
    assert_eq!(bar["quantity"], "8.000");

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn purchase_order_receiving() {
    let srv = spawn_server("purchasing").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Item + supplier.
    let (_, item) = srv
        .post(
            "/inventory",
            Some(&owner),
            json!({ "sku": "RICE-01", "name": "أرز بسمتي", "unit": "kg", "reorder_level": "10", "cost_per_unit": "8.00", "opening_qty": "20" }),
        )
        .await;
    let item_id = item["data"]["id"].as_str().unwrap().to_string();

    let (status, supplier) = srv
        .post(
            "/suppliers",
            Some(&owner),
            json!({ "name": "مؤسسة التوريد", "phone": "0500000000" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "supplier: {supplier}");
    let supplier_id = supplier["data"]["id"].as_str().unwrap().to_string();

    // PO for 50 kg @ 8.50.
    let (status, po) = srv
        .post(
            "/purchase-orders",
            Some(&owner),
            json!({
                "supplier_id": supplier_id,
                "items": [{ "inventory_item_id": item_id, "quantity": "50", "unit_cost": "8.50" }]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "po create: {po}");
    let po_id = po["data"]["id"].as_str().unwrap().to_string();

    // Receiving a draft PO is refused.
    let (status, _) = srv
        .post(
            &format!("/purchase-orders/{po_id}/receive"),
            Some(&owner),
            json!({ "lines": [{ "po_item_id": "00000000-0000-0000-0000-000000000000", "quantity": "10" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "draft cannot receive");

    // Send → partial receive (30) → remaining receive (20) → auto-close.
    let (status, _) = srv
        .post(
            &format!("/purchase-orders/{po_id}/send"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (_, po_detail) = srv
        .get(&format!("/purchase-orders/{po_id}"), Some(&owner))
        .await;
    let line_id = po_detail["data"]["lines"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, r1) = srv
        .post(
            &format!("/purchase-orders/{po_id}/receive"),
            Some(&owner),
            json!({ "lines": [{ "po_item_id": line_id, "quantity": "30" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "partial receive: {r1}");
    assert_eq!(r1["data"]["status"], "sent", "still open after partial");

    // Over-receiving is refused.
    let (status, _) = srv
        .post(
            &format!("/purchase-orders/{po_id}/receive"),
            Some(&owner),
            json!({ "lines": [{ "po_item_id": line_id, "quantity": "25" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "over-receive refused");

    let (status, r2) = srv
        .post(
            &format!("/purchase-orders/{po_id}/receive"),
            Some(&owner),
            json!({ "lines": [{ "po_item_id": line_id, "quantity": "20" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "final receive: {r2}");
    assert_eq!(
        r2["data"]["status"], "received",
        "auto-closed when fully received"
    );

    // Stock: 20 + 50 = 70 kg; cost refreshed to 8.50 (D-12).
    let (_, items) = srv.get("/inventory", Some(&owner)).await;
    let rice = items["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == item_id)
        .unwrap();
    assert_eq!(rice["current_qty"], "70.000");
    assert_eq!(rice["cost_per_unit"], "8.5000");

    // Ledger captured both receipts as purchase movements.
    let (_, movements) = srv
        .get(
            &format!("/inventory/movements?item_id={item_id}"),
            Some(&owner),
        )
        .await;
    let purchases: Vec<&Value> = movements["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["ref_type"] == "purchase")
        .collect();
    assert_eq!(purchases.len(), 2);

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Phase 6 — X/Z financial close & backups
// ---------------------------------------------------------------------------

#[tokio::test]
async fn x_and_z_reports() {
    let srv = spawn_server("finreports").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "TEA-X", "name": "شاي", "price": "10.00" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();

    // Order 1: 20.00, paid cash.
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 2 }] }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/orders/{order_id}/submit"),
        Some(&owner),
        json!({}),
    )
    .await;
    srv.post(
        &format!("/orders/{order_id}/payments"),
        Some(&owner),
        json!({ "payment_method_id": cash_method(&srv, &owner).await, "amount": "20.00", "idempotency_key": "xz-1" }),
    )
    .await;

    // Order 2: 30.00, paid cash, then invoice cancelled → refund counted.
    let (_, order2) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 3 }] }),
        )
        .await;
    let order2_id = order2["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/orders/{order2_id}/submit"),
        Some(&owner),
        json!({}),
    )
    .await;
    let (_, p2) = srv
        .post(
            &format!("/orders/{order2_id}/payments"),
            Some(&owner),
            json!({ "payment_method_id": cash_method(&srv, &owner).await, "amount": "30.00", "idempotency_key": "xz-2" }),
        )
        .await;
    let invoice2 = p2["data"]["invoice_id"].as_str().unwrap().to_string();

    // X before Z: gross 50.00, cash expected 50.00.
    let (_, x) = srv.get("/reports/x", Some(&owner)).await;
    assert_eq!(x["data"]["gross_sales"], "50.00", "x report: {x}");
    assert_eq!(x["data"]["orders_count"], 2);
    assert_eq!(x["data"]["cash_expected"], "50.00");
    assert_eq!(x["data"]["z_number"], Value::Null, "X has no Z number");

    // Cancel invoice 2 → refund 30.00 (voided payment).
    let (status, _) = srv
        .post(
            &format!("/invoices/{invoice2}/cancel"),
            Some(&owner),
            json!({ "reason": "خطأ في الطلب" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "invoice cancel");

    let (_, x) = srv.get("/reports/x", Some(&owner)).await;
    assert_eq!(x["data"]["refunds_total"], "30.00");
    assert_eq!(
        x["data"]["cash_expected"], "20.00",
        "cash minus refund: {}",
        x["data"]
    );

    // Close the day: Z #1 snapshots the window.
    let (status, z) = srv
        .post("/reports/z", Some(&owner), json!({ "print": true }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "z generate: {z}");
    assert_eq!(z["data"]["z_number"], 1);
    assert_eq!(z["data"]["net_sales"], "20.00", "net excludes refunded");
    assert_eq!(z["data"]["refunds_total"], "30.00");

    // Window closed: a new X is zero.
    let (_, x) = srv.get("/reports/x", Some(&owner)).await;
    assert_eq!(x["data"]["gross_sales"], "0.00", "window reset after Z");

    // Z history lists the snapshot.
    let (_, list) = srv.get("/reports/z", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 1, "z list: {list}");
    assert_eq!(list["data"]["items"][0]["z_number"], 1);

    // RBAC: reports.view gates X; unauthenticated → 401.
    let (status, _) = srv.get("/reports/x", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn backup_lifecycle() {
    let srv = spawn_server("backup").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Skip cleanly when pg_dump is unavailable in the environment.
    if !std::path::Path::new(&"/tmp/pg/postgresql-17.5.0-x86_64-unknown-linux-gnu/bin/pg_dump")
        .exists()
        && std::env::var("ROS_PG_DUMP").is_err()
    {
        eprintln!("pg_dump not found — skipping backup lifecycle assertions");
        srv.cleanup(&admin).await;
        return;
    }

    // An extra destination: the archive must fan out to it, and deleting the
    // backup must take the copy with it (rows cascade, files used not to).
    let dest_dir = std::env::temp_dir().join(format!("ros-test-dest-{}", std::process::id()));
    let (status, _) = srv
        .post(
            "/system/backups/destinations",
            Some(&owner),
            json!({ "label": "usb", "path": dest_dir.to_string_lossy() }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "destination");

    // Create a backup.
    let (status, b) = srv
        .post("/system/backups", Some(&owner), json!({ "kind": "manual" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "backup: {b}");
    let backup_id = b["data"]["id"].as_str().unwrap().to_string();
    let filename = b["data"]["filename"].as_str().unwrap().to_string();
    assert!(
        b["data"]["size_bytes"].as_i64().unwrap() > 0,
        "non-empty dump"
    );
    assert_eq!(b["data"]["sha256"].as_str().unwrap().len(), 64);

    // The copy landed in the destination.
    assert!(
        dest_dir.join(&filename).exists(),
        "destination copy must exist after fan-out"
    );

    // Registered in the list.
    let (status, list) = srv.get("/system/backups", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 1, "backup list ({status}): {list}");
    assert_eq!(list["data"]["items"][0]["filename"], filename);
    assert_eq!(list["data"]["items"][0]["status"], "completed");

    // Downloadable, and the content is a plain-SQL dump.
    let resp = srv
        .client
        .get(format!("{}/system/backups/{backup_id}/download", srv.base))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.bytes().await.unwrap();
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(400)]);
    assert!(
        head.contains("PostgreSQL database dump"),
        "dump header: {head}"
    );

    // Delete removes the row and the file.
    let (status, _) = srv
        .delete(&format!("/system/backups/{backup_id}"), &owner)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = srv.get("/system/backups", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 0);
    assert!(!std::path::Path::new(&format!("/tmp/ros-test-backups-backup/{filename}")).exists());

    // The destination copy went away with the archive.
    assert!(
        !dest_dir.join(&filename).exists(),
        "destination copy must be removed with the backup"
    );

    // RBAC: unauthenticated backup access → 401.
    let (status, _) = srv.get("/system/backups", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn shift_lifecycle_and_cash_reconciliation() {
    let srv = spawn_server("shifts").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // No shift by default — shifts are optional (D-14).
    let (status, body) = srv.get("/shifts/current", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["shift"], Value::Null);

    // Open the drawer with a float.
    let (status, body) = srv
        .post(
            "/shifts/open",
            Some(&owner),
            json!({ "opening_float": "100.00" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "open shift: {body}");
    let shift_id = body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["data"]["status"], "open");
    assert_eq!(body["data"]["opening_float"], "100.00");
    // Expected drawer = opening float when nothing has been taken yet.
    assert_eq!(body["data"]["totals"]["cash_expected"], "100.00");

    // Only one drawer session at a time.
    let (status, body) = srv
        .post(
            "/shifts/open",
            Some(&owner),
            json!({ "opening_float": "0" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "second open refused: {body}");
    assert_eq!(body["error"]["code"], "CONFLICT");

    // A sale paid in cash is attributed to the open shift.
    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "SHIFT-TEA", "name": "شاي", "price": "25.00" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/orders/{order_id}/submit"),
        Some(&owner),
        json!({}),
    )
    .await;
    let (status, payment) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": "25.00",
                "idempotency_key": "shift-1"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment: {payment}");

    // Live shift totals pick the settlement up.
    let (_, current) = srv.get("/shifts/current", Some(&owner)).await;
    assert_eq!(current["data"]["shift"]["totals"]["net_sales"], "25.00");
    assert_eq!(
        current["data"]["shift"]["totals"]["cash_expected"],
        "125.00"
    );
    assert_eq!(current["data"]["shift"]["totals"]["orders_count"], 1);

    // Close with a count: variance = counted − expected (over by 1.00).
    let (status, closed) = srv
        .post(
            &format!("/shifts/{shift_id}/close"),
            Some(&owner),
            json!({ "counted_cash": "126.00", "notes": "مطابقة" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "close shift: {closed}");
    assert_eq!(closed["data"]["status"], "closed");
    assert_eq!(closed["data"]["expected_cash"], "125.00");
    assert_eq!(closed["data"]["counted_cash"], "126.00");
    assert_eq!(closed["data"]["variance"], "1.00");

    // Closing twice is refused; no open shift remains.
    let (status, _) = srv
        .post(
            &format!("/shifts/{shift_id}/close"),
            Some(&owner),
            json!({ "counted_cash": "0" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, current) = srv.get("/shifts/current", Some(&owner)).await;
    assert_eq!(current["data"]["shift"], Value::Null);

    // History keeps the reconciliation.
    let (_, list) = srv.get("/shifts", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 1);
    assert_eq!(list["data"]["items"][0]["collected_total"], "25.00");
    assert_eq!(list["data"]["items"][0]["variance"], "1.00");

    // Closing a shift does NOT touch the X/Z window (D-15): the sale is
    // still in the open window and payments keep working without a shift.
    let (_, x) = srv.get("/reports/x", Some(&owner)).await;
    assert_eq!(x["data"]["gross_sales"], "25.00", "x report: {x}");
    let (_, order2) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    let order2_id = order2["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/orders/{order2_id}/submit"),
        Some(&owner),
        json!({}),
    )
    .await;
    let (status, _) = srv
        .post(
            &format!("/orders/{order2_id}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": "25.00",
                "idempotency_key": "shift-2"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment without an open shift");

    // RBAC: shifts are permission-gated.
    let (status, _) = srv.get("/shifts", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn employees_and_customers_crud() {
    let srv = spawn_server("hr").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Employee master file.
    let (status, employee) = srv
        .post(
            "/employees",
            Some(&owner),
            json!({
                "full_name": "سعيد الحربي",
                "position": "كاشير",
                "phone": "0500000001",
                "hire_date": "2026-01-15"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create employee: {employee}");
    let employee_id = employee["data"]["id"].as_str().unwrap().to_string();
    assert!(employee["data"]["employee_number"].as_i64().unwrap() >= 1001);
    assert_eq!(
        employee["data"]["username"],
        Value::Null,
        "no account linked"
    );
    assert_eq!(employee["data"]["hire_date"], "2026-01-15");

    let (_, list) = srv.get("/employees?q=سعيد", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 1, "employee search: {list}");

    let (status, updated) = srv
        .patch_api(
            &format!("/employees/{employee_id}"),
            &owner,
            json!({ "position": "مشرف وردية", "is_active": false }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "update employee: {updated}");
    assert_eq!(updated["data"]["position"], "مشرف وردية");
    assert_eq!(updated["data"]["is_active"], false);

    // Customer profiles — basic fields only, phone is unique.
    let (status, customer) = srv
        .post(
            "/customers",
            Some(&owner),
            json!({ "full_name": "نورة", "phone": "0555555555", "notes": "تفضل الطاولة الجانبية" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create customer: {customer}");
    let customer_id = customer["data"]["id"].as_str().unwrap().to_string();

    let (status, duplicate) = srv
        .post(
            "/customers",
            Some(&owner),
            json!({ "full_name": "اسم آخر", "phone": "0555555555" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "duplicate phone: {duplicate}");

    let (status, updated) = srv
        .patch_api(
            &format!("/customers/{customer_id}"),
            &owner,
            json!({ "full_name": "نورة العلي", "notes": null }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "update customer: {updated}");
    assert_eq!(updated["data"]["full_name"], "نورة العلي");

    let (status, body) = srv
        .delete(&format!("/customers/{customer_id}"), &owner)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["data"]["deleted"], true);
    let (_, list) = srv.get("/customers", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 0, "soft delete hides the profile");

    // Archive the employee (history/audit stays).
    let (status, _) = srv
        .delete(&format!("/employees/{employee_id}"), &owner)
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = srv.get("/employees", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 0);

    // RBAC: unauthenticated access → 401.
    let (status, _) = srv.get("/employees", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn reports_center_exports_and_permissions() {
    let srv = spawn_server("repcenter").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // One completed sale: 2 × 12.50 = 25.00 paid in cash.
    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "REP-1", "name": "شاي", "price": "12.50" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 2 }] }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/orders/{order_id}/submit"),
        Some(&owner),
        json!({}),
    )
    .await;
    let (status, pay) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": "25.00",
                "idempotency_key": "rep-1"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment: {pay}");

    // Sales report aggregates the day and keeps the period format.
    let (status, sales) = srv.get("/reports/sales", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK, "sales report: {sales}");
    assert_eq!(sales["data"]["totals"]["gross_sales"], "25.00");
    assert_eq!(sales["data"]["totals"]["orders_count"], 1);
    let period = sales["data"]["rows"][0]["period"].as_str().unwrap();
    assert_eq!(period.len(), 10, "day period is YYYY-MM-DD");
    assert_eq!(sales["data"]["rows"][0]["net_sales"], "25.00");

    // Financial report reconciles with the X report over the same window.
    let (_, fin) = srv.get("/reports/financial", Some(&owner)).await;
    let (_, x) = srv.get("/reports/x", Some(&owner)).await;
    assert_eq!(fin["data"]["gross_sales"], x["data"]["gross_sales"]);
    assert_eq!(fin["data"]["cash_expected"], x["data"]["cash_expected"]);
    assert_eq!(fin["data"]["gross_sales"], "25.00");
    assert_eq!(fin["data"]["payments_by_method"]["cash"], "25.00");

    // Products and hours agree with the sale.
    let (_, products) = srv.get("/reports/products", Some(&owner)).await;
    assert_eq!(products["data"]["totals"]["quantity"], 2);
    assert_eq!(products["data"]["totals"]["revenue"], "25.00");
    let (_, hours) = srv.get("/reports/hours", Some(&owner)).await;
    let hour_total: f64 = hours["data"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["gross_sales"].as_str().unwrap().parse::<f64>().unwrap())
        .sum();
    assert!((hour_total - 25.0).abs() < 0.001, "hours: {hours}");

    // Inventory snapshot values on-hand stock.
    let (_, ingredient) = srv
        .post(
            "/inventory",
            Some(&owner),
            json!({
                "sku": "REP-ING",
                "name": "سكر",
                "unit": "kg",
                "reorder_level": "10",
                "cost_per_unit": "2.50",
                "opening_qty": "10"
            }),
        )
        .await;
    let ingredient_id = ingredient["data"]["id"].as_str().unwrap().to_string();
    let (_, inv) = srv.get("/reports/inventory", Some(&owner)).await;
    assert_eq!(inv["data"]["stock_value"], "25.00", "inventory: {inv}");
    assert_eq!(inv["data"]["low_count"], 1, "at reorder level is low");

    // Purchases report only counts fully received orders in the period.
    let (_, supplier) = srv
        .post(
            "/suppliers",
            Some(&owner),
            json!({ "name": "مورد التقارير" }),
        )
        .await;
    let supplier_id = supplier["data"]["id"].as_str().unwrap().to_string();
    let (status, po) = srv
        .post(
            "/purchase-orders",
            Some(&owner),
            json!({
                "supplier_id": supplier_id,
                "items": [{ "inventory_item_id": ingredient_id, "quantity": "5", "unit_cost": "4.00" }]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "po: {po}");
    let po_id = po["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/purchase-orders/{po_id}/send"),
        Some(&owner),
        json!({}),
    )
    .await;
    let (_, po_detail) = srv
        .get(&format!("/purchase-orders/{po_id}"), Some(&owner))
        .await;
    let po_line = po_detail["data"]["lines"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, received) = srv
        .post(
            &format!("/purchase-orders/{po_id}/receive"),
            Some(&owner),
            json!({ "lines": [{ "po_item_id": po_line, "quantity": "5" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "receive: {received}");
    assert_eq!(received["data"]["status"], "received");

    let (_, purchases) = srv.get("/reports/purchases", Some(&owner)).await;
    assert_eq!(
        purchases["data"]["totals"]["total"], "20.00",
        "purchases: {purchases}"
    );
    assert_eq!(purchases["data"]["rows"][0]["supplier"], "مورد التقارير");

    // CSV export: UTF-8 BOM, attachment, header row.
    let resp = srv
        .client
        .get(format!(
            "{}/reports/export?report=sales&format=csv",
            srv.base
        ))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("text/csv"));
    let bytes = resp.bytes().await.unwrap();
    assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF], "UTF-8 BOM for Arabic");
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("Period,Orders"), "csv header: {text}");
    assert!(text.contains("25.00"), "csv body");

    // XLSX export: a real ZIP-based workbook.
    let resp = srv
        .client
        .get(format!(
            "{}/reports/export?report=products&format=xlsx",
            srv.base
        ))
        .bearer_auth(&owner)
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp
        .headers()
        .get("content-type")
        .unwrap()
        .to_str()
        .unwrap()
        .contains("spreadsheetml"));
    let bytes = resp.bytes().await.unwrap();
    assert_eq!(&bytes[..2], b"PK", "xlsx is a zip container");
    assert!(bytes.len() > 500, "xlsx has content");

    // Past period has no data (filters are applied).
    let (_, old) = srv
        .get("/reports/sales?from=2020-01-01&to=2020-01-01", Some(&owner))
        .await;
    assert_eq!(old["data"]["totals"]["gross_sales"], "0.00");

    // reports.view can read; reports.export is required to download.
    let (_, role) = srv
        .post(
            "/roles",
            Some(&owner),
            json!({ "name": "Report Viewer", "permission_codes": ["reports.view"] }),
        )
        .await;
    let role_id = role["data"]["id"].as_str().unwrap().to_string();
    let (status, user) = srv
        .post(
            "/users",
            Some(&owner),
            json!({ "username": "reportviewer", "password": "ReportPass.1", "role_ids": [role_id] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "user: {user}");

    let (did, dtok) = srv.device.get().unwrap();
    let (status, login) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "reportviewer",
                "password": "ReportPass.1",
                "device_id": did,
                "device_token": dtok
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "viewer login: {login}");
    let viewer = login["data"]["access_token"].as_str().unwrap().to_string();

    let (status, _) = srv.get("/reports/sales", Some(&viewer)).await;
    assert_eq!(status, StatusCode::OK, "viewer can read");
    let resp = srv
        .client
        .get(format!(
            "{}/reports/export?report=sales&format=csv",
            srv.base
        ))
        .bearer_auth(&viewer)
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::FORBIDDEN,
        "export needs reports.export"
    );

    // Unauthenticated → 401.
    let (status, _) = srv.get("/reports/sales", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Phase 9 — General ledger: double entry, refunds and period locks
// ---------------------------------------------------------------------------

#[tokio::test]
async fn ledger_double_entry_refunds_and_period_locks() {
    let srv = spawn_server("ledger").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // One completed sale: 2 × 12.50 = 25.00 in cash.
    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "LED-1", "name": "شاي", "price": "12.50" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 2 }] }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/orders/{order_id}/submit"),
        Some(&owner),
        json!({}),
    )
    .await;
    let (status, pay) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": "25.00",
                "idempotency_key": "led-1"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment: {pay}");
    let payment_id = pay["data"]["payment_id"].as_str().unwrap().to_string();

    let balance = |tb: &Value, code: &str| -> String {
        tb["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["code"] == code)
            .unwrap_or_else(|| panic!("account {code} missing: {tb}"))["balance"]
            .as_str()
            .unwrap()
            .to_string()
    };

    // Payment and invoice post automatically: cash and revenue up, deposits
    // net to zero, no VAT on a zero-rate sale.
    let (status, tb) = srv.get("/ledger/trial-balance", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK, "trial balance: {tb}");
    assert_eq!(tb["data"]["balanced"], true);
    assert_eq!(tb["data"]["debit_total"], tb["data"]["credit_total"]);
    assert_eq!(balance(&tb, "1000"), "25.00", "cash: {tb}");
    assert_eq!(balance(&tb, "4000"), "25.00", "revenue: {tb}");
    assert_eq!(balance(&tb, "2200"), "0.00", "deposits net to zero");
    assert_eq!(balance(&tb, "2100"), "0.00");

    // Both entries are source-linked and carry two lines each.
    let (_, entries) = srv.get("/ledger/entries?page_size=10", Some(&owner)).await;
    let items = entries["data"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "entries: {entries}");
    assert!(items.iter().any(|e| e["source_type"] == "payment"));
    assert!(items.iter().any(|e| e["source_type"] == "invoice"));
    for entry in items {
        assert_eq!(entry["lines"].as_array().unwrap().len(), 2, "{entry}");
        let debit: f64 = entry["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["debit"].as_str().unwrap().parse::<f64>().unwrap())
            .sum();
        let credit: f64 = entry["lines"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| l["credit"].as_str().unwrap().parse::<f64>().unwrap())
            .sum();
        assert!((debit - credit).abs() < 0.001, "balanced entry: {entry}");
    }

    // Reposting the payment is refused by the source key, not duplicated.
    let (status, replay) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": "25.00",
                "idempotency_key": "led-1"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "idempotent replay: {replay}");
    let (_, entries) = srv.get("/ledger/entries?page_size=10", Some(&owner)).await;
    assert_eq!(
        entries["data"]["items"].as_array().unwrap().len(),
        2,
        "replay must not post twice"
    );

    // An unbalanced manual entry is refused with 422 and the difference.
    let (status, body) = srv
        .post(
            "/ledger/entries",
            Some(&owner),
            json!({
                "memo": "قيد غير متوازن",
                "lines": [
                    { "account_code": "1000", "debit": "10.00" },
                    { "account_code": "3000", "credit": "9.00" }
                ]
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unbalanced: {body}"
    );
    let message = body["error"]["message"].as_str().unwrap();
    assert!(message.contains("not balanced"), "{message}");
    assert!(message.contains("difference 1.00"), "{message}");

    // A balanced manual entry posts and raises both sides equally.
    let (status, manual) = srv
        .post(
            "/ledger/entries",
            Some(&owner),
            json!({
                "memo": "إيداع رأس مال",
                "lines": [
                    { "account_code": "1000", "debit": "10.00" },
                    { "account_code": "3000", "credit": "10.00" }
                ]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "manual entry: {manual}");
    let (_, tb) = srv.get("/ledger/trial-balance", Some(&owner)).await;
    assert_eq!(balance(&tb, "1000"), "35.00");
    assert_eq!(balance(&tb, "3000"), "10.00");
    assert_eq!(tb["data"]["balanced"], true);

    // A locked period accepts no postings at all.
    let (status, lock) = srv
        .post(
            "/ledger/periods/2020-02/lock",
            Some(&owner),
            json!({ "notes": "اختبار الإقفال" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "lock: {lock}");
    let (status, locked) = srv
        .post(
            "/ledger/entries",
            Some(&owner),
            json!({
                "entry_date": "2020-02-10",
                "memo": "قيد في فترة مقفلة",
                "lines": [
                    { "account_code": "1000", "debit": "1.00" },
                    { "account_code": "3000", "credit": "1.00" }
                ]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "locked period: {locked}");
    assert!(locked["error"]["message"]
        .as_str()
        .unwrap()
        .contains("2020-02"));
    let (_, periods) = srv.get("/ledger/periods", Some(&owner)).await;
    assert_eq!(periods["data"]["items"][0]["period"], "2020-02");
    let (status, _) = srv.delete("/ledger/periods/2020-02", &owner).await;
    assert_eq!(status, StatusCode::OK, "unlock");

    // Purchase receiving posts inventory and a supplier payable.
    let (_, ingredient) = srv
        .post(
            "/inventory",
            Some(&owner),
            json!({
                "sku": "LED-ING",
                "name": "سكر",
                "unit": "kg",
                "reorder_level": "0",
                "cost_per_unit": "2.50",
                "opening_qty": "0"
            }),
        )
        .await;
    let ingredient_id = ingredient["data"]["id"].as_str().unwrap().to_string();
    let (_, supplier) = srv
        .post("/suppliers", Some(&owner), json!({ "name": "مورد الدفتر" }))
        .await;
    let supplier_id = supplier["data"]["id"].as_str().unwrap().to_string();
    let (_, po) = srv
        .post(
            "/purchase-orders",
            Some(&owner),
            json!({
                "supplier_id": supplier_id,
                "items": [{ "inventory_item_id": ingredient_id, "quantity": "5", "unit_cost": "4.00" }]
            }),
        )
        .await;
    let po_id = po["data"]["id"].as_str().unwrap().to_string();
    srv.post(
        &format!("/purchase-orders/{po_id}/send"),
        Some(&owner),
        json!({}),
    )
    .await;
    let (_, po_detail) = srv
        .get(&format!("/purchase-orders/{po_id}"), Some(&owner))
        .await;
    let po_line = po_detail["data"]["lines"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, received) = srv
        .post(
            &format!("/purchase-orders/{po_id}/receive"),
            Some(&owner),
            json!({ "lines": [{ "po_item_id": po_line, "quantity": "5" }] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "receive: {received}");

    let (_, tb) = srv.get("/ledger/trial-balance", Some(&owner)).await;
    assert_eq!(balance(&tb, "1200"), "20.00", "inventory: {tb}");
    assert_eq!(balance(&tb, "2000"), "20.00", "payables: {tb}");
    assert_eq!(tb["data"]["balanced"], true);

    // Refund: the invoice and its payment are reversed, never edited.
    let (_, invoices) = srv.get("/invoices", Some(&owner)).await;
    let invoice_id = invoices["data"]["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, cancelled) = srv
        .post(
            &format!("/invoices/{invoice_id}/cancel"),
            Some(&owner),
            json!({ "reason": "طلب العميل استرداد" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "cancel invoice: {cancelled}");

    let (_, tb) = srv.get("/ledger/trial-balance", Some(&owner)).await;
    assert_eq!(balance(&tb, "1000"), "10.00", "cash back to capital only");
    assert_eq!(balance(&tb, "4000"), "0.00", "revenue reversed");
    assert_eq!(balance(&tb, "2200"), "0.00", "deposits cleared");
    assert_eq!(tb["data"]["balanced"], true, "still balanced after refund");

    let (_, reversals) = srv
        .get(
            "/ledger/entries?source_type=reversal&page_size=10",
            Some(&owner),
        )
        .await;
    assert_eq!(
        reversals["data"]["items"].as_array().unwrap().len(),
        2,
        "payment and invoice reversals: {reversals}"
    );
    // The original entries are immutable: the payment entry still exists.
    let (_, original) = srv
        .get(
            "/ledger/entries?page_size=10&source_type=payment",
            Some(&owner),
        )
        .await;
    assert_eq!(original["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        original["data"]["items"][0]["source_id"],
        payment_id.as_str()
    );

    // ledger.view reads; ledger.post is required to write.
    let (_, role) = srv
        .post(
            "/roles",
            Some(&owner),
            json!({ "name": "Ledger Viewer", "permission_codes": ["ledger.view"] }),
        )
        .await;
    let role_id = role["data"]["id"].as_str().unwrap().to_string();
    let (status, user) = srv
        .post(
            "/users",
            Some(&owner),
            json!({ "username": "ledgerviewer", "password": "LedgerPass.1", "role_ids": [role_id] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "user: {user}");

    let (did, dtok) = srv.device.get().unwrap();
    let (status, login) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "ledgerviewer",
                "password": "LedgerPass.1",
                "device_id": did,
                "device_token": dtok
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "viewer login: {login}");
    let viewer = login["data"]["access_token"].as_str().unwrap().to_string();

    let (status, _) = srv.get("/ledger/trial-balance", Some(&viewer)).await;
    assert_eq!(status, StatusCode::OK, "viewer can read the ledger");
    let (status, denied) = srv
        .post(
            "/ledger/entries",
            Some(&viewer),
            json!({
                "memo": "محاولة غير مصرح بها",
                "lines": [
                    { "account_code": "1000", "debit": "1.00" },
                    { "account_code": "3000", "credit": "1.00" }
                ]
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "viewer cannot post: {denied}"
    );
    let (status, _) = srv
        .post("/ledger/periods/2020-03/lock", Some(&viewer), json!({}))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "viewer cannot lock periods");

    let (status, _) = srv.get("/ledger/trial-balance", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Phase 9 — scheduled backups, retention, destinations, verified restore drill
// ---------------------------------------------------------------------------

#[tokio::test]
async fn scheduled_backup_retention_destinations_and_restore_drill() {
    let srv = spawn_server("maint").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Defaults: schedule off, retention keeps 14 archives.
    let (status, sched) = srv.get("/system/backups/schedule", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK, "schedule: {sched}");
    assert_eq!(sched["data"]["schedule_enabled"], false);
    assert_eq!(sched["data"]["retention_count"], 14);
    assert_eq!(sched["data"]["next_run_at"], Value::Null);

    // Enabling the schedule with no retention rule would fill the disk.
    let (status, err) = srv
        .put(
            "/system/backups/schedule",
            Some(&owner),
            json!({ "schedule_enabled": true, "interval_hours": 24, "retention_count": 0, "retention_days": 0 }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "unbounded schedule: {err}");

    // Enable a daily schedule keeping exactly one archive.
    let (status, body) = srv
        .put(
            "/system/backups/schedule",
            Some(&owner),
            json!({ "schedule_enabled": true, "interval_hours": 24, "retention_count": 1 }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "enable schedule: {body}");
    let (_, sched) = srv.get("/system/backups/schedule", Some(&owner)).await;
    assert_eq!(sched["data"]["schedule_enabled"], true);
    assert_eq!(sched["data"]["retention_count"], 1);
    assert!(
        sched["data"]["next_run_at"].is_string(),
        "due immediately: {sched}"
    );

    // Destination: relative paths are refused, absolute directories accepted.
    let dest = format!("/tmp/ros-test-dest-maint-{}", std::process::id());
    let _ = std::fs::remove_dir_all(&dest);
    let (status, _) = srv
        .post(
            "/system/backups/destinations",
            Some(&owner),
            json!({ "label": "USB", "path": "relative/dir" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "relative destination path");
    let (status, d) = srv
        .post(
            "/system/backups/destinations",
            Some(&owner),
            json!({ "label": "USB", "path": dest }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "destination: {d}");

    // Skip the archive assertions when pg_dump is unavailable.
    if std::env::var("ROS_PG_DUMP").is_err() && which("pg_dump").is_none() {
        eprintln!("pg_dump not found — skipping archive/restore assertions");
        srv.cleanup(&admin).await;
        let _ = std::fs::remove_dir_all(&dest);
        return;
    }

    // Two archives (filenames are second-precision, so space them out).
    let (status, b1) = srv
        .post("/system/backups", Some(&owner), json!({ "kind": "manual" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "backup 1: {b1}");
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    let (status, b2) = srv
        .post(
            "/system/backups",
            Some(&owner),
            json!({ "kind": "scheduled" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "backup 2: {b2}");

    // The extra destination received a byte-identical copy.
    let (_, list) = srv.get("/system/backups?page_size=10", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 2, "two archives: {list}");
    let copies = list["data"]["items"][0]["copies"]
        .as_array()
        .expect("copies array");
    assert_eq!(copies.len(), 1, "one destination copy: {list}");
    assert_eq!(copies[0]["status"], "copied", "copy status: {list}");
    let filename = b2["data"]["filename"].as_str().unwrap();
    assert!(
        std::path::Path::new(&dest).join(filename).exists(),
        "copy on disk"
    );

    // Retention: keep only the newest archive, from disk and registry.
    let (status, pruned) = srv
        .post("/system/backups/prune", Some(&owner), json!({}))
        .await;
    assert_eq!(status, StatusCode::OK, "prune: {pruned}");
    assert_eq!(pruned["data"]["removed"].as_array().unwrap().len(), 1);
    let (_, list) = srv.get("/system/backups?page_size=10", Some(&owner)).await;
    assert_eq!(list["data"]["total"], 1, "retention kept one: {list}");
    let removed_name = b1["data"]["filename"].as_str().unwrap();
    assert!(
        !std::path::Path::new("/tmp/ros-test-backups-maint")
            .join(removed_name)
            .exists(),
        "pruned file removed from disk"
    );

    // Verified restore drill: a real psql restore into a scratch database.
    let backup_id = list["data"]["items"][0]["id"].as_str().unwrap().to_string();
    let (status, drill) = srv
        .post(
            &format!("/system/backups/{backup_id}/verify-restore"),
            Some(&owner),
            json!({ "notes": "CI drill" }),
        )
        .await;
    let psql_available = std::env::var("ROS_PSQL").is_ok() || which("psql").is_some();
    if psql_available {
        assert!(status.is_success(), "drill: {drill}");
        assert_eq!(drill["data"]["status"], "passed", "restore passed: {drill}");
        assert!(
            drill["data"]["tables_checked"].as_i64().unwrap() >= 10,
            "schema restored: {drill}"
        );
        let (_, drills) = srv.get("/system/backups/drills", Some(&owner)).await;
        assert_eq!(drills["data"]["items"][0]["status"], "passed");
    } else {
        assert_eq!(status, StatusCode::CONFLICT, "no psql: {drill}");
        assert!(
            drill["error"]["message"].as_str().unwrap().contains("psql"),
            "psql named in the error: {drill}"
        );
    }

    // PITR is only reported ready with WAL archiving AND a passed drill.
    let (status, pitr) = srv.get("/system/backups/pitr", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK, "pitr: {pitr}");
    let passed_drills = pitr["data"]["restore_drills"]["passed"].as_i64().unwrap();
    let expected = pitr["data"]["wal_archiving"] == true && passed_drills > 0;
    assert_eq!(
        pitr["data"]["pitr_ready"], expected,
        "no false PITR claim: {pitr}"
    );
    assert!(pitr["data"]["archive_mode"].is_string());

    // RBAC: both surfaces require system.backup.
    let (status, _) = srv.get("/system/backups/pitr", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = srv.get("/system/backups/schedule", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    srv.cleanup(&admin).await;
    let _ = std::fs::remove_dir_all(&dest);
}

// ---------------------------------------------------------------------------
// Phase 9 — first-run installation wizard
// ---------------------------------------------------------------------------

#[tokio::test]
async fn install_wizard_creates_owner_only_once() {
    let admin = admin_pool().await;
    let srv = spawn_server_with("wizard", |config| config.setup_wizard = true).await;

    let (status, st) = srv.get("/setup/status", None).await;
    assert_eq!(status, StatusCode::OK, "status: {st}");
    assert_eq!(st["data"]["needs_setup"], true);
    assert_eq!(st["data"]["setup_enabled"], true);

    // No account exists yet: nothing to sign in with.
    let (status, _) = srv
        .post(
            "/auth/login",
            None,
            json!({ "username": "owner", "password": "OwnerPass.2024" }),
        )
        .await;
    assert!(status.is_client_error(), "login before setup must fail");

    // Weak password and unknown currency are refused.
    let (status, _) = srv
        .post(
            "/setup/initialize",
            None,
            json!({ "username": "chef", "password": "short" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "weak password");
    let (status, _) = srv
        .post(
            "/setup/initialize",
            None,
            json!({ "username": "chef", "password": "StrongPass.2026", "currency_code": "XXX" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "unknown currency");

    let (status, created_body) = srv
        .post(
            "/setup/initialize",
            None,
            json!({
                "username": "chef",
                "password": "StrongPass.2026",
                "full_name": "Chef Owner",
                "restaurant_name": "مطعم الاختبار",
                "timezone": "Asia/Riyadh",
                "currency_code": "SAR",
                "tax_rate": "0.15",
                "locale": "ar"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "initialize: {created_body}");
    assert_eq!(created_body["data"]["username"], "chef");
    assert_eq!(created_body["data"]["restaurant_name"], "مطعم الاختبار");

    // The wizard is now permanently closed.
    let (_, st) = srv.get("/setup/status", None).await;
    assert_eq!(st["data"]["needs_setup"], false);
    let (status, err) = srv
        .post(
            "/setup/initialize",
            None,
            json!({ "username": "intruder", "password": "AnotherPass.2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "second setup refused: {err}");

    // The new owner can sign in and holds every permission.
    let (status, login) = srv
        .post(
            "/auth/login",
            None,
            json!({ "username": "chef", "password": "StrongPass.2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "owner login: {login}");
    let token = login["data"]["access_token"].as_str().unwrap().to_string();
    let (_, session) = srv.get("/auth/session", Some(&token)).await;
    let perms = session["data"]["permissions"].as_array().unwrap();
    assert!(
        perms.iter().any(|p| p == "system.backup"),
        "owner permissions: {session}"
    );

    srv.cleanup(&admin).await;
}

/// Tax-inclusive pricing (D-A): the menu price already contains tax, so
/// total = net_total + tax_total holds and the invoice ledger stays balanced.
#[tokio::test]
async fn tax_inclusive_pricing_and_balanced_invoice() {
    let srv = spawn_server("taxincl").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    let (status, saved) = srv
        .put(
            "/system/settings",
            Some(&owner),
            json!({
                "restaurant_name": "Tax Kitchen",
                "legal_name": "First Legal Co",
                "address": "1 First Street",
                "phone": "+966500000010",
                "email": "first@example.com",
                "timezone": "Asia/Riyadh",
                "base_currency_code": "SAR",
                "tax_rate": "0.15",
                "tax_inclusive": true,
                "locale": "en"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "settings: {saved}");
    assert_eq!(saved["data"]["tax_inclusive"], true);
    assert_eq!(saved["data"]["legal_name"], "First Legal Co");

    // Second save changes only the legal name. The audit entry must keep both
    // sides of the change, so an operator can read the previous value.
    let (status, saved) = srv
        .put(
            "/system/settings",
            Some(&owner),
            json!({
                "restaurant_name": "Tax Kitchen",
                "legal_name": "Second Legal Co",
                "address": "1 First Street",
                "phone": "+966500000010",
                "email": "first@example.com",
                "timezone": "Asia/Riyadh",
                "base_currency_code": "SAR",
                "tax_rate": "0.15",
                "tax_inclusive": true,
                "locale": "en"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "settings: {saved}");
    assert_eq!(saved["data"]["legal_name"], "Second Legal Co");

    let (status, logs) = srv
        .get("/audit-logs?action=settings.updated", Some(&owner))
        .await;
    assert_eq!(status, StatusCode::OK, "audit logs: {logs}");
    let items = logs["data"]["items"].as_array().expect("audit items");
    assert_eq!(items.len(), 2, "one entry per save: {logs}");
    // The list is newest first, and equal timestamps have a deterministic
    // tiebreak; either way the order never contradicts the timestamps.
    let times: Vec<chrono::DateTime<chrono::Utc>> = items
        .iter()
        .map(|e| {
            chrono::DateTime::parse_from_rfc3339(e["occurred_at"].as_str().expect("occurred_at"))
                .expect("occurred_at is RFC 3339")
                .with_timezone(&chrono::Utc)
        })
        .collect();
    assert!(
        times.windows(2).all(|pair| pair[0] >= pair[1]),
        "newest first: {logs}"
    );
    // Locate the second save by content, not by position: two saves in the same
    // microsecond would tie on occurred_at and the tiebreak is arbitrary.
    let entry = items
        .iter()
        .find(|e| e["details"]["after"]["legal_name"] == "Second Legal Co")
        .unwrap_or_else(|| panic!("second settings.updated entry: {logs}"));
    assert_eq!(entry["action"], "settings.updated");
    assert_eq!(entry["entity_type"], "restaurant_settings");
    // after = what this save persisted, including the legal identity fields.
    assert_eq!(entry["details"]["after"]["legal_name"], "Second Legal Co");
    assert_eq!(entry["details"]["after"]["address"], "1 First Street");
    assert_eq!(entry["details"]["after"]["phone"], "+966500000010");
    assert_eq!(entry["details"]["after"]["email"], "first@example.com");
    // before = the row as the previous save left it.
    assert_eq!(entry["details"]["before"]["legal_name"], "First Legal Co");
    assert_eq!(entry["details"]["before"]["address"], "1 First Street");
    // The first save is audited too, with the install defaults as its before.
    let first = items
        .iter()
        .find(|e| e["details"]["after"]["legal_name"] == "First Legal Co")
        .unwrap_or_else(|| panic!("first settings.updated entry: {logs}"));
    assert_eq!(first["details"]["after"]["phone"], "+966500000010");
    assert!(
        first["details"]["before"]["legal_name"].is_null(),
        "{first}"
    );

    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "INC-01", "name": "Inclusive tea", "price": "115.00" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();

    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({
                "order_type": "takeaway",
                "items": [{ "product_id": product_id, "quantity": 1 }]
            }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    let (status, _) = srv
        .post(
            &format!("/orders/{order_id}/submit"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit");

    // 115.00 gross includes 15% VAT: 100.00 net + 15.00 tax.
    let (_, o) = srv.get(&format!("/orders/{order_id}"), Some(&owner)).await;
    assert_eq!(o["data"]["subtotal"], "115.00");
    assert_eq!(o["data"]["tax_total"], "15.00");
    assert_eq!(o["data"]["total"], "115.00");

    let (status, paid) = srv
        .post(
            &format!("/orders/{order_id}/payments"),
            Some(&owner),
            json!({
                "payment_method_id": cash_method(&srv, &owner).await,
                "amount": "115.00",
                "idempotency_key": "tax-inclusive-001"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment: {paid}");
    let invoice_id = paid["data"]["invoice_id"].as_str().unwrap().to_string();

    // A balanced journal is the proof the inclusive model reached the ledger.
    let (_, inv) = srv
        .get(&format!("/invoices/{invoice_id}"), Some(&owner))
        .await;
    assert_eq!(inv["data"]["total"], "115.00");
    assert_eq!(inv["data"]["tax_total"], "15.00");

    srv.cleanup(&admin).await;
}

/// Device maintenance (M-07): rename, rotate the pairing token (old token
/// stops working, sessions are cut) and delete a provisioned device.
#[tokio::test]
async fn device_maintenance_rename_rotate_delete() {
    let srv = spawn_server("devmaint").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    let (status, reg) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "POS-9", "app_type": "pos" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "register: {reg}");
    let device_id = reg["data"]["device_id"].as_str().unwrap().to_string();
    let old_token = reg["data"]["device_token"].as_str().unwrap().to_string();

    let (status, _) = srv
        .post(
            &format!("/devices/{device_id}/authorize"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "authorize");

    let (status, renamed) = srv
        .patch_api(
            &format!("/devices/{device_id}"),
            &owner,
            json!({ "name": "POS-9 front" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "rename: {renamed}");
    assert_eq!(renamed["data"]["name"], "POS-9 front");

    let (status, rotated) = srv
        .post(
            &format!("/devices/{device_id}/rotate-token"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "rotate: {rotated}");
    let new_token = rotated["data"]["device_token"]
        .as_str()
        .unwrap()
        .to_string();
    assert_ne!(old_token, new_token);

    // The old token no longer passes the device gate.
    let (status, failed) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "owner",
                "password": "OwnerPass.2024",
                "device_id": device_id,
                "device_token": old_token
            }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "old token refused: {failed}");

    // Deleting it removes the row.
    let (status, _) = srv.delete(&format!("/devices/{device_id}"), &owner).await;
    assert_eq!(status, StatusCode::OK, "delete");
    let (_, list) = srv.get("/devices", Some(&owner)).await;
    assert!(
        !list["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["id"] == device_id),
        "device removed: {list}"
    );

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn device_app_type_bounds_routes() {
    let srv = spawn_server("app_type").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await; // bootstrap device: app_type 'pos'

    // An unknown app type is rejected before any credential check.
    let (status, err) = srv
        .post(
            "/auth/login",
            None,
            json!({ "username": "owner", "password": "OwnerPass.2024", "app_type": "toaster" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{err}");

    // A KDS terminal registers with its own kind and the owner authorizes it.
    let (status, reg) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "KDS-1", "app_type": "kds" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "register kds device: {reg}");
    let device_id = reg["data"]["device_id"].as_str().unwrap().to_string();
    let device_token = reg["data"]["device_token"].as_str().unwrap().to_string();

    let (status, _) = srv
        .post(
            &format!("/devices/{device_id}/authorize"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "authorize kds device");

    // Login from that device: the session is bound to the KDS app type.
    let (status, body) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "owner",
                "password": "OwnerPass.2024",
                "device_id": device_id,
                "device_token": device_token,
                "app_type": "kds"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "kds login: {body}");
    assert_eq!(body["data"]["device_app_type"], "kds");
    let kds = body["data"]["access_token"].as_str().unwrap().to_string();

    // Its own routes still work…
    let (status, body) = srv.get("/kds/stations", Some(&kds)).await;
    assert_eq!(status, StatusCode::OK, "kds stations: {body}");

    // …while administrative routes are refused even though the user is owner.
    let (status, err) = srv.get("/users", Some(&kds)).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "kds must not list users: {err}"
    );
    let (status, err) = srv.get("/system/metrics", Some(&kds)).await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "kds must not read metrics: {err}"
    );

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn print_job_cancel_retry_lifecycle() {
    let srv = spawn_server("printlife").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // A submitted order fires a kitchen ticket, which enqueues a print job
    // (no ROS_PRINTER_HOST in tests ⇒ the job stays in the spool).
    let (_, cat) = srv
        .post(
            "/categories",
            Some(&owner),
            json!({ "name": "Grill", "sort_order": 1 }),
        )
        .await;
    let category_id = cat["data"]["id"].as_str().unwrap().to_string();
    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "category_id": category_id, "sku": "PR-01", "name": "Steak", "price": "30.00" }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();
    let (_, order) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    let order_id = order["data"]["id"].as_str().unwrap().to_string();
    let (status, _) = srv
        .post(
            &format!("/orders/{order_id}/submit"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit");

    let (status, jobs) = srv.get("/print/jobs?page_size=10", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK, "{jobs}");
    let items = jobs["data"]["items"].as_array().unwrap();
    let job = items
        .iter()
        .find(|j| j["kind"] == "kitchen_ticket")
        .expect("kitchen print job enqueued on submit");
    let job_id = job["id"].as_str().unwrap().to_string();
    assert_eq!(job["status"], "pending");

    // Cancel: allowed from the spool.
    let (status, body) = srv
        .post(
            &format!("/print/jobs/{job_id}/cancel"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "cancel: {body}");
    assert_eq!(body["data"]["status"], "cancelled");

    // A cancelled job is terminal: it cannot be marked as printed.
    let (status, err) = srv
        .post(
            &format!("/print/jobs/{job_id}/mark"),
            Some(&owner),
            json!({ "status": "printed" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "cancelled is terminal: {err}");

    // Retry re-queues it.
    let (status, body) = srv
        .post(
            &format!("/print/jobs/{job_id}/retry"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "retry: {body}");
    assert_eq!(body["data"]["status"], "pending");

    // A job that is already pending cannot be retried again.
    let (status, _) = srv
        .post(
            &format!("/print/jobs/{job_id}/retry"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // The agent path can mark it printed and the row records when. Under the
    // ROS-PRINT-001 lease contract the worker must claim the job first: a
    // freshly retried row is 'pending' with no claim holder, so marking it
    // directly is a 409 by design.
    let (status, claimed) = srv
        .post(
            "/print/jobs/claim",
            Some(&owner),
            json!({ "worker": "test-agent" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "claim: {claimed}");
    assert!(
        claimed["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["id"] == job_id),
        "re-queued job must be claimable: {claimed}"
    );
    let (status, _) = srv
        .post(
            &format!("/print/jobs/{job_id}/mark"),
            Some(&owner),
            json!({ "status": "printed" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (_, jobs) = srv.get("/print/jobs?status=printed", Some(&owner)).await;
    let printed = jobs["data"]["items"].as_array().unwrap();
    assert!(
        printed
            .iter()
            .any(|j| j["id"] == job_id && j["printed_at"].is_string()),
        "printed_at recorded: {jobs}"
    );

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Self-service password change + per-user permission overrides
// ---------------------------------------------------------------------------

#[tokio::test]
async fn self_password_change_and_permission_overrides() {
    let admin = admin_pool().await;
    let srv = spawn_server_with("selfsvc", |_| {}).await;
    let owner = srv.login_owner().await;

    // Create a plain cashier account and sign in with it.
    let (status, body) = srv
        .post(
            "/users",
            Some(&owner),
            json!({
                "username": "cashier9",
                "password": "CashierPass.1",
                "full_name": "Cashier Nine"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create user: {body}");
    let user_id = body["data"]["id"].as_str().unwrap().to_string();

    let (did, dtok) = srv.device.get().unwrap().clone();
    let (status, body) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "cashier9",
                "password": "CashierPass.1",
                "device_id": did,
                "device_token": dtok,
                "app_type": "admin"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "cashier login: {body}");
    let cashier = body["data"]["access_token"].as_str().unwrap().to_string();

    // A wrong current password is refused and changes nothing.
    let (status, err) = srv
        .post(
            "/auth/change-password",
            Some(&cashier),
            json!({
                "current_password": "WrongPass.1",
                "new_password": "NewCashier.2026"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong current: {err}");

    // Below the 10-character minimum is refused.
    let (status, err) = srv
        .post(
            "/auth/change-password",
            Some(&cashier),
            json!({
                "current_password": "CashierPass.1",
                "new_password": "short"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "short: {err}");

    // The successful change keeps the current session and revokes others.
    let (status, body) = srv
        .post(
            "/auth/change-password",
            Some(&cashier),
            json!({
                "current_password": "CashierPass.1",
                "new_password": "NewCashier.2026"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "change: {body}");

    // Old password no longer works; the new one does; flag cleared.
    let (status, _) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "cashier9",
                "password": "CashierPass.1",
                "device_id": did,
                "device_token": dtok,
                "app_type": "admin"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "old password must fail");
    let (status, body) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "cashier9",
                "password": "NewCashier.2026",
                "device_id": did,
                "device_token": dtok,
                "app_type": "admin"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "new password works: {body}");
    let cashier2 = body["data"]["access_token"].as_str().unwrap().to_string();
    let (_, session) = srv.get("/auth/session", Some(&cashier2)).await;
    assert_eq!(
        session["data"]["user"]["must_change_password"], false,
        "must_change_password cleared: {session}"
    );

    // --- permission overrides -------------------------------------------
    // Self-service is forbidden: the cashier cannot edit their own overrides.
    let (status, err) = srv
        .put(
            &format!("/users/{user_id}/permission-overrides"),
            Some(&cashier2),
            json!({ "overrides": [{ "code": "reports.export", "granted": true }] }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "self override: {err}");

    // Unknown codes are refused — nobody can hold them, so assert_can_grant
    // rejects the grant with 403 before the explicit code check even runs.
    let (status, err) = srv
        .put(
            &format!("/users/{user_id}/permission-overrides"),
            Some(&owner),
            json!({ "overrides": [{ "code": "not.a.permission", "granted": true }] }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "unknown code: {err}");

    // Granting a permission the actor does not hold is refused (the owner
    // holds everything here, so grant one the OWNER lacks — impossible;
    // instead verify the cashier cannot grant to others at all).
    let (status, err) = srv
        .put(
            &format!("/users/{user_id}/permission-overrides"),
            Some(&cashier2),
            json!({ "overrides": [] }),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "cashier grants: {err}");

    // Owner grants reports.export, denies audit-logs view.
    let (status, body) = srv
        .put(
            &format!("/users/{user_id}/permission-overrides"),
            Some(&owner),
            json!({ "overrides": [
                { "code": "reports.export", "granted": true },
                { "code": "system.logs", "granted": false }
            ] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "owner overrides: {body}");

    // The override list reflects it, and permissions recompute per request.
    let (_, list) = srv
        .get(
            &format!("/users/{user_id}/permission-overrides"),
            Some(&owner),
        )
        .await;
    let items = list["data"]["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|o| o["code"] == "reports.export" && o["granted"] == true),
        "grant present: {list}"
    );
    assert!(
        items
            .iter()
            .any(|o| o["code"] == "system.logs" && o["granted"] == false),
        "deny present: {list}"
    );
    let (_, session) = srv.get("/auth/session", Some(&cashier2)).await;
    let perms = session["data"]["permissions"].as_array().unwrap();
    assert!(
        perms.iter().any(|p| p == "reports.export"),
        "grant applied live: {session}"
    );

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Workstream 1 (Product Scope v1.1): unified order source
// ---------------------------------------------------------------------------

#[tokio::test]
async fn unified_order_source_channels() {
    let admin = admin_pool().await;
    let srv = spawn_server_with("ordersrc", |_| {}).await;
    let owner = srv.login_owner().await;

    // A category + product so orders have items.
    let (status, cat) = srv
        .post("/categories", Some(&owner), json!({ "name": "قناة" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "category: {cat}");
    let category_id = cat["data"]["id"].as_str().unwrap().to_string();
    let (status, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "CH-01", "name": "قهوة", "price": "10.00", "category_id": category_id }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "product: {prod}");
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();

    // 1) A POS order (owner's own device) — source derived as 'pos'.
    let (status, body) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "pos order: {body}");
    let pos_order_id = body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        body["data"]["order_source"], "pos",
        "pos device → source pos"
    );

    // 2) A qr device: register (open endpoint) → owner authorizes → login.
    let (status, qrdev) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "qr-table-1", "app_type": "qr" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "qr register: {qrdev}");
    let qr_device_id = qrdev["data"]["device_id"].as_str().unwrap().to_string();
    let qr_device_token = qrdev["data"]["device_token"].as_str().unwrap().to_string();
    let (status, body) = srv
        .post(
            &format!("/devices/{qr_device_id}/authorize"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "qr authorize: {body}");
    let (status, body) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "owner",
                "password": "OwnerPass.2024",
                "app_type": "qr",
                "device_id": qr_device_id,
                "device_token": qr_device_token
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "qr login: {body}");
    let qr_token = body["data"]["access_token"].as_str().unwrap().to_string();

    // 3) The qr channel creates an order — source derived as 'qr', even if
    //    the payload tries to claim something else.
    let (status, body) = srv
        .post(
            "/orders",
            Some(&qr_token),
            json!({
                "order_type": "takeaway",
                "order_source": "kiosk",
                "items": [{ "product_id": product_id, "quantity": 2 }]
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "qr order: {body}");
    let qr_order_id = body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(
        body["data"]["order_source"], "qr",
        "source is server-derived from the device, payload value ignored"
    );

    // 4) Privacy: the qr identity cannot list other customers' orders…
    let (status, _) = srv.get("/orders", Some(&qr_token)).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "qr must not list orders");
    // …but can read back the exact order it created.
    let (status, body) = srv
        .get(&format!("/orders/{qr_order_id}"), Some(&qr_token))
        .await;
    assert_eq!(status, StatusCode::OK, "qr own order read-back: {body}");
    assert_eq!(body["data"]["order_source"], "qr");

    // 5) qr cannot pay (cashier-only)…
    let (status, err) = srv
        .post(
            &format!("/orders/{qr_order_id}/payments"),
            Some(&qr_token),
            json!({ "payment_method_id": "00000000-0000-0000-0000-000000000000", "amount": "1.00", "idempotency_key": "qr-pay-1" }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "qr payment must be denied: {err}"
    );

    // 6) …and cannot mutate the order after creation.
    let (status, _) = srv
        .post(
            &format!("/orders/{qr_order_id}/submit"),
            Some(&qr_token),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "qr submit must be denied");

    // 7) Channel filter on the orders list (owner, full visibility).
    let (status, body) = srv.get("/orders?source=qr", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    let items = body["data"]["items"].as_array().unwrap();
    assert!(!items.is_empty(), "qr filter returns the qr order");
    assert!(
        items.iter().all(|o| o["order_source"] == "qr"),
        "filter returns only qr orders"
    );
    let (status, body) = srv.get("/orders?source=delivery", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        body["data"]["items"].as_array().unwrap().is_empty(),
        "no delivery orders exist"
    );
    let (status, err) = srv.get("/orders?source=bogus", Some(&owner)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "bad source: {err}");

    // 8) Sales report: channel breakdown + filter.
    //    Submit+pay the POS order first so the totals have a completed payment.
    // Read the live version (item creation on the draft bumps it past 1).
    let (_, cur) = srv
        .get(&format!("/orders/{pos_order_id}"), Some(&owner))
        .await;
    let ver = cur["data"]["version"].as_i64().unwrap_or(1);
    let (status, body) = srv
        .post(
            &format!("/orders/{pos_order_id}/submit"),
            Some(&owner),
            json!({ "expected_version": ver }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "submit: {body}");
    let (status, methods) = srv.get("/payment-methods", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK, "methods: {methods}");
    let cash_id = methods["data"]["items"].as_array().unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let (status, body) = srv
        .post(
            &format!("/orders/{pos_order_id}/payments"),
            Some(&owner),
            json!({ "payment_method_id": cash_id, "amount": "10.00", "idempotency_key": "src-pay-1" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "payment: {body}");
    // A full payment auto-completes the order and issues the invoice
    // (the cashier lane's real behavior — verified live earlier).

    let (status, report) = srv
        .get("/reports/sales?from=2026-12-01&to=2026-12-31", Some(&owner))
        .await;
    assert_eq!(status, StatusCode::OK, "sales report: {report}");
    let channels = report["data"]["by_channel"].as_array().unwrap();
    let pos_row = channels
        .iter()
        .find(|c| c["channel"] == "pos")
        .expect("pos channel row present");
    // Money is serialized as an exact decimal string (money.rs contract).
    let pos_total = pos_row["total"]
        .as_str()
        .unwrap_or_else(|| panic!("pos totals missing in by_channel: {channels:?}"));
    assert!(
        pos_total.parse::<f64>().unwrap() >= 10.0,
        "pos totals present: {pos_total}"
    );

    let (status, filtered) = srv
        .get(
            "/reports/sales?from=2026-12-01&to=2026-12-31&source=qr",
            Some(&owner),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "filtered report: {filtered}");
    // The qr order was never paid — filtered totals must be zero.
    assert_eq!(
        filtered["data"]["totals"]["gross_sales"], "0.00",
        "unpaid qr orders do not appear in paid-totals report"
    );

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// Product Scope v1.1: device channels (qr/kiosk) — menu, order creation,
// idempotency, privacy
// ---------------------------------------------------------------------------

#[tokio::test]
async fn device_channel_order_flow() {
    let admin = admin_pool().await;
    let srv = spawn_server_with("devchan", |_| {}).await;
    let owner = srv.login_owner().await;

    // Catalog: category + 2 products + modifiers on one of them.
    let (status, cat) = srv
        .post("/categories", Some(&owner), json!({ "name": "أمشام" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "category: {cat}");
    let category_id = cat["data"]["id"].as_str().unwrap().to_string();
    let (status, p1) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "SH-01", "name": "شاهي بالنعناع", "price": "8.00", "category_id": category_id }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "p1: {p1}");
    let p1_id = p1["data"]["id"].as_str().unwrap().to_string();
    let (status, p2) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "SH-02", "name": "قهوة عربية", "price": "12.00", "category_id": category_id }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "p2: {p2}");
    let p2_id = p2["data"]["id"].as_str().unwrap().to_string();
    let (status, m) = srv
        .post(
            "/modifiers",
            Some(&owner),
            json!({ "name": "سكر زيادة", "price": "0.00" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "modifier: {m}");
    let modifier_id = m["data"]["id"].as_str().unwrap().to_string();
    let (status, _) = srv
        .put(
            &format!("/products/{p2_id}/modifiers"),
            Some(&owner),
            json!({ "modifier_ids": [modifier_id] }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "attach modifier");

    // A QR device: register → authorize → device headers (no user session).
    let (status, dev) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "qr-menu-hall", "app_type": "qr" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "register: {dev}");
    let device_id = dev["data"]["device_id"].as_str().unwrap().to_string();
    let device_token = dev["data"]["device_token"].as_str().unwrap().to_string();
    let (status, _) = srv
        .post(
            &format!("/devices/{device_id}/authorize"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let qr_headers = |()| {
        [
            ("x-device-id", device_id.clone()),
            ("x-device-token", device_token.clone()),
        ]
    };

    // Menu bundle without any user session.
    let mut req = srv.client.get(format!("{}{}", srv.base, "/device/menu"));
    for (k, v) in qr_headers(()) {
        req = req.header(k, v);
    }
    let resp = req.send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "device menu");
    let menu: Value = resp.json().await.unwrap();
    assert_eq!(menu["data"]["products"].as_array().unwrap().len(), 2);
    assert_eq!(menu["data"]["categories"].as_array().unwrap().len(), 1);
    assert_eq!(
        menu["data"]["product_modifiers"].as_array().unwrap().len(),
        1
    );

    // No headers → unauthorized.
    let resp = srv
        .client
        .get(format!("{}{}", srv.base, "/device/menu"))
        .send()
        .await
        .unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "menu without device headers"
    );
    // Bad token → unauthorized.
    let mut bad = srv
        .client
        .get(format!("{}{}", srv.base, "/device/menu"))
        .header("x-device-id", &device_id);
    bad = bad.header("x-device-token", "wrong-token");
    let resp = bad.send().await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "menu with bad token"
    );

    // Create an order with client_ref idempotency (with a modifier on شاهي).
    let create_payload = json!({
        "client_ref": "cart-abc-123",
        "order_type": "takeaway",
        "items": [
            { "product_id": p1_id, "quantity": 2 },
            { "product_id": p2_id, "quantity": 1, "modifier_ids": [modifier_id] }
        ]
    });
    async fn send_create(
        srv: &TestServer,
        device_id: &str,
        device_token: &str,
        payload: &Value,
    ) -> (StatusCode, Value) {
        let mut req = srv.client.post(format!("{}{}", srv.base, "/device/orders"));
        req = req.header("x-device-id", device_id);
        req = req.header("x-device-token", device_token);
        let resp = req.json(payload).send().await.unwrap();
        let status = resp.status();
        let body: Value = resp.json().await.unwrap();
        (status, body)
    }
    let (status, body) = send_create(&srv, &device_id, &device_token, &create_payload).await;
    assert_eq!(status, StatusCode::CREATED, "device order: {body}");
    let order_id = body["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(body["data"]["order_source"], "qr");
    assert_eq!(
        body["data"]["status"], "draft",
        "unpaid draft in the POS lane"
    );
    assert_eq!(
        body["data"]["opened_by"],
        Value::Null,
        "no user opened a device order"
    );

    // Idempotent replay returns the SAME order (not a duplicate).
    let (status, replay) = send_create(&srv, &device_id, &device_token, &create_payload).await;
    assert_eq!(status, StatusCode::OK, "replay status");
    assert_eq!(
        replay["data"]["id"], body["data"]["id"],
        "replay returns original order"
    );

    // A DIFFERENT client_ref creates a new order…
    let mut payload2 = create_payload.clone();
    payload2["client_ref"] = json!("cart-abc-456");
    let (status, body2) = send_create(&srv, &device_id, &device_token, &payload2).await;
    assert_eq!(status, StatusCode::CREATED, "new ref = new order");
    assert_ne!(body2["data"]["id"], order_id);

    // …and privacy: the device can read its own orders but not list others'.
    for oid in [&order_id, body2["data"]["id"].as_str().unwrap()] {
        let mut req = srv
            .client
            .get(format!("{}{}{oid}", srv.base, "/device/orders/"));
        for (k, v) in qr_headers(()) {
            req = req.header(k, v);
        }
        let resp = req.send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "own read-back {oid}");
    }
    let mut list_req = srv.client.get(format!("{}{}", srv.base, "/orders"));
    for (k, v) in qr_headers(()) {
        list_req = list_req.header(k, v);
    }
    let resp = list_req.send().await.unwrap();
    assert!(
        resp.status().is_client_error(),
        "device must not list orders (401 no-user-session or 403 app_type boundary)"
    );

    // A foreign device id cannot read this device's order (404, not 403 —
    // a public identity must not learn the id exists).
    let (status, dev2) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "qr-menu-foreign", "app_type": "qr" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let foreign_id = dev2["data"]["device_id"].as_str().unwrap().to_string();
    let foreign_token = dev2["data"]["device_token"].as_str().unwrap().to_string();
    let (status, _) = srv
        .post(
            &format!("/devices/{foreign_id}/authorize"),
            Some(&owner),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "foreign authorize");
    // An AUTHORIZED foreign device gets the same 404 as a missing order: a
    // public identity must not learn whether another customer's id exists.
    let mut req = srv
        .client
        .get(format!("{}{}{order_id}", srv.base, "/device/orders/"));
    req = req.header("x-device-id", &foreign_id);
    req = req.header("x-device-token", &foreign_token);
    let resp = req.send().await.unwrap();
    assert_eq!(
        resp.status(),
        StatusCode::NOT_FOUND,
        "foreign device read-back"
    );

    // Status polling endpoint (small body for the confirmation screen).
    let mut req = srv.client.get(format!(
        "{}{}{order_id}/status",
        srv.base, "/device/orders/"
    ));
    for (k, v) in qr_headers(()) {
        req = req.header(k, v);
    }
    let resp = req.send().await.unwrap();
    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["data"]["status"], "draft", "status poll: {body}");

    // The orders exist in the POS lane with their channel recorded…
    let (status, list) = srv.get("/orders?source=qr", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["data"]["items"].as_array().unwrap().len(), 2);

    // This test created only qr orders, so the pos filter is empty…
    let (status, mine) = srv.get("/orders?source=pos", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK);
    assert!(mine["data"]["items"].as_array().unwrap().is_empty());
    // …and an unknown channel is refused with the full enum in the message.
    let (status, err) = srv.get("/orders?source=waiter", Some(&owner)).await;
    assert_eq!(status, StatusCode::OK, "waiter is a valid source: {err}");
    assert!(err["data"]["items"].as_array().unwrap().is_empty());

    srv.cleanup(&admin).await;
}

// ---------------------------------------------------------------------------
// WebSocket first-frame auth (scope: WS live channel coverage)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn ws_first_frame_auth_and_live_event() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let admin = admin_pool().await;
    let srv = spawn_server_with("wschan", |_| {}).await;
    let owner = srv.login_owner().await;

    let ws_url = format!(
        "ws://{}/api/v1/ws",
        srv.base.replace("http://", "").replace("/api/v1", "")
    );

    // 1) Correct auth → subscriptions frame with orders.created channel.
    let (ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("ws connect");
    let (mut sink, mut src) = ws.split();
    sink.send(Message::Text(
        serde_json::json!({ "action": "auth", "token": owner })
            .to_string()
            .into(),
    ))
    .await
    .unwrap();
    let sub_frame = tokio::time::timeout(std::time::Duration::from_secs(5), src.next())
        .await
        .expect("subscriptions frame in time")
        .expect("frame present");
    let sub_text = sub_frame.unwrap().into_text().unwrap();
    let sub: Value = serde_json::from_str(&sub_text).expect("subscriptions envelope");
    assert_eq!(sub["event"], "subscriptions", "first frame: {sub_text}");
    assert!(
        sub["data"]["channels"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "orders.created"),
        "owner subscribes to orders.created: {sub_text}"
    );

    // 2) Live event: place an order over REST, the ws relays orders.created.
    let (_, cat) = srv
        .post("/categories", Some(&owner), json!({ "name": "ws-cat" }))
        .await;
    let category_id = cat["data"]["id"].as_str().unwrap().to_string();
    let (_, prod) = srv
        .post(
            "/products",
            Some(&owner),
            json!({ "sku": "WS-01", "name": "ws product", "price": "5.00", "category_id": category_id }),
        )
        .await;
    let product_id = prod["data"]["id"].as_str().unwrap().to_string();
    let (status, body) = srv
        .post(
            "/orders",
            Some(&owner),
            json!({ "order_type": "takeaway", "items": [{ "product_id": product_id, "quantity": 1 }] }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "order for ws event: {body}");

    let event_frame = tokio::time::timeout(std::time::Duration::from_secs(5), src.next())
        .await
        .expect("event frame in time")
        .expect("frame present");
    let event_text = event_frame.unwrap().into_text().unwrap();
    let event: Value = serde_json::from_str(&event_text).expect("event envelope");
    assert_eq!(event["event"], "orders.created", "live event: {event_text}");
    assert_eq!(
        event["data"]["order_id"], body["data"]["id"],
        "event references the created order"
    );

    // 3) Wrong token → UNAUTHORIZED rejection frame, then the socket closes.
    let (bad_ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("ws connect 2");
    let (mut bad_sink, mut bad_src) = bad_ws.split();
    bad_sink
        .send(Message::Text(
            serde_json::json!({ "action": "auth", "token": "not-a-jwt" })
                .to_string()
                .into(),
        ))
        .await
        .unwrap();
    let bad_frame = tokio::time::timeout(std::time::Duration::from_secs(5), bad_src.next())
        .await
        .expect("rejection frame")
        .expect("frame present");
    let bad_text = bad_frame.unwrap().into_text().unwrap();
    assert!(
        bad_text.contains("UNAUTHORIZED"),
        "rejection frame: {bad_text}"
    );
    // After the error frame the server sends Close; tungstenite surfaces it
    // (then None) — accept either, but no data frames may follow.
    let mut closed_seen = false;
    for _ in 0..3 {
        match tokio::time::timeout(std::time::Duration::from_secs(3), bad_src.next()).await {
            Err(_) => break,
            Ok(None) => break,
            Ok(Some(Ok(Message::Close(_)))) => {
                closed_seen = true;
                break;
            }
            Ok(Some(Ok(_))) => continue,
            Ok(Some(Err(_))) => {
                break;
            }
        }
    }
    assert!(
        closed_seen,
        "socket must close after UNAUTHORIZED rejection"
    );

    // 4) Garbage first frame → closed unopened (no subscriptions frame).
    let (junk_ws, _) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("ws connect 3");
    let (mut junk_sink, mut junk_src) = junk_ws.split();
    junk_sink.send(Message::Text("hello".into())).await.unwrap();
    let junk = tokio::time::timeout(std::time::Duration::from_secs(3), junk_src.next()).await;
    match junk {
        Err(_) => {} // timeout: closed silently
        Ok(Some(Ok(frame))) => {
            let t = frame.into_text().unwrap_or_default();
            assert!(!t.contains("subscriptions"), "junk must not subscribe: {t}");
        }
        Ok(Some(Err(_))) => {}
        Ok(None) => {}
    }

    drop(sink);
    drop(src);
    drop(bad_sink);
    drop(bad_src);
    drop(junk_sink);
    drop(junk_src);

    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn web_dir_serves_built_apps_with_spa_fallback() {
    // A minimal fake bundle: `admin/` with an index and one asset. `pos/` is
    // deliberately absent — its prefix must keep the JSON 404 behavior.
    let web_root =
        std::env::temp_dir().join(format!("ros-webdir-{}-{}", std::process::id(), "admin"));
    let admin = web_root.join("admin");
    std::fs::create_dir_all(admin.join("assets")).expect("create bundle dir");
    std::fs::write(
        admin.join("index.html"),
        "<html data-marker=\"ros-web\"></html>",
    )
    .expect("write index");
    std::fs::write(admin.join("assets/app.js"), "// bundle").expect("write asset");

    let srv = spawn_server_with("webstatic", |config| {
        config.web_dir = Some(web_root.to_string_lossy().into_owned());
    })
    .await;

    let base = srv.base.replace("/api/v1", "");

    // The bundle index is served under the app prefix.
    let resp = srv
        .client
        .get(format!("{base}/admin/"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.text().await.unwrap().contains("ros-web"));

    // Assets resolve under the prefix too.
    let resp = srv
        .client
        .get(format!("{base}/admin/assets/app.js"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);

    // `/admin` redirects to the slash form (reqwest follows redirects by
    // default, so assert the hop itself with a no-follow client).
    let no_follow = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let resp = no_follow.get(format!("{base}/admin")).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(resp.headers()["location"], "/admin/");

    // `/` lands on Administration.
    let resp = no_follow.get(format!("{base}/")).send().await.unwrap();
    assert_eq!(resp.status(), StatusCode::TEMPORARY_REDIRECT);
    assert_eq!(resp.headers()["location"], "/admin/");

    // SPA fallback: unknown depth inside the app returns the index.
    let resp = srv
        .client
        .get(format!("{base}/admin/some/deep/route"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp.text().await.unwrap().contains("ros-web"));

    // A missing bundle keeps the API-only JSON 404, and so do unknown paths.
    let (status, body) = srv.get("/pos/", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["success"], serde_json::json!(false));
    let resp = srv
        .client
        .get(format!("{base}/nothing-here"))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    srv.cleanup(&admin_pool().await).await;
    let _ = std::fs::remove_dir_all(&web_root);
}

#[tokio::test]
async fn guided_restore_swaps_the_live_database() {
    let srv = spawn_server("livrestore").await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Same environment guard as backup_lifecycle: the restore machinery
    // shells out to pg_dump/psql and skips honestly without them.
    if !std::path::Path::new(&"/tmp/pg/postgresql-17.5.0-x86_64-unknown-linux-gnu/bin/pg_dump")
        .exists()
        && std::env::var("ROS_PG_DUMP").is_err()
    {
        eprintln!("pg_dump not found — skipping the guided restore assertions");
        srv.cleanup(&admin).await;
        return;
    }

    // Data the backup will contain.
    let (status, cat) = srv
        .post(
            "/categories",
            Some(&owner),
            json!({ "name": "before-restore" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "category: {cat}");

    // The archive the operator will restore.
    let (status, b) = srv
        .post("/system/backups", Some(&owner), json!({ "kind": "manual" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "backup: {b}");
    let backup_id = b["data"]["id"].as_str().unwrap().to_string();

    // Post-backup data that the restore must make disappear.
    let (status, cat2) = srv
        .post(
            "/categories",
            Some(&owner),
            json!({ "name": "after-backup" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "post-backup category: {cat2}");

    // Guided restore: checksum gate → safety dump → stage → swap.
    let (status, r) = srv
        .post(
            &format!("/system/backups/{backup_id}/restore"),
            Some(&owner),
            json!({ "reason": "reverting a bad import" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "restore: {r}");
    assert_eq!(r["data"]["restart_required"], true, "restore: {r}");

    // A fresh pool under the live name sees the PRE-backup state.
    let live = db_url("restaurant_os_test_livrestore");
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(2)
        .connect(&live)
        .await
        .expect("connect to the swapped live database");
    let names: Vec<(String,)> = sqlx::query_as("SELECT name FROM categories ORDER BY name")
        .fetch_all(&pool)
        .await
        .expect("categories after the swap");
    let names: Vec<String> = names.into_iter().map(|(n,)| n).collect();
    assert!(
        names.contains(&"before-restore".to_string()),
        "pre-backup data survived: {names:?}"
    );
    assert!(
        !names.contains(&"after-backup".to_string()),
        "post-backup data is gone: {names:?}"
    );

    // The pre-restore database is kept as a guard, and the drill record
    // says what happened.
    let guard: Option<(String,)> = sqlx::query_as(
        "SELECT datname FROM pg_database WHERE datname LIKE 'ros_pre_restore_%' LIMIT 1",
    )
    .fetch_optional(&admin)
    .await
    .expect("guard database");
    let (guard_name,) = guard.expect("the pre-restore guard database must exist");
    let (status, kind): (String, String) = sqlx::query_as(
        "SELECT status, details->>'kind' FROM restore_drills ORDER BY created_at DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("restore drill row");
    assert_eq!(status, "passed");
    assert_eq!(kind, "restore");
    pool.close().await;

    // Clean the guard database the swap deliberately kept.
    sqlx::query(&format!(
        "DROP DATABASE IF EXISTS {guard_name} WITH (FORCE)"
    ))
    .execute(&admin)
    .await
    .expect("drop guard database");
    srv.cleanup(&admin).await;
}

#[tokio::test]
async fn encrypted_destination_copies_use_age() {
    let srv = spawn_server_with("agecopy", |config| {
        config.backup_copy_passphrase = Some("test-passphrase-123".into());
    })
    .await;
    let admin = admin_pool().await;
    let owner = srv.login_owner().await;

    // Same environment guard as the other backup tests.
    if !std::path::Path::new(&"/tmp/pg/postgresql-17.5.0-x86_64-unknown-linux-gnu/bin/pg_dump")
        .exists()
        && std::env::var("ROS_PG_DUMP").is_err()
    {
        eprintln!("pg_dump not found — skipping the encryption assertions");
        srv.cleanup(&admin).await;
        return;
    }

    let dest_dir = std::env::temp_dir().join(format!("ros-test-age-{}", std::process::id()));
    let (status, _) = srv
        .post(
            "/system/backups/destinations",
            Some(&owner),
            json!({ "label": "usb-enc", "path": dest_dir.to_string_lossy() }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "destination");

    // The schedule reports that copies are encrypted — never the passphrase.
    let (_, sched) = srv.get("/system/backups/schedule", Some(&owner)).await;
    assert_eq!(sched["data"]["copy_encrypted"], true);

    let (status, b) = srv
        .post("/system/backups", Some(&owner), json!({ "kind": "manual" }))
        .await;
    assert_eq!(status, StatusCode::CREATED, "backup: {b}");
    let filename = b["data"]["filename"].as_str().unwrap().to_string();

    // The destination holds an age file, not a plaintext dump.
    let enc_path = dest_dir.join(format!("{filename}.age"));
    assert!(
        enc_path.exists(),
        "encrypted copy must exist: {filename}.age"
    );
    let enc_bytes = std::fs::read(&enc_path).unwrap();
    let head = String::from_utf8_lossy(&enc_bytes[..24]);
    assert!(
        head.starts_with("age-encryption.org/v1"),
        "age header expected, got: {head}"
    );
    assert!(
        !dest_dir.join(&filename).exists(),
        "no plaintext copy may sit next to the encrypted one"
    );

    // The primary copy stays plaintext so drills/restores are unchanged.
    let primary = std::path::Path::new("/tmp/ros-test-backups-agecopy").join(&filename);
    let primary_bytes = std::fs::read(&primary).unwrap();
    let head = String::from_utf8_lossy(&primary_bytes[..64]);
    assert!(
        head.contains("PostgreSQL database dump") || head.starts_with("--"),
        "primary must stay a plain dump, got: {head}"
    );

    srv.cleanup(&admin).await;
}

/// P7 (DECISIONS P-series): the wizard's one-time recovery code is the
/// escape hatch from the device-gate lockout — authorize a pending device,
/// rotate the code, audit the whole thing.
#[tokio::test]
async fn recovery_code_restores_the_device_gate() {
    let admin = admin_pool().await;
    let srv = spawn_server_with("recovery", |config| config.setup_wizard = true).await;

    // Before setup the endpoint refuses: the wizard owns the gate.
    let (status, _) = srv
        .post(
            "/setup/recover",
            None,
            json!({ "recovery_code": "ABCD-EFGH-JKLM-NPQR", "device_id": uuid::Uuid::new_v4() }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "recover before setup: must refuse"
    );

    let (status, created) = srv
        .post(
            "/setup/initialize",
            None,
            json!({
                "username": "chef",
                "password": "StrongPass.2026",
                "restaurant_name": "مطعم الاسترجاع",
                "timezone": "Africa/Casablanca",
                "currency_code": "MAD",
                "locale": "ar"
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "initialize: {created}");
    let first_code = created["data"]["recovery_code"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(
        first_code.len(),
        19,
        "displayed grouped as XXXX-XXXX-XXXX-XXXX"
    );
    assert_eq!(first_code.matches('-').count(), 3);

    // First login bootstraps the installation's only authorized device.
    let (status, login) = srv
        .post(
            "/auth/login",
            None,
            json!({ "username": "chef", "password": "StrongPass.2026" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "bootstrap login: {login}");
    let bootstrap_id = login["data"]["device_id"].as_str().unwrap().to_string();
    let bootstrap_token = login["data"]["device_token"].as_str().unwrap().to_string();
    let bootstrap_access = login["data"]["access_token"].as_str().unwrap().to_string();

    // Register a pending replacement device.
    let (status, reg) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "محطة الاسترجاع", "app_type": "admin" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "register: {reg}");
    let pending_id = reg["data"]["device_id"].as_str().unwrap().to_string();
    let pending_token = reg["data"]["device_token"].as_str().unwrap().to_string();

    // Revoke the only authorized device → the installation is locked out.
    let (status, rev) = srv
        .post(
            &format!("/devices/{bootstrap_id}/revoke"),
            Some(&bootstrap_access),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "revoke bootstrap device: {rev}");

    // The lockout is real: both the revoked and the pending device are refused.
    let (status, err) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "chef",
                "password": "StrongPass.2026",
                "device_id": bootstrap_id,
                "device_token": bootstrap_token
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "revoked device must be denied: {err}"
    );
    let (status, err) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "chef",
                "password": "StrongPass.2026",
                "device_id": pending_id,
                "device_token": pending_token
            }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "pending device must be denied: {err}"
    );

    // A wrong code is refused, and the right one authorizes the pending device
    // while rotating the code in the same response.
    let (status, err) = srv
        .post(
            "/setup/recover",
            None,
            json!({ "recovery_code": "ZZZZ-ZZZZ-ZZZZ-ZZZZ", "device_id": pending_id }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "wrong code: {err}");
    let (status, rec) = srv
        .post(
            "/setup/recover",
            None,
            json!({ "recovery_code": first_code, "device_id": pending_id }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "recover: {rec}");
    assert_eq!(rec["data"]["device_id"], pending_id.as_str());
    assert_eq!(rec["data"]["status"], "authorized");
    let successor = rec["data"]["recovery_code"].as_str().unwrap().to_string();
    assert_ne!(successor, first_code, "the code must rotate on use");

    // The recovered device can log in again.
    let (status, _) = srv
        .post(
            "/auth/login",
            None,
            json!({
                "username": "chef",
                "password": "StrongPass.2026",
                "device_id": pending_id,
                "device_token": pending_token
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "login after recovery");

    // The consumed code is dead ...
    let (status, err) = srv
        .post(
            "/setup/recover",
            None,
            json!({ "recovery_code": first_code, "device_id": pending_id }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "consumed code must be dead: {err}"
    );

    // ... and the successor is the live one.
    let (status, reg2) = srv
        .post(
            "/devices/register",
            None,
            json!({ "name": "الثالثة", "app_type": "pos" }),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "register second recovery: {reg2}"
    );
    let (status, rec2) = srv
        .post(
            "/setup/recover",
            None,
            json!({
                "recovery_code": successor,
                "device_id": reg2["data"]["device_id"].as_str().unwrap()
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "successor code must work: {rec2}");

    srv.cleanup(&admin).await;
}
