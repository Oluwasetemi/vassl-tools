pub mod audit;
pub mod auth;
mod migrations;
pub mod price_book;
pub mod products;
pub mod projects;
pub mod quotations;
pub mod settings;
pub mod stock_entries;
pub mod suppliers;

use anyhow::{Context as _, Result};
use rusqlite::Connection;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

pub use audit::{latest_audit, log_audit};
pub use auth::{
    change_password, create_admin_user, create_user, get_user, hash_password, list_users,
    reset_password, set_user_active, update_user_permissions, user_count, verify_credentials,
    verify_password,
};
pub use migrations::migrate;
pub use price_book::{
    create_price_entry, delete_price_entry, get_price_entry, latest_price_entries,
    list_price_entries, list_price_entries_for_product, update_price_entry,
};
pub use products::{create_product, delete_product, get_product, list_products, update_product};
pub use projects::{create_project, ensure_general_project, get_project, list_projects};
pub use quotations::{
    add_quotation_item, create_quotation, delete_quotation, get_quotation, get_quotation_item,
    list_quotation_items, list_quotations, next_quotation_reference, update_quotation,
};
pub use settings::{load_app_settings, save_app_settings, AppSettings};
pub use stock_entries::{
    create_stock_entry, current_stock_for_product, get_stock_entry, list_stock_entries_for_product,
};
pub use suppliers::{
    create_supplier, delete_supplier, get_supplier, list_suppliers, seed_demo_suppliers_if_empty,
    update_supplier,
};

/// Returns the default per-user database path for a worker running its own instance.
pub fn default_db_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| std::env::current_dir().expect("current directory is available"))
        .join("VASSL")
        .join("vassl.db")
}

/// A non-blocking SQLite facade for the GPUI client.
///
/// UI code submits closures and receives a channel immediately. The closure runs on a dedicated
/// database thread with WAL mode enabled, keeping reads/writes off the render path. The interface is
/// intentionally small so it can later evolve into a read-pool + single-writer scheduler without
/// changing module stores.
#[derive(Clone)]
pub struct DbExecutor {
    jobs: Sender<Job>,
}

type Job = Box<dyn FnOnce(&mut Connection) + Send + 'static>;

impl DbExecutor {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context("failed to create database directory")?;
        }

        let (tx, rx) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("vassl-db-worker".into())
            .spawn(move || db_thread(path, rx))
            .context("failed to spawn database worker")?;

        Ok(Self { jobs: tx })
    }

    pub fn open_default() -> Result<Self> {
        Self::open(default_db_path())
    }

    pub fn submit<T, F>(&self, f: F) -> Receiver<Result<T>>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let job = Box::new(move |conn: &mut Connection| {
            let _ = tx.send(f(conn));
        });

        if let Err(err) = self.jobs.send(job) {
            let job = err.0;
            // The receiver owned by the job is dropped here, so callers see disconnection.
            drop(job);
        }

        rx
    }
}

fn db_thread(path: PathBuf, rx: Receiver<Job>) {
    let mut conn = match open_connection(&path) {
        Ok(conn) => conn,
        Err(err) => {
            eprintln!(
                "failed to open VASSL database at {}: {err:#}",
                path.display()
            );
            return;
        }
    };

    for job in rx {
        job(&mut conn);
    }
}

pub fn open_connection(path: &Path) -> Result<Connection> {
    let conn =
        Connection::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    migrate(&conn)?;
    Ok(conn)
}

pub fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = ?1")?;
    let mut rows = stmt.query([key])?;
    Ok(rows.next()?.map(|row| row.get(0)).transpose()?)
}

pub fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        (key, value),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        set_setting(&conn, "current_user", "Operations").unwrap();
        assert_eq!(
            get_setting(&conn, "current_user").unwrap().as_deref(),
            Some("Operations")
        );
    }

    #[test]
    fn executor_runs_on_background_thread() {
        let path = std::env::temp_dir().join(format!(
            "vassl-test-{}.db",
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        let db = DbExecutor::open(&path).unwrap();
        let rx = db.submit(|conn| {
            set_setting(conn, "theme", "dark")?;
            get_setting(conn, "theme")
        });
        assert_eq!(rx.recv().unwrap().unwrap().as_deref(), Some("dark"));
        let _ = std::fs::remove_file(path);
    }
}
