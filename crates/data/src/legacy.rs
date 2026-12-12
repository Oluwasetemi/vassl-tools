//! One-time import from the previous VASSL Tools release.
//!
//! The last legacy release kept its database at `<data_local_dir>/VASSL/0-global/db.sqlite`,
//! while earlier releases used `<data_dir>/Vassl/db/0-<channel>/db.sqlite`. Its tables use the
//! same names and columns as this schema, so the import copies rows across with their ids intact,
//! inside one transaction. It runs only into an empty database and only once.

use anyhow::{bail, Context as _, Result};
use rusqlite::Connection;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use crate::{get_setting, set_setting};

const IMPORT_MARKER: &str = "legacy_import.source";

/// Copied in dependency order so parents exist before children.
const TABLES: &[&str] = &[
    "settings",
    "users",
    "suppliers",
    "projects",
    "products",
    "stock_entries",
    "price_book_entries",
    "quotations",
    "quotation_items",
    "audit_log",
];

/// Tables whose rows mean "this database is already in use".
const DATA_TABLES: &[&str] = &[
    "users",
    "suppliers",
    "projects",
    "products",
    "stock_entries",
    "price_book_entries",
    "quotations",
];

const RELEASE_CHANNELS: &[&str] = &["stable", "preview", "nightly", "dev"];

/// What the startup import did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyImport {
    /// No database from the old app was found.
    NotFound,
    /// The current database already has data, or an earlier import ran.
    Skipped,
    Imported(ImportReport),
    /// The import was rolled back; the app starts with the current database unchanged.
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportReport {
    pub source: PathBuf,
    /// Rows copied per table, for tables that had any.
    pub rows: Vec<(String, usize)>,
}

impl ImportReport {
    #[must_use]
    pub fn count(&self, table: &str) -> usize {
        self.rows
            .iter()
            .find(|(name, _)| name == table)
            .map_or(0, |(_, rows)| *rows)
    }
}

/// Old database locations, checking `<data_local_dir>/VASSL/0-global/db.sqlite` first and
/// falling back to channel databases sorted most recently used first.
#[must_use]
pub fn legacy_candidates_in(
    data_local_dir: Option<&Path>,
    data_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut results = Vec::new();
    let mut seen = HashSet::new();
    let mut push_if_new = |path: PathBuf| {
        let Ok(meta) = std::fs::metadata(&path) else {
            return;
        };
        if !meta.is_file() {
            return;
        }
        let key = path.canonicalize().unwrap_or_else(|_| path.clone());
        if seen.insert(key) {
            results.push(path);
        }
    };

    for dir in [data_local_dir, data_dir].into_iter().flatten() {
        push_if_new(dir.join("VASSL").join("0-global").join("db.sqlite"));
    }

    let mut channel_found: Vec<(std::time::SystemTime, PathBuf)> = [data_dir, data_local_dir]
        .into_iter()
        .flatten()
        .flat_map(|dir| {
            RELEASE_CHANNELS.iter().map(move |channel| {
                dir.join("Vassl")
                    .join("db")
                    .join(format!("0-{channel}"))
                    .join("db.sqlite")
            })
        })
        .filter_map(|path| {
            let meta = std::fs::metadata(&path).ok()?;
            if !meta.is_file() {
                return None;
            }
            let modified = meta.modified().ok()?;
            Some((modified, path))
        })
        .collect();
    channel_found.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    for (_, path) in channel_found {
        push_if_new(path);
    }
    results
}

/// Old database locations under `data_dir`, most recently used first.
#[must_use]
pub fn legacy_candidates(data_dir: &Path) -> Vec<PathBuf> {
    legacy_candidates_in(Some(data_dir), Some(data_dir))
}

/// The old app's database on this machine, if there is one.
#[must_use]
pub fn find_legacy_database() -> Option<PathBuf> {
    legacy_candidates_in(
        dirs::data_local_dir().as_deref(),
        dirs::data_dir().as_deref(),
    )
    .into_iter()
    .next()
}

