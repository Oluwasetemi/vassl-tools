//! Persistence for VASSL Tools: one SQLite file, reached through a single worker thread.
//!
//! # Who may read what
//!
//! Every write checks the signed-in user's permission for that module. Reads follow two rules:
//!
//! - **Lookup lists** — products, suppliers, projects, prices and stock on hand — are open to
//!   any signed-in user whose password is current. Other modules need them: a quotation line
//!   picks a product and its price, a stock movement names a project.
//! - **Module records** are read only with that module's permission: quotations and their lines
//!   need Quotations; the audit log and the user list need Admin.
//!
//! Nothing can be read while signed out.

pub mod audit;
pub mod auth;
pub mod backup;
pub mod import;
pub mod legacy;
mod migrations;
pub mod price_book;
pub mod products;
pub mod projects;
pub mod quotations;
pub mod session;
pub mod settings;
pub mod stock_entries;
pub mod suppliers;

use anyhow::{anyhow, Context as _, Result};
use futures_channel::oneshot;
use std::{
    future::Future,
    path::{Path, PathBuf},
    pin::Pin,
    sync::mpsc::{self, Receiver, Sender},
    task::{Context, Poll},
    thread,
};

pub use audit::{latest_audit, list_audit, log_audit, AuditPage};
pub use auth::{
    change_own_password, create_first_admin, create_user, get_user, hash_password, list_users,
    reset_password, set_user_status, sign_in, sign_out, update_user, update_user_permissions,
    user_count, verify_password, NewUser, UserUpdate,
};
pub use backup::{
    apply_staged_restore, backup_database, last_backup_at, stage_reset, stage_restore,
    staged_restore_path, DatabaseLock,
};
pub use import::import_rows;
pub use legacy::{find_legacy_database, ImportReport, LegacyImport};
pub use migrations::migrate;
pub use price_book::{
    create_price_entry, delete_price_entry, get_price_entry, list_price_entries,
    list_price_entries_for_product, record_purchase_price, update_price_entry,
};
pub use products::{
    create_product, create_product_with_stock, delete_product, get_product, list_products,
    update_product,
};
pub use projects::{create_project, delete_project, get_project, list_projects, update_project};
pub use quotations::{
    add_quotation_item, create_quotation, delete_quotation, delete_quotation_item, get_quotation,
    get_quotation_item, list_quotation_items, list_quotations, next_quotation_reference,
    set_quotation_status, update_quotation, update_quotation_item,
};
pub use rusqlite::Connection;
pub use session::{current_user, require, AccessError};
pub use settings::{
    delete_preferences, load_app_settings, load_license_key, load_preferences, save_app_settings,
    save_license_key, save_preference, save_settings_group, AppSettings, SettingsGroup,
};
pub use stock_entries::{
    create_stock_entry, current_stock_for_product, get_stock_entry, list_stock_entries_for_product,
    stock_on_hand,
};
pub use suppliers::{
    create_supplier, delete_supplier, get_supplier, list_suppliers, update_supplier,
};

/// Where the app writes its daily log files: `<data_local_dir>/VASSL/logs`.
#[must_use]
pub fn logs_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("VASSL")
        .join("logs")
}

/// Where the app writes its daily log files when pointed at `db_path`.
#[must_use]
pub fn logs_dir_for(db_path: &Path) -> PathBuf {
    match db_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        Some(parent) => parent.join("logs"),
        None => PathBuf::from("logs"),
    }
}

/// Returns the default per-user database path.
#[must_use]
pub fn default_db_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("VASSL")
        .join("vassl.db")
}

/// Runs `f` atomically. A call made inside an open transaction joins it instead of nesting, so
/// repository functions can call each other and still commit or roll back as one unit.
pub(crate) fn write<T>(conn: &Connection, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
    if !conn.is_autocommit() {
        return f(conn);
    }
    let tx = conn.unchecked_transaction()?;
    let value = f(&tx)?;
    tx.commit()?;
    Ok(value)
}

/// Turns a UNIQUE constraint failure into `message`, leaving other errors as they are.
pub(crate) fn unique_violation(message: String) -> impl FnOnce(rusqlite::Error) -> anyhow::Error {
    move |err| match &err {
        rusqlite::Error::SqliteFailure(code, _)
            if code.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
        {
            anyhow!(message)
        }
        _ => err.into(),
    }
}

/// What happened while the database was being opened.
#[derive(Debug, Clone)]
pub struct OpenReport {
    pub path: PathBuf,
    pub legacy_import: LegacyImport,
    /// Set when a staged restore replaced the database at this start: where the old one was kept.
    pub restored_over: Option<PathBuf>,
}

