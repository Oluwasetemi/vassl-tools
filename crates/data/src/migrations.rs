use anyhow::{bail, Context as _, Result};
use rusqlite::Connection;

pub(crate) const LATEST_VERSION: i64 = 16;

/// One forward-only schema step.
///
/// `version` is stored in `schema_migrations` and must never change once released: append new
/// steps with the next version instead of editing or reordering old ones.
struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

const BOOKKEEPING: &str = r#"CREATE TABLE IF NOT EXISTS schema_migrations (
        version INTEGER PRIMARY KEY,
        applied_at TEXT NOT NULL
    )"#;

// Applied migrations are history and are never edited. Version 6 gives
// `quotations.exchange_rate_jmd` a default of 156, the previous app's "use the configured rate"
// sentinel. Every insert passes the rate explicitly, so that default is never used; the app's
// default lives in `vassl_tools_core::DEFAULT_EXCHANGE_RATE_JMD`, and legacy imports translate 156.
const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "create_settings",
        sql: r#"CREATE TABLE IF NOT EXISTS settings (
        key TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    )"#,
    },
    Migration {
        version: 2,
        name: "create_suppliers",
        sql: r#"CREATE TABLE IF NOT EXISTS suppliers (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        contact_person TEXT,
        email TEXT,
        phone TEXT,
        address TEXT,
        notes TEXT,
        created_at TEXT NOT NULL
    )"#,
    },
    Migration {
        version: 3,
        name: "create_projects",
        sql: r#"CREATE TABLE IF NOT EXISTS projects (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        client_name TEXT NOT NULL,
        client_address TEXT,
        client_attn TEXT,
        client_tel TEXT,
        description TEXT,
        status TEXT NOT NULL DEFAULT 'active',
        created_at TEXT NOT NULL,
        date_started TEXT,
        date_completed TEXT,
        technicians TEXT,
        client_contact TEXT,
        vassl_contact TEXT,
        signedoff_date TEXT
    )"#,
    },
    Migration {
        version: 4,
        name: "create_products",
        sql: r#"CREATE TABLE IF NOT EXISTS products (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        sku TEXT UNIQUE NOT NULL,
        name TEXT NOT NULL,
        category TEXT,
        unit TEXT NOT NULL,
        min_stock_level REAL NOT NULL DEFAULT 0,
        description TEXT,
        notes TEXT,
        preferred_supplier_id INTEGER REFERENCES suppliers(id),
        created_at TEXT NOT NULL,
        model_number TEXT,
        part_number TEXT,
        duty_percent REAL NOT NULL DEFAULT 0,
        end_of_life INTEGER NOT NULL DEFAULT 0,
        replacement TEXT
    )"#,
    },
    Migration {
        version: 5,
        name: "create_stock_entries",
        sql: r#"CREATE TABLE IF NOT EXISTS stock_entries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        product_id INTEGER NOT NULL REFERENCES products(id),
        quantity REAL NOT NULL,
        unit_cost_usd REAL NOT NULL,
        supplier TEXT,
        acquired_at TEXT NOT NULL,
        acquisition_type TEXT NOT NULL,
        project_id INTEGER REFERENCES projects(id),
        invoice_ref TEXT,
        notes TEXT
    )"#,
    },
    Migration {
        version: 6,
        name: "create_quotations",
        sql: r#"CREATE TABLE IF NOT EXISTS quotations (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        project_id INTEGER NOT NULL REFERENCES projects(id),
        reference_number TEXT UNIQUE NOT NULL,
        status TEXT NOT NULL DEFAULT 'draft',
        notes TEXT,
        quotation_date TEXT,
        exchange_rate_jmd REAL NOT NULL DEFAULT 156,
        discount_percent REAL NOT NULL DEFAULT 0,
        gct_percent REAL NOT NULL DEFAULT 15,
        validity_days INTEGER NOT NULL DEFAULT 30,
        created_by TEXT NOT NULL,
        created_at TEXT NOT NULL,
        updated_at TEXT NOT NULL
    )"#,
    },
    Migration {
        version: 7,
        name: "create_quotation_items",
        sql: r#"CREATE TABLE IF NOT EXISTS quotation_items (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        quotation_id INTEGER NOT NULL REFERENCES quotations(id) ON DELETE CASCADE,
        product_id INTEGER REFERENCES products(id),
        description TEXT NOT NULL,
        quantity REAL NOT NULL,
        unit TEXT,
        unit_price_usd REAL NOT NULL,
        discount_percent REAL NOT NULL DEFAULT 0,
        total_usd REAL NOT NULL
    )"#,
    },
    Migration {
        version: 8,
        name: "create_price_book_entries",
        sql: r#"CREATE TABLE IF NOT EXISTS price_book_entries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        product_id INTEGER NOT NULL REFERENCES products(id),
        quantity REAL NOT NULL DEFAULT 1,
        cost_price_usd REAL NOT NULL,
        duty_cost_usd REAL NOT NULL DEFAULT 0,
        markup_percent REAL NOT NULL DEFAULT 30,
        selling_price_usd REAL NOT NULL,
        effective_date TEXT NOT NULL,
        notes TEXT,
        currency TEXT NOT NULL DEFAULT 'USD'
    )"#,
    },
    Migration {
        version: 9,
        name: "create_users",
        sql: r#"CREATE TABLE IF NOT EXISTS users (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        username TEXT UNIQUE NOT NULL,
        password_hash TEXT NOT NULL,
        is_admin INTEGER NOT NULL DEFAULT 0,
        can_inventory INTEGER NOT NULL DEFAULT 0,
        can_pricebook INTEGER NOT NULL DEFAULT 0,
        can_quotations INTEGER NOT NULL DEFAULT 0,
        allow_delete INTEGER NOT NULL DEFAULT 0,
        allow_price_edit INTEGER NOT NULL DEFAULT 0,
        must_change_password INTEGER NOT NULL DEFAULT 0,
        is_active INTEGER NOT NULL DEFAULT 1,
        created_at TEXT NOT NULL
    )"#,
    },
    Migration {
        version: 10,
        name: "create_audit_log",
        sql: r#"CREATE TABLE IF NOT EXISTS audit_log (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        table_name TEXT NOT NULL,
        record_id INTEGER NOT NULL,
        action TEXT NOT NULL,
        changed_by TEXT NOT NULL,
        changed_at TEXT NOT NULL,
        old_value TEXT,
        new_value TEXT
    )"#,
    },
    Migration {
        version: 11,
        name: "index_products_search",
        sql: "CREATE INDEX IF NOT EXISTS idx_products_search ON products(sku, name, category)",
    },
    Migration {
        version: 12,
        name: "index_stock_entries_product",
        sql: "CREATE INDEX IF NOT EXISTS idx_stock_entries_product ON stock_entries(product_id, acquired_at)",
    },
    Migration {
        version: 13,
        name: "index_quotations_project",
        sql: "CREATE INDEX IF NOT EXISTS idx_quotations_project ON quotations(project_id, updated_at)",
    },
    Migration {
        version: 14,
        name: "index_price_book_product",
        sql: "CREATE INDEX IF NOT EXISTS idx_price_book_product ON price_book_entries(product_id, effective_date)",
    },
    Migration {
        version: 15,
        name: "index_audit_log_changed_at",
        sql: "CREATE INDEX IF NOT EXISTS idx_audit_log_changed_at ON audit_log(changed_at)",
    },
    Migration {
        version: 16,
        name: "ensure_users_table",
        // Early rewrite databases ran 14 positional migrations before `create_users` was inserted
        // at version 9, so `schema_migrations` recorded 1..=15 without ever creating `users`.
        sql: r#"CREATE TABLE IF NOT EXISTS users (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        username TEXT UNIQUE NOT NULL,
        password_hash TEXT NOT NULL,
        is_admin INTEGER NOT NULL DEFAULT 0,
        can_inventory INTEGER NOT NULL DEFAULT 0,
        can_pricebook INTEGER NOT NULL DEFAULT 0,
        can_quotations INTEGER NOT NULL DEFAULT 0,
        allow_delete INTEGER NOT NULL DEFAULT 0,
        allow_price_edit INTEGER NOT NULL DEFAULT 0,
        must_change_password INTEGER NOT NULL DEFAULT 0,
        is_active INTEGER NOT NULL DEFAULT 1,
        created_at TEXT NOT NULL
    )"#,
    },
];