/// Imports `source` into `conn` when `conn` is empty and nothing was imported before.
pub fn import_if_fresh(conn: &mut Connection, source: Option<&Path>) -> LegacyImport {
    let Some(source) = source else {
        return LegacyImport::NotFound;
    };
    match should_import(conn, source) {
        Ok(false) => return LegacyImport::Skipped,
        Ok(true) => {}
        Err(err) => return LegacyImport::Failed(format!("{err:#}")),
    }
    match import(conn, source) {
        Ok(report) => LegacyImport::Imported(report),
        Err(err) => LegacyImport::Failed(format!("{err:#}")),
    }
}

fn should_import(conn: &Connection, source: &Path) -> Result<bool> {
    if get_setting(conn, IMPORT_MARKER)?.is_some() {
        return Ok(false);
    }
    if same_file(conn, source) {
        return Ok(false);
    }
    for table in DATA_TABLES {
        let has_rows: bool = conn.query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM main.{table})"),
            [],
            |row| row.get(0),
        )?;
        if has_rows {
            return Ok(false);
        }
    }
    Ok(true)
}

fn same_file(conn: &Connection, source: &Path) -> bool {
    let current = conn.path().map(PathBuf::from);
    match (current, source.canonicalize()) {
        (Some(current), Ok(source)) => current.canonicalize().is_ok_and(|c| c == source),
        _ => false,
    }
}

/// Copies every known table from `source`. All-or-nothing.
///
/// # Errors
///
/// Fails when the database cannot be read or written.
pub fn import(conn: &mut Connection, source: &Path) -> Result<ImportReport> {
    let source_str = source
        .to_str()
        .context("old database path is not valid UTF-8")?;
    conn.execute("ATTACH DATABASE ?1 AS legacy", [source_str])
        .with_context(|| format!("could not open {}", source.display()))?;
    // Old rows may point at parents that no longer exist; repair them after copying.
    conn.pragma_update(None, "foreign_keys", "OFF")?;

    let result = copy_all(conn, source);

    let restore = conn
        .pragma_update(None, "foreign_keys", "ON")
        .and_then(|()| conn.execute_batch("DETACH DATABASE legacy"));
    let report = result?;
    restore.context("failed to detach the old database")?;
    Ok(report)
}

fn copy_all(conn: &mut Connection, source: &Path) -> Result<ImportReport> {
    let tx = conn.transaction()?;
    let legacy_tables = table_names(&tx, "legacy")?;
    let mut rows = Vec::new();

    for table in TABLES
        .iter()
        .filter(|table| legacy_tables.contains(**table))
    {
        let shared = shared_columns(&tx, table)?;
        if shared.is_empty() {
            continue;
        }
        let columns = shared.join(", ");
        let verb = if *table == "settings" {
            "INSERT OR IGNORE"
        } else {
            "INSERT"
        };
        let copied = tx
            .execute(
                &format!(
                    "{verb} INTO main.{table} ({columns}) SELECT {columns} FROM legacy.{table}"
                ),
                [],
            )
            .with_context(|| format!("copying {table}"))?;
        if copied > 0 {
            rows.push(((*table).to_owned(), copied));
        }
    }

    repair_dangling_references(&tx)?;
    normalize_legacy_exchange_rates(&tx)?;
    let broken: i64 = tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |row| {
        row.get(0)
    })?;
    if broken > 0 {
        bail!("{broken} imported rows still reference missing records");
    }

    set_setting(&tx, IMPORT_MARKER, &source.display().to_string())?;
    tx.commit()?;
    Ok(ImportReport {
        source: source.to_path_buf(),
        rows,
    })
}

/// Keeps as much history as possible while satisfying this schema's foreign keys.
fn repair_dangling_references(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE products SET preferred_supplier_id = NULL
            WHERE preferred_supplier_id IS NOT NULL
              AND preferred_supplier_id NOT IN (SELECT id FROM suppliers);
         UPDATE stock_entries SET project_id = NULL
            WHERE project_id IS NOT NULL AND project_id NOT IN (SELECT id FROM projects);
         UPDATE quotation_items SET product_id = NULL
            WHERE product_id IS NOT NULL AND product_id NOT IN (SELECT id FROM products);
         DELETE FROM quotation_items WHERE quotation_id NOT IN (SELECT id FROM quotations);
         DELETE FROM stock_entries WHERE product_id NOT IN (SELECT id FROM products);
         DELETE FROM price_book_entries WHERE product_id NOT IN (SELECT id FROM products);",
    )?;

    let orphaned: i64 = conn.query_row(
        "SELECT COUNT(*) FROM quotations WHERE project_id NOT IN (SELECT id FROM projects)",
        [],
        |row| row.get(0),
    )?;
    if orphaned > 0 {
        conn.execute(
            "INSERT INTO projects (name, client_name, description, status, created_at) \
             VALUES ('Imported quotations', 'Unknown client', \
                     'Holds quotations whose project was missing in the old database', \
                     'active', ?1)",
            [chrono::Utc::now().to_rfc3339()],
        )?;
        let project_id = conn.last_insert_rowid();
        conn.execute(
            "UPDATE quotations SET project_id = ?1 \
             WHERE project_id NOT IN (SELECT id FROM projects)",
            [project_id],
        )?;
    }
    Ok(())
}

