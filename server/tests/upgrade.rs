//! Upgrade-path gate (§6): a database left at the previous release's schema
//! (N-1) must survive the next start — which applies the pending migrations —
//! with its data intact.
//!
//! The test builds the database with every migration except the newest one,
//! seeds rows that look like real POS history, then starts the actual
//! `ros-server` binary against it and waits for its health probe. That makes
//! the migration path under test the same one an installed restaurant takes
//! after an update: `main` applies the migrations before serving.
//!
//! Afterwards it re-checks what the application relies on: every embedded
//! migration recorded with its exact checksum, the seeded money and audit rows
//! unchanged, no orphaned foreign keys, and the idempotency constraint still
//! rejecting a replayed payment.
//!
//! PostgreSQL only. Without an admin connection the test prints a skip line
//! instead of failing, so it stays runnable on a laptop with no database.

use std::borrow::Cow;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::Row;

/// The same embedded migration set the server binary ships.
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

const DB_NAME: &str = "restaurant_os_test_upgrade_path";
const USER_ID: &str = "22222222-2222-4222-8222-222222222222";
const PRODUCT_ID: &str = "33333333-3333-4333-8333-333333333333";
const ORDER_ID: &str = "11111111-1111-4111-8111-111111111111";
const IDEMPOTENCY_KEY: &str = "upgrade-seed-1";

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

/// A port nobody is listening on — the server under test binds it.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind an ephemeral port");
    listener.local_addr().expect("local addr").port()
}

/// Child process guard: a failing assertion must never leave a server behind.
struct ServerProcess {
    child: Child,
    log: PathBuf,
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.log);
    }
}

/// Seed one completed POS order as the previous release would have written it:
/// a cashier opened it, one item was sent, cash settled it in full, and the
/// audit trail recorded it.
async fn seed_previous_release(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO users (id, username, full_name, locale) \
         VALUES ($1::uuid, 'upgrade.pos', 'Upgrade POS', 'ar')",
    )
    .bind(USER_ID)
    .execute(pool)
    .await
    .expect("seed user");

    sqlx::query(
        "INSERT INTO products (id, sku, name, price) \
         VALUES ($2::uuid, 'UPG-001', 'شاي', 12.50)",
    )
    .bind(USER_ID)
    .bind(PRODUCT_ID)
    .execute(pool)
    .await
    .expect("seed product");

    // total = net_total + tax_total (the invariant migration 0010 enforces).
    sqlx::query(
        "INSERT INTO orders \
             (id, order_number, status, order_type, guest_count, opened_by, \
              subtotal, net_total, discount_total, tax_total, total, paid_total, completed_at) \
         VALUES ($1::uuid, 990001, 'completed', 'dine_in', 2, $2::uuid, \
                 12.50, 12.50, 0, 0, 12.50, 12.50, now())",
    )
    .bind(ORDER_ID)
    .bind(USER_ID)
    .execute(pool)
    .await
    .expect("seed order");

    sqlx::query(
        "INSERT INTO order_items \
             (order_id, product_id, product_name, unit_price, quantity, line_total, status) \
         VALUES ($1::uuid, $2::uuid, 'شاي', 12.50, 1, 12.50, 'sent')",
    )
    .bind(ORDER_ID)
    .bind(PRODUCT_ID)
    .execute(pool)
    .await
    .expect("seed order item");

    sqlx::query(
        "INSERT INTO payments \
             (order_id, payment_method_id, amount, currency, idempotency_key, received_by) \
         SELECT $1::uuid, pm.id, 12.50, 'SAR', $2, $3::uuid \
         FROM payment_methods pm WHERE pm.code = 'cash'",
    )
    .bind(ORDER_ID)
    .bind(IDEMPOTENCY_KEY)
    .bind(USER_ID)
    .execute(pool)
    .await
    .expect("seed payment");

    sqlx::query(
        "INSERT INTO audit_logs (user_id, username, action, entity_type, entity_id, details) \
         VALUES ($1::uuid, 'upgrade.pos', 'order.completed', 'order', $2::uuid, \
                 '{\"seeded_by\": \"upgrade-test\"}'::jsonb)",
    )
    .bind(USER_ID)
    .bind(ORDER_ID)
    .execute(pool)
    .await
    .expect("seed audit log");
}

/// Everything that must survive the upgrade byte for byte.
#[derive(Debug, PartialEq, Eq)]
struct Fingerprint {
    orders: i64,
    order_total: String,
    order_net_total: String,
    order_paid_total: String,
    order_items: i64,
    payments: i64,
    payment_total: String,
    users: i64,
    audit_rows: i64,
}

