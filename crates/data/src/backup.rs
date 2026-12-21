//! Copies of the database: backing up to a file, and restoring one at the next start.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{bail, Context as _, Result};
use rusqlite::{backup::Backup, Connection, OpenFlags};
use vassl_tools_core::Permission;

use crate::session;

/// When a backup was last saved, as RFC 3339.
const LAST_BACKUP: &str = "backup.last_at";

/// When a backup was last saved from this database, if ever.
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read.
pub fn last_backup_at(conn: &Connection) -> Result<Option<String>> {
    session::require(conn, &[])?;
    crate::get_setting(conn, LAST_BACKUP)
}

/// Stages an empty database to replace the current one at the next start, which returns the app
/// to first-run setup. The current data is kept beside it, as with a restore, and the license key
/// is carried over. Requires administrator rights.
///
/// # Errors
///
/// Fails when the signed-in user is not an administrator, or the empty database cannot be made.
pub fn stage_reset(conn: &Connection, db_path: &Path) -> Result<()> {
    session::require(conn, &[Permission::Admin])?;
    let tmp = with_suffix(db_path, ".restore.tmp");
    let _ = remove_sqlite_files(&tmp);
    let prepare = (|| -> Result<()> {
        let fresh = Connection::open(&tmp)
            .with_context(|| format!("Could not prepare the reset at {}", tmp.display()))?;
        crate::migrate(&fresh)?;
        // Without this the empty database would import the old app's data all over again.
        crate::set_setting(&fresh, crate::legacy::IMPORT_MARKER, "reset")?;
        if let Some(key) = crate::get_setting(conn, "license.key")? {
            crate::set_setting(&fresh, "license.key", &key)?;
        }
        drop(fresh);
        validate_staged_file(&tmp)?;
        let staged = staged_restore_path(db_path);
        replace_file(&tmp, &staged).with_context(|| format!("Could not stage {}", staged.display()))
    })();
    if prepare.is_err() {
        let _ = remove_sqlite_files(&tmp);
    }
    prepare
}

/// Writes a consistent, compacted copy of the open database to `dest`. Requires administrator
/// rights, because the copy holds everything, password hashes included.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn backup_database(conn: &Connection, dest: &Path) -> Result<()> {
    session::require(conn, &[Permission::Admin])?;
    if let Some(live) = conn.path().filter(|path| !path.is_empty()) {
        refuse_live_target(
            Path::new(live),
            dest,
            "Cannot write a backup over the live database or its journal files.",
        )?;
    }
    if let Some(parent) = dest
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Could not create {}", parent.display()))?;
    }

    let tmp = unique_temp_path(dest, "vassl-backup");
    let _ = remove_sqlite_files(&tmp);
    let tmp_str = tmp
        .to_str()
        .context("The backup path is not valid UTF-8.")?;
    if let Err(err) = conn.execute("VACUUM INTO ?1", [tmp_str]) {
        let _ = remove_sqlite_files(&tmp);
        return Err(err).context("Could not write the backup");
    }
    if let Err(err) = replace_file(&tmp, dest) {
        let _ = remove_sqlite_files(&tmp);
        return Err(err).with_context(|| format!("Could not save backup to {}", dest.display()));
    }
    crate::set_setting(conn, LAST_BACKUP, &chrono::Utc::now().to_rfc3339())?;
    Ok(())
}

/// Where a database chosen for restore waits until the next start.
#[must_use]
pub fn staged_restore_path(db_path: &Path) -> PathBuf {
    with_suffix(db_path, ".restore")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Exclusive ownership of a database file, held for as long as the app has it open.
///
/// Restores swap files on disk, so a second copy of the app must never have the same database
/// open at that moment. The lock is an OS file lock on `<db>.lock`, released when this value is
/// dropped or the process ends (even if it crashes).
#[derive(Debug)]
pub struct DatabaseLock {
    _file: std::fs::File,
}

impl DatabaseLock {
    /// Takes the lock for `db_path`, or fails if another process holds it.
    ///
    /// # Errors
    ///
    /// Fails when another process holds the lock, or the lock file cannot be opened or locked.
    pub fn acquire(db_path: &Path) -> Result<Self> {
        let path = with_suffix(db_path, ".lock");
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("Could not open {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => bail!(
                "VASSL Tools is already open with this database ({}). Close the other window first.",
                db_path.display()
            ),
            Err(std::fs::TryLockError::Error(err)) => {
                Err(err).with_context(|| format!("Could not lock {}", path.display()))
            }
        }
    }
}