/// Applies every pending migration, each inside its own transaction together with its
/// `schema_migrations` row, so a crash can never leave a step half-applied or unrecorded.
///
/// # Errors
///
/// Fails when the input is refused (the message says why), or the database cannot be read or
/// written.
pub fn migrate(conn: &Connection) -> Result<()> {
    crate::session::init(conn)?;
    conn.execute_batch(BOOKKEEPING)?;
    let max_recorded: Option<i64> =
        conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
            row.get(0)
        })?;
    if let Some(max) = max_recorded.filter(|&version| version > LATEST_VERSION) {
        bail!(
            "This database was created by a newer version of VASSL Tools \
             (schema version {max}, supported up to {LATEST_VERSION}). \
             Update the app before opening it."
        );
    }
    for migration in MIGRATIONS {
        let applied: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
            [migration.version],
            |row| row.get(0),
        )?;
        if applied {
            continue;
        }

        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(migration.sql).with_context(|| {
            format!(
                "migration {} ({}) failed",
                migration.version, migration.name
            )
        })?;
        tx.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            (migration.version, chrono::Utc::now().to_rfc3339()),
        )?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_unique_and_ascending() {
        let versions: Vec<i64> = MIGRATIONS.iter().map(|m| m.version).collect();
        assert!(
            versions.windows(2).all(|pair| pair[0] < pair[1]),
            "{versions:?}"
        );
        assert_eq!(versions.first(), Some(&1));
    }

    #[test]
    fn migrate_is_idempotent_and_records_each_step() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let recorded: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(recorded, MIGRATIONS.len() as i64);
    }

    #[test]
    fn latest_version_matches_last_migration() {
        assert_eq!(MIGRATIONS.last().map(|m| m.version), Some(LATEST_VERSION));
    }

    #[test]
    fn migrate_rejects_newer_schema_versions() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, '2026-01-01T00:00:00Z')",
            [LATEST_VERSION + 1],
        )
        .unwrap();
        let err = migrate(&conn).unwrap_err();
        assert!(err.to_string().contains("newer version"), "{err}");
    }

    #[test]
    fn migrate_heals_missing_users_table_when_versions_1_to_15_are_recorded() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        conn.execute_batch(
            "DROP TABLE users;
             DELETE FROM schema_migrations WHERE version = 16;",
        )
        .unwrap();

        migrate(&conn).unwrap();
        assert_eq!(crate::user_count(&conn).unwrap(), 0);
    }
}