async fn fingerprint(pool: &PgPool) -> Fingerprint {
    let row: (i64, String, String, String, i64, i64, String, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM orders), \
                (SELECT COALESCE(sum(total), 0) FROM orders)::text, \
                (SELECT COALESCE(sum(net_total), 0) FROM orders)::text, \
                (SELECT COALESCE(sum(paid_total), 0) FROM orders)::text, \
                (SELECT count(*) FROM order_items), \
                (SELECT count(*) FROM payments), \
                (SELECT COALESCE(sum(amount), 0) FROM payments)::text, \
                (SELECT count(*) FROM users), \
                (SELECT count(*) FROM audit_logs)",
    )
    .fetch_one(pool)
    .await
    .expect("read data fingerprint");

    Fingerprint {
        orders: row.0,
        order_total: row.1,
        order_net_total: row.2,
        order_paid_total: row.3,
        order_items: row.4,
        payments: row.5,
        payment_total: row.6,
        users: row.7,
        audit_rows: row.8,
    }
}

/// Start the real server binary and wait until it answers its health probe —
/// proof that it got past connecting and migrating, not just that the port
/// opened.
async fn wait_until_healthy(server: &mut ServerProcess, base: &str) {
    let client = reqwest::Client::new();
    let deadline = Instant::now() + Duration::from_secs(120);

    loop {
        if let Some(status) = server.child.try_wait().expect("poll server") {
            let log = std::fs::read_to_string(&server.log).unwrap_or_default();
            panic!("ros-server exited during startup ({status}); log:\n{log}");
        }
        if let Ok(response) = client.get(format!("{base}/system/health")).send().await {
            if response.status().is_success() {
                return;
            }
        }
        if Instant::now() > deadline {
            let log = std::fs::read_to_string(&server.log).unwrap_or_default();
            panic!("ros-server did not become healthy within 120s; log:\n{log}");
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn upgrade_from_the_previous_release_preserves_data() {
    let admin = match PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url())
        .await
    {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("skip upgrade-path test: no PostgreSQL admin connection ({error})");
            return;
        }
    };

    sqlx::query(&format!("DROP DATABASE IF EXISTS {DB_NAME} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop stale test database");
    sqlx::query(&format!("CREATE DATABASE {DB_NAME}"))
        .execute(&admin)
        .await
        .expect("create test database");

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&db_url(DB_NAME))
        .await
        .expect("connect to test database");

    let mut versions: Vec<i64> = MIGRATOR.iter().map(|m| m.version).collect();
    versions.sort_unstable();
    assert!(
        versions.len() > 1,
        "the upgrade gate needs at least one previous release schema"
    );
    let latest = *versions.last().expect("migration versions");
    let previous = versions[versions.len() - 2];

    // Schema of the release before this one: everything except the newest file.
    let baseline = sqlx::migrate::Migrator {
        migrations: Cow::Owned(
            MIGRATOR
                .iter()
                .filter(|m| m.version <= previous)
                .cloned()
                .collect(),
        ),
        ignore_missing: false,
        locking: true,
        no_tx: false,
    };
    baseline
        .run(&pool)
        .await
        .expect("apply the previous release schema");
    let (baseline_version,): (i64,) =
        sqlx::query_as("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .expect("read baseline schema version");
    assert_eq!(
        baseline_version, previous,
        "the baseline must stop at schema N-1 ({previous})"
    );

    seed_previous_release(&pool).await;
    let before = fingerprint(&pool).await;
    assert_eq!(before.orders, 1, "seed must produce one order");
    assert_eq!(before.payments, 1, "seed must produce one payment");

    // Boot the release under test. It applies migration N on startup — the
    // exact code path an updated installation runs.
    let port = free_port();
    let base = format!("http://127.0.0.1:{port}/api/v1");
    let log_path =
        std::env::temp_dir().join(format!("ros-upgrade-{}-{port}.log", std::process::id()));
    let log = std::fs::File::create(&log_path).expect("create server log");
    let log_copy = log.try_clone().expect("dup server log");
    let child = Command::new(env!("CARGO_BIN_EXE_ros-server"))
        .env("ROS_DATABASE_URL", db_url(DB_NAME))
        .env("ROS_ENV", "development")
        .env("ROS_ALLOW_INSECURE_DEFAULTS", "1")
        .env("ROS_JWT_SECRET", "upgrade-test-secret-0123456789abcdef")
        .env("ROS_SETUP_WIZARD", "true")
        .env("ROS_BIND_ADDR", format!("127.0.0.1:{port}"))
        .env("ROS_PUBLIC_URL", format!("http://127.0.0.1:{port}"))
        .env(
            "ROS_BACKUP_DIR",
            std::env::temp_dir().join(format!("ros-upgrade-backups-{port}")),
        )
        .env("ROS_LOG_LEVEL", "warn")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_copy))
        .spawn()
        .expect("spawn ros-server");
    let mut server = ServerProcess {
        child,
        log: log_path,
    };

    wait_until_healthy(&mut server, &base).await;

    // The release under test recorded every migration, newest included.
    let (schema_version,): (i64,) =
        sqlx::query_as("SELECT COALESCE(MAX(version), 0) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .expect("read upgraded schema version");
    assert_eq!(
        schema_version, latest,
        "server startup must apply migration N ({latest})"
    );

    let rows =
        sqlx::query("SELECT version, success, checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(&pool)
            .await
            .expect("read applied migrations");
    assert_eq!(
        rows.len(),
        MIGRATOR.migrations.len(),
        "every embedded migration must be recorded once"
    );
    for (migration, row) in MIGRATOR.migrations.iter().zip(rows.iter()) {
        let version: i64 = row.get("version");
        let success: bool = row.get("success");
        let checksum: Vec<u8> = row.get("checksum");
        assert_eq!(version, migration.version);
        assert!(success, "migration {version} did not complete");
        assert_eq!(
            checksum.as_slice(),
            migration.checksum.as_ref(),
            "migration {version} was edited after release (checksum drift)"
        );
    }

    // A restart onto an already-migrated database is a no-op, not an error.
    MIGRATOR
        .run(&pool)
        .await
        .expect("re-running migrations after the upgrade must be a no-op");

    // History is unchanged by the upgrade.
    assert_eq!(
        before,
        fingerprint(&pool).await,
        "the upgrade must not change existing rows or totals"
    );
    let (order_total, order_net, order_paid, order_status): (String, String, String, String) =
        sqlx::query_as(
            "SELECT total::text, net_total::text, paid_total::text, status \
             FROM orders WHERE id = $1::uuid",
        )
        .bind(ORDER_ID)
        .fetch_one(&pool)
        .await
        .expect("read upgraded order");
    assert_eq!(
        (
            order_total.as_str(),
            order_net.as_str(),
            order_paid.as_str(),
            order_status.as_str()
        ),
        ("12.50", "12.50", "12.50", "completed"),
        "the settled order must survive the upgrade unchanged"
    );
    let (payment_total,): (String,) =
        sqlx::query_as("SELECT sum(amount)::text FROM payments WHERE order_id = $1::uuid")
            .bind(ORDER_ID)
            .fetch_one(&pool)
            .await
            .expect("read upgraded payment");
    assert_eq!(payment_total, "12.50");

    // Referential integrity the application depends on.
    let orphans: (i64, i64, i64) = sqlx::query_as(
        "SELECT \
            (SELECT count(*) FROM orders o \
             LEFT JOIN users u ON u.id = o.opened_by \
             WHERE o.opened_by IS NOT NULL AND u.id IS NULL), \
            (SELECT count(*) FROM order_items i \
             LEFT JOIN orders o ON o.id = i.order_id WHERE o.id IS NULL), \
            (SELECT count(*) FROM payments p \
             LEFT JOIN orders o ON o.id = p.order_id WHERE o.id IS NULL)",
    )
    .fetch_one(&pool)
    .await
    .expect("read referential integrity");
    assert_eq!(
        orphans,
        (0, 0, 0),
        "the upgrade must not orphan order, item or payment rows"
    );
    let (broken_totals,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM orders WHERE total <> net_total + tax_total")
            .fetch_one(&pool)
            .await
            .expect("read totals invariant");
    assert_eq!(broken_totals, 0, "order totals invariant must still hold");

    // Replayed settlement is still rejected by the unique idempotency index.
    let replay = sqlx::query(
        "INSERT INTO payments \
             (order_id, payment_method_id, amount, currency, idempotency_key, received_by) \
         SELECT order_id, payment_method_id, amount, currency, idempotency_key, received_by \
         FROM payments WHERE idempotency_key = $1",
    )
    .bind(IDEMPOTENCY_KEY)
    .execute(&pool)
    .await;
    let error = replay.expect_err("a duplicate idempotency key must be rejected");
    let code = error.as_database_error().and_then(|e| e.code());
    assert_eq!(
        code.as_deref(),
        Some("23505"),
        "expected a unique violation, got: {error}"
    );

    drop(server);
    pool.close().await;
    sqlx::query(&format!("DROP DATABASE IF EXISTS {DB_NAME} WITH (FORCE)"))
        .execute(&admin)
        .await
        .expect("drop test database");
}