/// Records an in-progress swap: the prefix the live files are being moved to.
fn restore_journal_path(db_path: &Path) -> PathBuf {
    with_suffix(db_path, ".restore-journal")
}

/// Finishes or undoes a swap that a previous start left half done, using its journal.
///
/// If the staged copy is still there, the live files were being moved aside: they are put
/// back, and the staged restore is retried normally. If it is gone, the swap completed and only
/// the journal was left behind.
fn recover_interrupted_restore(db_path: &Path) -> Result<()> {
    let journal = restore_journal_path(db_path);
    let kept = match std::fs::read_to_string(&journal) {
        Ok(kept) => kept,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => {
            return Err(err).with_context(|| format!("Could not read {}", journal.display()));
        }
    };
    let trimmed = kept.trim();
    if trimmed.is_empty() {
        tracing::warn!(
            journal = %journal.display(),
            "removing empty restore journal left before any files moved"
        );
        std::fs::remove_file(&journal)
            .with_context(|| format!("Could not remove {}", journal.display()))?;
        return Ok(());
    }
    let kept = PathBuf::from(trimmed);
    if staged_restore_path(db_path).exists() {
        for suffix in ["", "-wal", "-shm"] {
            let backup = with_suffix(&kept, suffix);
            let target = with_suffix(db_path, suffix);
            if backup.exists() && !target.exists() {
                std::fs::rename(&backup, &target).with_context(|| {
                    format!(
                        "Could not put {} back after an interrupted restore",
                        backup.display()
                    )
                })?;
            }
        }
    }
    std::fs::remove_file(&journal)
        .with_context(|| format!("Could not remove {}", journal.display()))
}

fn unique_temp_path(target: &Path, tag: &str) -> PathBuf {
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("db");
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    parent.join(format!(".{stem}.{tag}-{}-{nanos}.tmp", std::process::id()))
}

fn normalized_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = path.canonicalize() {
        return canonical;
    }
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let normalized = match (parent.canonicalize(), path.file_name()) {
        (Ok(dir), Some(name)) => dir.join(name),
        _ => path.to_path_buf(),
    };
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        PathBuf::from(normalized.to_string_lossy().to_lowercase())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        normalized
    }
}

fn same_target(left: &Path, right: &Path) -> bool {
    let left_norm = normalized_path(left);
    let right_norm = normalized_path(right);
    if cfg!(any(target_os = "macos", target_os = "windows")) {
        left_norm
            .to_string_lossy()
            .eq_ignore_ascii_case(&right_norm.to_string_lossy())
    } else {
        left_norm == right_norm
    }
}

fn refuse_live_target(live_db: &Path, candidate: &Path, message: &str) -> Result<()> {
    for suffix in ["", "-wal", "-shm", ".lock", ".restore", ".restore-journal"] {
        let protected = with_suffix(live_db, suffix);
        if same_target(&protected, candidate) {
            bail!("{message}");
        }
    }
    Ok(())
}

fn remove_sqlite_files(base: &Path) -> std::io::Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let file = with_suffix(base, suffix);
        if file.exists() {
            std::fs::remove_file(file)?;
        }
    }
    Ok(())
}

fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(not(target_os = "windows"))]
    {
        std::fs::rename(from, to)
    }
    #[cfg(target_os = "windows")]
    {
        if !to.exists() {
            return std::fs::rename(from, to);
        }
        let backup = unique_temp_path(to, "prev");
        std::fs::rename(to, &backup)?;
        match std::fs::rename(from, to) {
            Ok(()) => {
                let _ = std::fs::remove_file(&backup);
                Ok(())
            }
            Err(err) => {
                let _ = std::fs::rename(&backup, to);
                Err(err)
            }
        }
    }
}

fn has_table(conn: &Connection, name: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [name],
        |row| row.get::<_, i64>(0),
    )? > 0)
}

fn check_integrity(conn: &Connection) -> Result<()> {
    let status: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .context("Database integrity check failed")?;
    if !status.eq_ignore_ascii_case("ok") {
        bail!("Database integrity check failed: {status}");
    }
    Ok(())
}

fn validate_staged_file(path: &Path) -> Result<()> {
    let conn = Connection::open(path)
        .with_context(|| format!("Could not open staged database {}", path.display()))?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    check_integrity(&conn)?;
    crate::migrate(&conn)?;
    let _ = crate::user_count(&conn)?;
    drop(conn);
    for suffix in ["-wal", "-shm"] {
        let sidecar = with_suffix(path, suffix);
        if sidecar.exists() {
            let _ = std::fs::remove_file(sidecar);
        }
    }
    Ok(())
}

/// Checks that `source` is a VASSL Tools database (or an old VASSL one), prepares a validated
/// single-file snapshot (converting legacy schemas via `legacy::import`), and stages it beside
/// `db_path` to replace it at the next start. Requires administrator rights.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn stage_restore(conn: &Connection, source: &Path, db_path: &Path) -> Result<()> {
    session::require(conn, &[Permission::Admin])?;
    refuse_live_target(
        db_path,
        source,
        "Cannot restore the live database onto itself.",
    )?;

    let candidate = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Could not open {}", source.display()))?;
    check_integrity(&candidate)?;
    if !has_table(&candidate, "users")? || !has_table(&candidate, "products")? {
        bail!("{} is not a VASSL database.", source.display());
    }

    let has_migrations = has_table(&candidate, "schema_migrations")?;
    if has_migrations {
        let max_version: Option<i64> =
            candidate.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| {
                row.get(0)
            })?;
        if let Some(max) = max_version.filter(|&v| v > crate::migrations::LATEST_VERSION) {
            bail!(
                "{} uses a newer schema (version {max}, supported up to {}). Update VASSL Tools before restoring it.",
                source.display(),
                crate::migrations::LATEST_VERSION
            );
        }
    } else if !has_table(&candidate, "suppliers")?
        && !has_table(&candidate, "quotations")?
        && !has_table(&candidate, "settings")?
    {
        bail!("{} is not a VASSL database.", source.display());
    }

    let tmp = with_suffix(db_path, ".restore.tmp");
    let _ = remove_sqlite_files(&tmp);
    let prepare = (|| -> Result<()> {
        if has_migrations {
            let mut dst = Connection::open(&tmp)
                .with_context(|| format!("Could not stage restore at {}", tmp.display()))?;
            Backup::new(&candidate, &mut dst)
                .context("Could not start SQLite backup")?
                .run_to_completion(1024, Duration::from_millis(5), None)
                .context("Could not snapshot the backup database")?;
            drop(dst);
        } else {
            // Legacy VASSL databases lack ON DELETE CASCADE and need rate/FK normalization.
            let mut dst = Connection::open(&tmp)
                .with_context(|| format!("Could not stage restore at {}", tmp.display()))?;
            dst.pragma_update(None, "foreign_keys", "ON")?;
            crate::migrate(&dst)?;
            crate::legacy::import(&mut dst, source)?;
            drop(dst);
        }
        validate_staged_file(&tmp)?;
        let staged = staged_restore_path(db_path);
        replace_file(&tmp, &staged)
            .with_context(|| format!("Could not stage {}", staged.display()))?;
        Ok(())
    })();
    drop(candidate);
    if let Err(err) = prepare {
        let _ = remove_sqlite_files(&tmp);
        return Err(err);
    }
    Ok(())
}