/// A non-blocking SQLite facade for the GPUI client.
///
/// UI code submits closures and gets back a [`DbTask`] future at once. The closure runs on a
/// dedicated database thread with WAL mode enabled, keeping reads and writes off the render path.
#[derive(Clone)]
pub struct DbExecutor {
    jobs: Sender<Job>,
    /// Held for as long as any handle to the worker lives, so no other process opens or swaps
    /// the same database meanwhile.
    _lock: std::sync::Arc<DatabaseLock>,
}

type Job = Box<dyn FnOnce(&mut Connection, &Path) + Send + 'static>;

/// Resolves to the result of a job submitted with [`DbExecutor::submit`].
#[must_use = "a DbTask does nothing unless awaited"]
pub struct DbTask<T>(oneshot::Receiver<Result<T>>);

impl<T> Future for DbTask<T> {
    type Output = Result<T>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0).poll(cx).map(|received| {
            received.unwrap_or_else(|_| Err(anyhow!("the database worker stopped")))
        })
    }
}

impl DbExecutor {
    /// Opens `path` on a new worker thread and waits until it is migrated and ready, so a broken
    /// database is reported here instead of failing silently later.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read or written.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::open_with_import(path, None).map(|(db, _)| db)
    }

    /// Opens the per-user database, importing the old app's data into it on first run.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read or written.
    pub fn open_default() -> Result<(Self, OpenReport)> {
        Self::open_with_import(default_db_path(), find_legacy_database())
    }

    /// Opens `path`, then imports `legacy` into it if it is empty.
    ///
    /// # Errors
    ///
    /// Fails when the database cannot be read or written.
    pub fn open_with_import(
        path: impl AsRef<Path>,
        legacy: Option<PathBuf>,
    ) -> Result<(Self, OpenReport)> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context("failed to create database directory")?;
        }
        let lock = std::sync::Arc::new(DatabaseLock::acquire(&path)?);
        let restored_over = backup::apply_staged_restore(&path).inspect_err(|err| {
            tracing::error!("could not apply the staged restore: {err:#}");
        })?;
        if let Some(kept) = &restored_over {
            tracing::info!(kept = %kept.display(), "restored a backup; the previous data was kept");
        }

        // ohmyrust:allow UNBOUNDED_CHANNEL reason="jobs are submitted one per user action; a bound would only block the UI thread"
        let (jobs, rx) = mpsc::channel::<Job>();
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let worker_path = path.clone();
        let worker = thread::Builder::new()
            .name("vassl-db-worker".into())
            .spawn(move || db_thread(worker_path, legacy, rx, ready_tx))
            .context("failed to spawn database worker")?;

        let legacy_import = match ready_rx
            .recv()
            .context("database worker exited during startup")
            .and_then(|res| res)
        {
            Ok(import) => import,
            Err(err) => {
                tracing::error!("database startup failed: {err:#}");
                drop(jobs);
                let _ = worker.join();
                if let Some(kept) = restored_over {
                    return Err(match backup::rollback_restore(&path, &kept) {
                        Ok(()) => err.context(format!(
                            "Could not open the restored database; previous data was restored from {}",
                            kept.display()
                        )),
                        Err(rollback_err) => err.context(format!(
                            "Could not open the restored database and automatic rollback failed ({rollback_err:#}). Your previous data is kept at {}",
                            kept.display()
                        )),
                    });
                }
                return Err(err);
            }
        };
        Ok((
            Self { jobs, _lock: lock },
            OpenReport {
                path,
                legacy_import,
                restored_over,
            },
        ))
    }

    pub fn submit<T, F>(&self, f: F) -> DbTask<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
    {
        let (tx, rx) = oneshot::channel();
        let job: Job = Box::new(move |conn: &mut Connection, path: &Path| {
            // A bug that panics fails only this job: its open transaction is rolled back, the
            // caller is told, and the worker carries on with the next job.
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(conn)))
                .unwrap_or_else(|payload| {
                    let message = panic_message(&payload);
                    tracing::error!(path = %path.display(), "database job panicked: {message}");
                    recover_panicked_connection(conn, path);
                    Err(anyhow!(
                        "That action failed unexpectedly and nothing was saved. \
                         Details are in the log (Settings › About › Show logs)."
                    ))
                });
            // The caller may have stopped waiting (for example the view closed); that is fine.
            tx.send(result).ok();
        });
        // If the worker is gone the job (and its sender) is dropped, which resolves the task
        // with "the database worker stopped".
        self.jobs.send(job).ok();
        DbTask(rx)
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> &str {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "unknown panic"
    }
}