/// The legacy app treated `<= 0` and `156` as "use the configured USD→JMD rate".
/// Normalize those sentinels during legacy import without altering rewrite quotations.
fn normalize_legacy_exchange_rates(conn: &Connection) -> Result<()> {
    let configured = get_setting(conn, "pricebook.usd_to_jmd_rate")?
        .map(|raw| vassl_tools_core::AppSettings {
            pricebook_usd_to_jmd_rate: raw,
            ..Default::default()
        })
        .unwrap_or_default()
        .exchange_rate_jmd();
    conn.execute(
        "UPDATE quotations SET exchange_rate_jmd = ?1 \
         WHERE exchange_rate_jmd <= 0 OR ABS(exchange_rate_jmd - 156.0) < 0.01",
        [configured],
    )?;
    Ok(())
}

fn table_names(conn: &Connection, schema: &str) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT name FROM {schema}.sqlite_master WHERE type = 'table'"
    ))?;
    let names = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<HashSet<String>, _>>()?;
    Ok(names)
}

fn column_names(conn: &Connection, schema: &str, table: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info(?1, ?2)")?;
    let names = stmt
        .query_map([table, schema], |row| row.get(0))?
        .collect::<Result<Vec<String>, _>>()?;
    Ok(names)
}

/// Columns present in both databases, in this schema's order.
fn shared_columns(conn: &Connection, table: &str) -> Result<Vec<String>> {
    let legacy: HashSet<String> = column_names(conn, "legacy", table)?.into_iter().collect();
    Ok(column_names(conn, "main", table)?
        .into_iter()
        .filter(|column| legacy.contains(column))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        create_supplier, list_products, list_quotations, open_connection, sign_in,
        test_support::signed_in_conn, DbExecutor,
    };
    use futures_executor::block_on;

    /// The old app's schema, trimmed to what the import reads, with representative rows.
    fn write_legacy_db(path: &Path) {
        let conn = Connection::open(path).unwrap();
        conn.execute_batch(
            "CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
             CREATE TABLE suppliers (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT UNIQUE NOT NULL,
                contact_person TEXT, email TEXT, phone TEXT, notes TEXT, created_at TEXT NOT NULL,
                address TEXT);
             CREATE TABLE products (id INTEGER PRIMARY KEY AUTOINCREMENT, sku TEXT UNIQUE NOT NULL,
                name TEXT NOT NULL, category TEXT, unit TEXT NOT NULL,
                min_stock_level REAL NOT NULL DEFAULT 0, notes TEXT, created_at TEXT NOT NULL,
                description TEXT, preferred_supplier_id INTEGER, model_number TEXT,
                part_number TEXT, duty_percent REAL NOT NULL DEFAULT 0,
                end_of_life INTEGER NOT NULL DEFAULT 0, replacement TEXT);
             CREATE TABLE stock_entries (id INTEGER PRIMARY KEY AUTOINCREMENT,
                product_id INTEGER NOT NULL, quantity REAL NOT NULL, unit_cost_usd REAL NOT NULL,
                supplier TEXT, acquired_at TEXT NOT NULL, acquisition_type TEXT NOT NULL,
                project_id INTEGER, invoice_ref TEXT, notes TEXT);
             CREATE TABLE projects (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
                client_name TEXT NOT NULL, description TEXT, status TEXT NOT NULL DEFAULT 'active',
                created_at TEXT NOT NULL);
             CREATE TABLE quotations (id INTEGER PRIMARY KEY AUTOINCREMENT,
                project_id INTEGER NOT NULL, reference_number TEXT UNIQUE NOT NULL,
                status TEXT NOT NULL DEFAULT 'draft', notes TEXT, created_by TEXT NOT NULL,
                created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE users (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT UNIQUE NOT NULL,
                password_hash TEXT NOT NULL, is_admin INTEGER NOT NULL DEFAULT 0,
                can_inventory INTEGER NOT NULL DEFAULT 0, can_pricebook INTEGER NOT NULL DEFAULT 0,
                can_quotations INTEGER NOT NULL DEFAULT 0, allow_delete INTEGER NOT NULL DEFAULT 0,
                allow_price_edit INTEGER NOT NULL DEFAULT 0,
                must_change_password INTEGER NOT NULL DEFAULT 0,
                is_active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL);
             INSERT INTO settings VALUES ('quotations.prefix', 'OLD');
             INSERT INTO suppliers (id, name, created_at) VALUES (3, 'Axis', '2025-01-01');
             INSERT INTO products (id, sku, name, unit, created_at, preferred_supplier_id)
                VALUES (7, 'CAM-7', 'Camera', 'pcs', '2025-01-01', 3),
                       (8, 'NVR-8', 'Recorder', 'pcs', '2025-01-01', 99);
             INSERT INTO stock_entries (product_id, quantity, unit_cost_usd, acquired_at,
                acquisition_type) VALUES (7, 4, 10, '2025-01-02', 'restock'),
                                         (404, 1, 1, '2025-01-02', 'restock');
             INSERT INTO quotations (id, project_id, reference_number, created_by, created_at,
                updated_at) VALUES (5, 12, 'OLD-2025-0005', 'ops', '2025-01-03', '2025-01-03');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO users (username, password_hash, is_admin, created_at) \
             VALUES ('boss', ?1, 1, '2025-01-01')",
            [crate::hash_password("oldpass1").unwrap()],
        )
        .unwrap();
    }

    #[test]
    fn imports_old_database_into_an_empty_one_once() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("db.sqlite");
        write_legacy_db(&legacy);
        let target = dir.path().join("vassl.db");

        let (db, report) = DbExecutor::open_with_import(&target, Some(legacy.clone())).unwrap();
        let LegacyImport::Imported(imported) = report.legacy_import else {
            panic!("expected an import, got {:?}", report.legacy_import);
        };
        assert_eq!(imported.count("products"), 2);
        assert_eq!(imported.count("stock_entries"), 2);

        let (products, quotations, signed_in) = block_on(db.submit(|conn| {
            let signed_in = sign_in(conn, "boss", "oldpass1")?.is_some();
            Ok((list_products(conn)?, list_quotations(conn)?, signed_in))
        }))
        .unwrap();
        assert!(signed_in, "old passwords keep working");
        let camera = products.iter().find(|p| p.sku == "CAM-7").unwrap();
        assert_eq!(camera.id, 7, "ids are preserved");
        assert_eq!(camera.preferred_supplier_id, Some(3));
        let recorder = products.iter().find(|p| p.sku == "NVR-8").unwrap();
        assert_eq!(
            recorder.preferred_supplier_id, None,
            "dangling link repaired"
        );
        assert_eq!(
            quotations.len(),
            1,
            "quotation kept under a placeholder project"
        );
        let stock_rows: i64 = block_on(db.submit(|conn| {
            Ok(conn.query_row("SELECT COUNT(*) FROM stock_entries", [], |row| row.get(0))?)
        }))
        .unwrap();
        assert_eq!(
            stock_rows, 1,
            "stock for a product that no longer existed is dropped"
        );
        drop(db);

        let (_, again) = DbExecutor::open_with_import(&target, Some(legacy)).unwrap();
        assert_eq!(again.legacy_import, LegacyImport::Skipped);
    }

    #[test]
    fn never_imports_over_existing_data() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("db.sqlite");
        write_legacy_db(&legacy);

        let mut conn = signed_in_conn();
        create_supplier(
            &conn,
            vassl_tools_core::NewSupplier {
                name: "Existing".into(),
                contact_person: None,
                email: None,
                phone: None,
                address: None,
                notes: None,
            },
        )
        .unwrap();
        assert_eq!(
            import_if_fresh(&mut conn, Some(&legacy)),
            LegacyImport::Skipped
        );
    }

    #[test]
    fn failed_import_leaves_the_database_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("db.sqlite");
        write_legacy_db(&legacy);
        // A NOT NULL column with no value makes the products copy fail half-way.
        Connection::open(&legacy)
            .unwrap()
            .execute_batch(
                "CREATE TABLE price_book_entries (id INTEGER PRIMARY KEY, product_id INTEGER);
                 INSERT INTO price_book_entries (product_id) VALUES (7);",
            )
            .unwrap();

        let target = dir.path().join("vassl.db");
        let mut conn = open_connection(&target).unwrap();
        let outcome = import_if_fresh(&mut conn, Some(&legacy));
        assert!(matches!(outcome, LegacyImport::Failed(_)), "{outcome:?}");
        let products: i64 = conn
            .query_row("SELECT COUNT(*) FROM products", [], |row| row.get(0))
            .unwrap();
        assert_eq!(products, 0);
        // The connection is usable afterwards, with foreign keys back on.
        let fk: bool = conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert!(fk);
    }

    #[test]
    fn finds_the_most_recent_channel_database() {
        let dir = tempfile::tempdir().unwrap();
        assert!(legacy_candidates(dir.path()).is_empty());
        let stable = dir.path().join("Vassl/db/0-stable/db.sqlite");
        std::fs::create_dir_all(stable.parent().unwrap()).unwrap();
        std::fs::write(&stable, b"").unwrap();
        assert_eq!(legacy_candidates(dir.path()), vec![stable]);
    }

    #[test]
    fn finds_global_legacy_database_before_channel_databases() {
        let local_dir = tempfile::tempdir().unwrap();
        let roaming_dir = tempfile::tempdir().unwrap();
        let channel = roaming_dir.path().join("Vassl/db/0-stable/db.sqlite");
        std::fs::create_dir_all(channel.parent().unwrap()).unwrap();
        std::fs::write(&channel, b"channel").unwrap();

        let global = local_dir.path().join("VASSL/0-global/db.sqlite");
        std::fs::create_dir_all(global.parent().unwrap()).unwrap();
        std::fs::write(&global, b"global").unwrap();

        assert_eq!(
            legacy_candidates_in(Some(local_dir.path()), Some(roaming_dir.path())),
            vec![global, channel]
        );
    }

    #[test]
    fn normalizes_legacy_zero_and_sentinel_exchange_rates() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("db.sqlite");
        write_legacy_db(&legacy);
        Connection::open(&legacy)
            .unwrap()
            .execute_batch(
                "ALTER TABLE quotations ADD COLUMN exchange_rate_jmd REAL NOT NULL DEFAULT 0;
                 INSERT INTO settings VALUES ('pricebook.usd_to_jmd_rate', '158.25');
                 INSERT INTO projects (id, name, client_name, created_at)
                    VALUES (20, 'Site', 'Acme', '2025-01-01');
                 INSERT INTO quotations (id, project_id, reference_number, exchange_rate_jmd, created_by, created_at, updated_at)
                    VALUES (10, 20, 'OLD-2025-0010', 0.0, 'ops', '2025-01-03', '2025-01-03'),
                           (11, 20, 'OLD-2025-0011', 156.0, 'ops', '2025-01-03', '2025-01-03'),
                           (12, 20, 'OLD-2025-0012', 162.0, 'ops', '2025-01-03', '2025-01-03');",
            )
            .unwrap();

        let target = dir.path().join("vassl.db");
        let (db, _) = DbExecutor::open_with_import(&target, Some(legacy)).unwrap();
        // Nobody is signed in to the imported file yet, so read the rates directly.
        let rates: std::collections::HashMap<i64, f64> = block_on(db.submit(|conn| {
            let mut stmt = conn.prepare("SELECT id, exchange_rate_jmd FROM quotations")?;
            let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        }))
        .unwrap();
        let rate_for = |id: i64| rates[&id];
        assert!((rate_for(5) - 158.25).abs() < 1e-6);
        assert!((rate_for(10) - 158.25).abs() < 1e-6);
        assert!((rate_for(11) - 158.25).abs() < 1e-6);
        assert!((rate_for(12) - 162.0).abs() < 1e-6);
    }
}