fn unique_backup_prefix(db_path: &Path) -> PathBuf {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let base = with_suffix(db_path, &format!(".before-restore-{stamp}"));
    if !["", "-wal", "-shm"]
        .into_iter()
        .any(|suffix| with_suffix(&base, suffix).exists())
    {
        return base;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    with_suffix(db_path, &format!(".before-restore-{stamp}-{nanos}"))
}

/// If a restore is staged for `db_path`, validates it, moves the current database (and its WAL
/// files) aside as `<name>.before-restore-<time>`, and puts the staged copy in its place.
/// Returns the path the old database was kept at. Call before opening the database.
///
/// The caller must hold the [`DatabaseLock`] for `db_path`. A swap interrupted by a crash or
/// power cut is recovered first, from its journal.
///
/// # Errors
///
/// Fails when an interrupted restore cannot be recovered, a staged database fails validation, or
/// files on disk cannot be moved or written.
pub fn apply_staged_restore(db_path: &Path) -> Result<Option<PathBuf>> {
    recover_interrupted_restore(db_path)?;
    let staged = staged_restore_path(db_path);
    if !staged.exists() {
        return Ok(None);
    }
    if let Err(err) = validate_staged_file(&staged) {
        let invalid = unique_temp_path(&staged, "invalid");
        let _ = std::fs::rename(&staged, &invalid);
        return Err(err.context(
            "Staged restore failed validation; nothing in the live database was changed",
        ));
    }

    let kept = unique_backup_prefix(db_path);
    let journal = restore_journal_path(db_path);
    {
        use std::io::Write as _;
        let mut file = std::fs::File::create(&journal)
            .with_context(|| format!("Could not write {}", journal.display()))?;
        file.write_all(kept.as_os_str().as_encoded_bytes())
            .and_then(|()| file.sync_all())
            .with_context(|| format!("Could not write {}", journal.display()))?;
    }
    let mut moved = Vec::new();
    for suffix in ["", "-wal", "-shm"] {
        let current = with_suffix(db_path, suffix);
        if current.exists() {
            if let Err(err) = std::fs::rename(&current, with_suffix(&kept, suffix)) {
                if rollback_moved(db_path, &kept, &moved) {
                    let _ = std::fs::remove_file(&journal);
                } else {
                    tracing::warn!(
                        journal = %journal.display(),
                        "restore swap failed and rollback was incomplete; keeping restore journal"
                    );
                }
                return Err(err)
                    .with_context(|| format!("Could not move {} aside", current.display()));
            }
            moved.push(suffix);
        }
    }
    if let Err(err) = std::fs::rename(&staged, db_path) {
        if rollback_moved(db_path, &kept, &moved) {
            let _ = std::fs::remove_file(&journal);
        } else {
            tracing::warn!(
                journal = %journal.display(),
                "restore swap failed and rollback was incomplete; keeping restore journal"
            );
        }
        return Err(err).context("Could not put the restored database in place");
    }
    let _ = std::fs::remove_file(&journal);
    Ok(Some(kept))
}

fn rollback_moved(db_path: &Path, kept: &Path, suffixes: &[&str]) -> bool {
    let mut all_restored = true;
    for suffix in suffixes.iter().rev() {
        let backup = with_suffix(kept, suffix);
        let target = with_suffix(db_path, suffix);
        if backup.exists() && !target.exists() {
            if let Err(err) = std::fs::rename(&backup, &target) {
                tracing::error!(
                    from = %backup.display(),
                    to = %target.display(),
                    "could not roll back moved database file: {err}"
                );
                all_restored = false;
            }
        }
    }
    all_restored
}

/// Moves a failed restored database aside and puts `kept` back at `db_path`.
pub(crate) fn rollback_restore(db_path: &Path, kept: &Path) -> Result<()> {
    let failed = unique_temp_path(db_path, "restore-failed");
    for suffix in ["", "-wal", "-shm"] {
        let current = with_suffix(db_path, suffix);
        if current.exists() {
            std::fs::rename(&current, with_suffix(&failed, suffix))
                .with_context(|| format!("Could not move failed {} aside", current.display()))?;
        }
    }
    for suffix in ["", "-wal", "-shm"] {
        let backup = with_suffix(kept, suffix);
        if backup.exists() {
            std::fs::rename(&backup, with_suffix(db_path, suffix)).with_context(|| {
                format!(
                    "Could not restore {} back to {}",
                    backup.display(),
                    db_path.display()
                )
            })?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The restored file is read before anyone signs in to it, so read it directly.
    fn first_sku(conn: &Connection) -> String {
        conn.query_row("SELECT sku FROM products ORDER BY id LIMIT 1", [], |row| {
            row.get(0)
        })
        .unwrap()
    }
    use crate::{
        create_project, create_quotation, delete_quotation, open_connection, sign_in, test_support,
    };
    use vassl_tools_core::{NewProject, NewQuotation, QuotationStatus};

    #[test]
    fn a_reset_empties_the_data_keeps_the_old_file_and_the_license() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("vassl.db");
        let live = open_connection(&db_path).unwrap();
        crate::create_first_admin(&live, "admin", "secret123").unwrap();
        test_support::product(&live, "CAM-1");
        crate::save_license_key(&live, "VASSL-AAAAA-BBBBB-CCCCC-DDDDD").unwrap();
        stage_reset(&live, &db_path).unwrap();
        drop(live);

        let kept = apply_staged_restore(&db_path).unwrap().unwrap();
        let old = open_connection(&kept).unwrap();
        assert_eq!(first_sku(&old), "CAM-1");
        let fresh = open_connection(&db_path).unwrap();
        assert_eq!(crate::user_count(&fresh).unwrap(), 0);
        let key = crate::get_setting(&fresh, "license.key").unwrap();
        assert_eq!(key.as_deref(), Some("VASSL-AAAAA-BBBBB-CCCCC-DDDDD"));
        // The marker stops the old app's data being imported into the empty database.
        let marker = crate::get_setting(&fresh, crate::legacy::IMPORT_MARKER).unwrap();
        assert!(marker.is_some());
    }

    #[test]
    fn a_backup_records_when_it_was_saved() {
        let dir = tempfile::tempdir().unwrap();
        let conn = test_support::signed_in_conn();
        assert_eq!(last_backup_at(&conn).unwrap(), None);
        backup_database(&conn, &dir.path().join("backup.sqlite")).unwrap();
        assert!(last_backup_at(&conn).unwrap().is_some());
    }

    #[test]
    fn backup_then_restore_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let conn = test_support::signed_in_conn();
        test_support::product(&conn, "CAM-1");
        let backup = dir.path().join("backup.sqlite");
        backup_database(&conn, &backup).unwrap();
        // A second backup to the same file replaces it atomically.
        backup_database(&conn, &backup).unwrap();

        // A fresh database at db_path, then restore the backup over it.
        let db_path = dir.path().join("vassl.db");
        let live = open_connection(&db_path).unwrap();
        crate::create_first_admin(&live, "other", "secret123").unwrap();
        stage_restore(&live, &backup, &db_path).unwrap();
        drop(live);

        let kept = apply_staged_restore(&db_path).unwrap().unwrap();
        assert!(kept.exists());
        assert!(!staged_restore_path(&db_path).exists());
        let restored = open_connection(&db_path).unwrap();
        sign_in(&restored, "admin", "secret123").unwrap().unwrap();
        assert_eq!(first_sku(&restored), "CAM-1");

        assert_eq!(apply_staged_restore(&db_path).unwrap(), None);
    }

    /// A live database at `db_path` signed in as `other`, and a staged restore of a backup
    /// holding product `CAM-1`.
    fn staged_restore_fixture(dir: &Path) -> PathBuf {
        let conn = test_support::signed_in_conn();
        test_support::product(&conn, "CAM-1");
        let backup = dir.join("backup.sqlite");
        backup_database(&conn, &backup).unwrap();
        let db_path = dir.join("vassl.db");
        let live = open_connection(&db_path).unwrap();
        crate::create_first_admin(&live, "other", "secret123").unwrap();
        stage_restore(&live, &backup, &db_path).unwrap();
        db_path
    }

    #[test]
    fn a_second_process_cannot_take_the_database_lock() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("vassl.db");
        let held = DatabaseLock::acquire(&db_path).unwrap();
        let err = DatabaseLock::acquire(&db_path).unwrap_err();
        assert!(err.to_string().contains("already open"), "{err}");
        drop(held);
        DatabaseLock::acquire(&db_path).unwrap();
    }

    #[test]
    fn an_interrupted_swap_is_undone_then_the_restore_is_retried() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = staged_restore_fixture(dir.path());
        // Simulate a crash after the live file was moved aside but before the staged copy moved.
        let kept = unique_backup_prefix(&db_path);
        std::fs::write(
            restore_journal_path(&db_path),
            kept.as_os_str().as_encoded_bytes(),
        )
        .unwrap();
        std::fs::rename(&db_path, &kept).unwrap();
        assert!(!db_path.exists());

        let kept_now = apply_staged_restore(&db_path).unwrap().unwrap();
        assert!(!restore_journal_path(&db_path).exists());
        let old = open_connection(&kept_now).unwrap();
        sign_in(&old, "other", "secret123").unwrap().unwrap();
        let restored = open_connection(&db_path).unwrap();
        assert_eq!(first_sku(&restored), "CAM-1");
    }

    #[test]
    fn a_journal_left_after_a_finished_swap_is_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = staged_restore_fixture(dir.path());
        apply_staged_restore(&db_path).unwrap().unwrap();
        std::fs::write(
            restore_journal_path(&db_path),
            b"/nowhere/vassl.db.before-restore",
        )
        .unwrap();

        assert_eq!(apply_staged_restore(&db_path).unwrap(), None);
        assert!(!restore_journal_path(&db_path).exists());
        let restored = open_connection(&db_path).unwrap();
        assert_eq!(first_sku(&restored), "CAM-1");
    }

    #[test]
    fn backup_refuses_to_overwrite_live_database_or_wal() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("vassl.db");
        let conn = open_connection(&db_path).unwrap();
        crate::create_first_admin(&conn, "admin", "secret123").unwrap();

        let err_db = backup_database(&conn, &db_path).unwrap_err();
        assert!(err_db.to_string().contains("live database"), "{err_db}");
        for suffix in ["-wal", "-shm", ".lock", ".restore", ".restore-journal"] {
            let err = backup_database(&conn, &with_suffix(&db_path, suffix)).unwrap_err();
            assert!(
                err.to_string().contains("live database"),
                "expected refusal for {suffix}: {err}"
            );
        }
    }

    #[test]
    fn restore_recovery_rejects_unreadable_and_clears_empty_journals() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("vassl.db");
        let journal = restore_journal_path(&db_path);

        // If a journal exists as a directory (unreadable as UTF-8 file), fail rather than skipping.
        std::fs::create_dir(&journal).unwrap();
        assert!(apply_staged_restore(&db_path).is_err());
        std::fs::remove_dir(&journal).unwrap();

        // An empty journal is synced before any rename happens, so clearing it preserves recovery.
        std::fs::write(&journal, b"   \n").unwrap();
        std::fs::write(staged_restore_path(&db_path), b"pending").unwrap();
        recover_interrupted_restore(&db_path).unwrap();
        assert!(!journal.exists());
        assert!(staged_restore_path(&db_path).exists());
    }

    #[test]
    fn backup_preserves_existing_file_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let conn = test_support::signed_in_conn();
        crate::create_user(
            &conn,
            &crate::NewUser {
                username: "clerk".into(),
                password: "password1".into(),
                is_admin: false,
                permissions: vassl_tools_core::Permissions::ALL,
            },
        )
        .unwrap();
        sign_in(&conn, "clerk", "password1").unwrap().unwrap();
        crate::change_own_password(&conn, "password1", "clerkpass1").unwrap();

        let existing = dir.path().join("existing.sqlite");
        std::fs::write(&existing, b"previous-backup").unwrap();
        assert!(backup_database(&conn, &existing).is_err());
        assert_eq!(std::fs::read(&existing).unwrap(), b"previous-backup");
    }

    #[test]
    fn restore_rejects_files_that_are_not_vassl_databases() {
        let dir = tempfile::tempdir().unwrap();
        let other = dir.path().join("other.sqlite");
        Connection::open(&other)
            .unwrap()
            .execute_batch("CREATE TABLE notes (text TEXT)")
            .unwrap();
        let conn = test_support::signed_in_conn();
        let err = stage_restore(&conn, &other, &dir.path().join("vassl.db")).unwrap_err();
        assert!(err.to_string().contains("not a VASSL database"), "{err}");
    }

    #[test]
    fn restore_rejects_corrupt_or_newer_schema_without_touching_live_db() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("vassl.db");
        let live = open_connection(&db_path).unwrap();
        crate::create_first_admin(&live, "admin", "secret123").unwrap();

        let corrupt = dir.path().join("corrupt.sqlite");
        std::fs::write(&corrupt, b"not sqlite bytes at all").unwrap();
        assert!(stage_restore(&live, &corrupt, &db_path).is_err());
        assert!(!staged_restore_path(&db_path).exists());

        let newer = dir.path().join("newer.sqlite");
        let newer_conn = open_connection(&newer).unwrap();
        newer_conn
            .execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, '2027-01-01T00:00:00Z')",
                [crate::migrations::LATEST_VERSION + 5],
            )
            .unwrap();
        drop(newer_conn);

        let err = stage_restore(&live, &newer, &db_path).unwrap_err();
        assert!(err.to_string().contains("newer schema"), "{err}");
        assert!(!staged_restore_path(&db_path).exists());

        // Also ensure an externally corrupted staged file does not touch db_path.
        std::fs::write(staged_restore_path(&db_path), b"corrupted").unwrap();
        drop(live);
        assert!(apply_staged_restore(&db_path).is_err());
        let reopened = open_connection(&db_path).unwrap();
        sign_in(&reopened, "admin", "secret123").unwrap().unwrap();
    }

    #[test]
    fn restore_converts_legacy_database_so_quotation_delete_cascades() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("legacy.sqlite");
        let legacy_conn = Connection::open(&legacy).unwrap();
        legacy_conn
            .execute_batch(
                "CREATE TABLE settings (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
                 CREATE TABLE users (id INTEGER PRIMARY KEY AUTOINCREMENT, username TEXT UNIQUE NOT NULL,
                    password_hash TEXT NOT NULL, is_admin INTEGER NOT NULL DEFAULT 0,
                    can_inventory INTEGER NOT NULL DEFAULT 0, can_pricebook INTEGER NOT NULL DEFAULT 0,
                    can_quotations INTEGER NOT NULL DEFAULT 0, allow_delete INTEGER NOT NULL DEFAULT 0,
                    allow_price_edit INTEGER NOT NULL DEFAULT 0, must_change_password INTEGER NOT NULL DEFAULT 0,
                    is_active INTEGER NOT NULL DEFAULT 1, created_at TEXT NOT NULL);
                 CREATE TABLE suppliers (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, created_at TEXT NOT NULL);
                 CREATE TABLE products (id INTEGER PRIMARY KEY AUTOINCREMENT, sku TEXT UNIQUE NOT NULL,
                    name TEXT NOT NULL, unit TEXT NOT NULL, created_at TEXT NOT NULL);
                 CREATE TABLE projects (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
                    client_name TEXT NOT NULL, status TEXT NOT NULL DEFAULT 'active', created_at TEXT NOT NULL);
                 CREATE TABLE quotations (id INTEGER PRIMARY KEY AUTOINCREMENT, project_id INTEGER NOT NULL,
                    reference_number TEXT UNIQUE NOT NULL, status TEXT NOT NULL DEFAULT 'draft',
                    exchange_rate_jmd REAL NOT NULL DEFAULT 0, created_by TEXT NOT NULL,
                    created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
                 CREATE TABLE quotation_items (id INTEGER PRIMARY KEY AUTOINCREMENT,
                    quotation_id INTEGER NOT NULL REFERENCES quotations(id),
                    description TEXT NOT NULL, quantity REAL NOT NULL, unit_price_usd REAL NOT NULL,
                    total_usd REAL NOT NULL);
                 INSERT INTO projects (id, name, client_name, created_at) VALUES (1, 'Site', 'Acme', '2025-01-01');
                 INSERT INTO quotations (id, project_id, reference_number, exchange_rate_jmd, created_by, created_at, updated_at)
                    VALUES (1, 1, 'OLD-2025-0001', 0.0, 'boss', '2025-01-01', '2025-01-01');
                 INSERT INTO quotation_items (id, quotation_id, description, quantity, unit_price_usd, total_usd)
                    VALUES (1, 1, 'Camera', 2, 100.0, 200.0);",
            )
            .unwrap();
        legacy_conn
            .execute(
                "INSERT INTO users (id, username, password_hash, is_admin, created_at) \
                 VALUES (1, 'boss', ?1, 1, '2025-01-01')",
                [crate::hash_password("oldpass1").unwrap()],
            )
            .unwrap();
        drop(legacy_conn);

        let db_path = dir.path().join("vassl.db");
        let live = open_connection(&db_path).unwrap();
        crate::create_first_admin(&live, "admin", "secret123").unwrap();
        stage_restore(&live, &legacy, &db_path).unwrap();
        drop(live);

        apply_staged_restore(&db_path).unwrap().unwrap();
        let restored = open_connection(&db_path).unwrap();
        sign_in(&restored, "boss", "oldpass1").unwrap().unwrap();
        let quote = crate::get_quotation(&restored, 1).unwrap();
        assert!((quote.exchange_rate_jmd - 157.5).abs() < 1e-6);
        delete_quotation(&restored, 1).unwrap();
    }

    #[test]
    fn restore_captures_uncheckpointed_wal_pages() {
        let dir = tempfile::tempdir().unwrap();
        let source_path = dir.path().join("source.db");
        let source = open_connection(&source_path).unwrap();
        crate::create_first_admin(&source, "admin", "secret123").unwrap();
        let proj = create_project(
            &source,
            NewProject {
                name: "WAL Project".into(),
                client_name: "Acme".into(),
                ..Default::default()
            },
        )
        .unwrap();
        create_quotation(
            &source,
            NewQuotation {
                project_id: proj.id,
                reference_number: "VASSL-2026-0001".into(),
                status: QuotationStatus::Draft,
                notes: None,
                quotation_date: None,
                exchange_rate_jmd: 157.5,
                discount_percent: 0.0,
                gct_percent: 15.0,
                validity_days: 30,
            },
        )
        .unwrap();
        // Keep `source` open without checkpointing so pages sit in source.db-wal.
        let db_path = dir.path().join("vassl.db");
        let live = open_connection(&db_path).unwrap();
        crate::create_first_admin(&live, "other", "secret123").unwrap();
        stage_restore(&live, &source_path, &db_path).unwrap();
        drop(live);
        drop(source);

        apply_staged_restore(&db_path).unwrap().unwrap();
        let restored = open_connection(&db_path).unwrap();
        let quotations: i64 = restored
            .query_row("SELECT COUNT(*) FROM quotations", [], |row| row.get(0))
            .unwrap();
        assert_eq!(quotations, 1);
    }
}