fn recover_panicked_connection(conn: &mut Connection, path: &Path) {
    if !conn.is_autocommit() {
        if let Err(err) = conn.execute_batch("ROLLBACK") {
            tracing::error!(path = %path.display(), "rollback after panic failed: {err}");
        }
    }
    if !conn.is_autocommit() {
        let session_user_id = session::current_user(conn).ok().flatten().map(|u| u.id);
        match open_connection(path) {
            Ok(fresh) => {
                if let Some(user_id) = session_user_id {
                    if let Err(err) = session::start(&fresh, user_id) {
                        tracing::error!(
                            path = %path.display(),
                            "could not restore session after reopening connection: {err:#}"
                        );
                    }
                }
                *conn = fresh;
            }
            Err(err) => {
                tracing::error!(
                    path = %path.display(),
                    "could not reopen database after failed rollback: {err:#}"
                );
            }
        }
    }
}

fn db_thread(
    path: PathBuf,
    legacy: Option<PathBuf>,
    rx: Receiver<Job>,
    ready: mpsc::SyncSender<Result<LegacyImport>>,
) {
    let mut conn = match open_connection(&path) {
        Ok(conn) => conn,
        Err(err) => {
            tracing::error!(path = %path.display(), "could not open the database: {err:#}");
            // Startup is waiting on this channel; if it has gone there is nobody left to tell.
            ready.send(Err(err)).ok();
            return;
        }
    };
    let import = legacy::import_if_fresh(&mut conn, legacy.as_deref());
    tracing::info!(path = %path.display(), legacy_import = ?import, "database open");
    if ready.send(Ok(import)).is_err() {
        return;
    }

    for job in rx {
        job(&mut conn, &path);
    }
    tracing::info!("database worker stopped");
}

/// # Errors
///
/// Fails when the database cannot be read or written.
pub fn open_connection(path: &Path) -> Result<Connection> {
    let conn =
        Connection::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    migrate(&conn)?;
    Ok(conn)
}

/// Reads a raw key from the `settings` table.
pub(crate) fn get_setting(conn: &Connection, key: &str) -> Result<Option<String>> {
    let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = ?1")?;
    let mut rows = stmt.query([key])?;
    Ok(rows.next()?.map(|row| row.get(0)).transpose()?)
}

/// Writes a raw key to the `settings` table.
///
/// # Errors
///
/// Fails when the database cannot be read or written.
pub(crate) fn set_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) \
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        (key, value),
    )?;
    Ok(())
}

#[cfg(test)]
mod parity_tests {
    use super::*;

    #[test]
    fn signing_in_and_out_is_audited() {
        let conn = test_support::signed_in_conn();
        sign_out(&conn).unwrap();
        // Signing out twice records it once.
        sign_out(&conn).unwrap();
        sign_in(&conn, "admin", "secret123").unwrap().unwrap();
        let actions: Vec<_> = list_audit(&conn, "sign", 10)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.action)
            .collect();
        assert_eq!(actions, ["sign_in", "sign_out"]);
        // Signing in is not a change to the data.
        assert!(latest_audit(&conn)
            .unwrap()
            .is_none_or(|entry| !entry.action.starts_with("sign")));
    }

    #[test]
    fn a_new_product_can_start_with_stock() {
        let conn = test_support::signed_in_conn();
        let mut draft = vassl_tools_core::NewProduct {
            sku: "CAM-1".into(),
            name: "Camera".into(),
            category: None,
            unit: "pcs".into(),
            min_stock_level: 0.0,
            description: None,
            notes: None,
            preferred_supplier_id: None,
            model_number: None,
            part_number: None,
            duty_percent: 0.0,
            end_of_life: false,
            replacement: None,
        };
        let product = create_product_with_stock(&conn, draft.clone(), 4.0).unwrap();
        assert_eq!(current_stock_for_product(&conn, product.id).unwrap(), 4.0);
        draft.sku = "CAM-2".into();
        assert!(create_product_with_stock(&conn, draft, -1.0).is_err());
        assert_eq!(list_products(&conn).unwrap().len(), 1);
    }

    #[test]
    fn preferences_are_limited_to_appearance_and_shortcuts() {
        let conn = test_support::signed_in_conn();
        save_preference(&conn, "appearance.theme", Some("light")).unwrap();
        assert!(save_preference(&conn, "license.key", Some("x")).is_err());
        sign_out(&conn).unwrap();
        let read = load_preferences(&conn).unwrap();
        assert_eq!(read.len(), 1);
        assert_eq!(read["appearance.theme"], "light");
        assert!(save_preference(&conn, "appearance.theme", None).is_err());
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    /// A migrated in-memory database with a signed-in administrator called `admin`.
    pub fn signed_in_conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        create_first_admin(&conn, "admin", "secret123").unwrap();
        conn
    }

    /// Creates a product with the given SKU and no minimum stock.
    pub fn product(conn: &Connection, sku: &str) -> vassl_tools_core::Product {
        create_product(
            conn,
            vassl_tools_core::NewProduct {
                sku: sku.into(),
                name: format!("Product {sku}"),
                category: None,
                unit: "pcs".into(),
                min_stock_level: 0.0,
                description: None,
                notes: None,
                preferred_supplier_id: None,
                model_number: None,
                part_number: None,
                duty_percent: 0.0,
                end_of_life: false,
                replacement: None,
            },
        )
        .unwrap()
    }

    /// Creates an active project for `client`.
    pub fn project(conn: &Connection, name: &str) -> vassl_tools_core::Project {
        create_project(
            conn,
            vassl_tools_core::NewProject {
                name: name.into(),
                client_name: "Acme".into(),
                ..Default::default()
            },
        )
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_executor::block_on;

    #[test]
    fn settings_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        set_setting(&conn, "theme", "dark").unwrap();
        assert_eq!(
            get_setting(&conn, "theme").unwrap().as_deref(),
            Some("dark")
        );
    }

    #[test]
    fn executor_runs_jobs_and_resolves_futures() {
        let dir = tempfile::tempdir().unwrap();
        let db = DbExecutor::open(dir.path().join("vassl.db")).unwrap();
        let task = db.submit(|conn| {
            set_setting(conn, "theme", "dark")?;
            get_setting(conn, "theme")
        });
        assert_eq!(block_on(task).unwrap().as_deref(), Some("dark"));
    }

    #[test]
    fn a_panicking_job_fails_alone_and_the_worker_keeps_going() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("vassl.db");
        let db = DbExecutor::open(&db_path).unwrap();
        block_on(db.submit(|conn| create_first_admin(conn, "admin", "secret123"))).unwrap();

        let panicked = db.submit(|conn| -> Result<()> {
            conn.execute_batch("BEGIN; INSERT INTO settings (key, value) VALUES ('x', 'y');")?;
            panic!("a bug in a job");
        });
        let err = block_on(panicked).unwrap_err();
        assert!(err.to_string().contains("nothing was saved"), "{err}");

        let after = db.submit(|conn| {
            let user = session::require(conn, &[])?;
            assert_eq!(user.username, "admin");
            get_setting(conn, "x")
        });
        assert_eq!(block_on(after).unwrap(), None);

        // Also exercise the recovery helper directly on an open transaction.
        let mut conn = open_connection(&dir.path().join("direct.db")).unwrap();
        create_first_admin(&conn, "boss", "secret123").unwrap();
        conn.execute_batch("BEGIN; INSERT INTO settings (key, value) VALUES ('k', 'v');")
            .unwrap();
        assert!(!conn.is_autocommit());
        recover_panicked_connection(&mut conn, &dir.path().join("direct.db"));
        assert!(conn.is_autocommit());
        assert_eq!(get_setting(&conn, "k").unwrap(), None);
        assert_eq!(
            session::current_user(&conn)
                .unwrap()
                .map(|user| user.username),
            Some("boss".to_owned())
        );
    }

    #[test]
    fn executor_reports_open_failures_instead_of_hiding_them() {
        let dir = tempfile::tempdir().unwrap();
        // A directory cannot be opened as a database file.
        let err = DbExecutor::open(dir.path())
            .err()
            .expect("opening a directory must fail");
        assert!(format!("{err:#}").contains("failed to open"), "{err:#}");
    }

    #[test]
    fn failed_write_rolls_back_every_statement() {
        let conn = test_support::signed_in_conn();
        let audits_before: i64 = conn
            .query_row("SELECT COUNT(*) FROM audit_log", [], |row| row.get(0))
            .unwrap();
        let result: Result<()> = write(&conn, |conn| {
            set_setting(conn, "theme", "dark")?;
            anyhow::bail!("boom")
        });
        assert!(result.is_err());
        assert_eq!(get_setting(&conn, "theme").unwrap(), None);
        let audits_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM audit_log", [], |row| row.get(0))
            .unwrap();
        assert_eq!(audits_before, audits_after);
    }

    #[test]
    fn writes_require_a_signed_in_user() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        let err = create_supplier(
            &conn,
            vassl_tools_core::NewSupplier {
                name: "Acme".into(),
                contact_person: None,
                email: None,
                phone: None,
                address: None,
                notes: None,
            },
        )
        .unwrap_err();
        assert!(err.downcast_ref::<AccessError>().is_some(), "{err:#}");
    }

    #[test]
    fn logs_dir_for_uses_parent_or_current_dir_for_bare_filename() {
        assert_eq!(
            logs_dir_for(Path::new("/tmp/dev/vassl.db")),
            PathBuf::from("/tmp/dev/logs")
        );
        assert_eq!(logs_dir_for(Path::new("vassl.db")), PathBuf::from("logs"));
    }
}
