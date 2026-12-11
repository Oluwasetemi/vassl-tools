//! Copies of the database: backing up to a file, and restoring one at the next start.

use std::path::{Path, PathBuf};

use anyhow::{bail, Context as _, Result};
use rusqlite::{Connection, OpenFlags};
use vassl_tools_core::Permission;

use crate::session;

/// Writes a consistent, compacted copy of the open database to `dest`. Requires administrator
/// rights, because the copy holds everything, password hashes included.
pub fn backup_database(conn: &Connection, dest: &Path) -> Result<()> {
    session::require(conn, &[Permission::Admin])?;
    if dest.exists() {
        // VACUUM INTO refuses to overwrite; the save dialog has already asked the user.
        std::fs::remove_file(dest)
            .with_context(|| format!("Could not replace {}", dest.display()))?;
    }
    let dest = dest
        .to_str()
        .context("The backup path is not valid UTF-8.")?;
    conn.execute("VACUUM INTO ?1", [dest])
        .context("Could not write the backup")?;
    Ok(())
}

/// Where a database chosen for restore waits until the next start.
pub fn staged_restore_path(db_path: &Path) -> PathBuf {
    with_suffix(db_path, ".restore")
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Checks that `source` is a VASSL Tools database (or an old VASSL one) and copies it next to
/// `db_path`, to replace it at the next start. Requires administrator rights.
pub fn stage_restore(conn: &Connection, source: &Path, db_path: &Path) -> Result<()> {
    session::require(conn, &[Permission::Admin])?;
    let candidate = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Could not open {}", source.display()))?;
    let has_table = |name: &str| -> Result<bool> {
        Ok(candidate.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [name],
            |row| row.get::<_, i64>(0),
        )? > 0)
    };
    if !has_table("users")? || !has_table("products")? {
        bail!("{} is not a VASSL database.", source.display());
    }
    drop(candidate);
    std::fs::copy(source, staged_restore_path(db_path))
        .with_context(|| format!("Could not copy {}", source.display()))?;
    Ok(())
}

/// If a restore is staged for `db_path`, moves the current database (and its WAL files) aside
/// as `<name>.before-restore-<time>` and puts the staged copy in its place. Returns the path the
/// old database was kept at. Call before opening the database.
pub fn apply_staged_restore(db_path: &Path) -> Result<Option<PathBuf>> {
    let staged = staged_restore_path(db_path);
    if !staged.exists() {
        return Ok(None);
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let kept = with_suffix(db_path, &format!(".before-restore-{stamp}"));
    for suffix in ["", "-wal", "-shm"] {
        let current = with_suffix(db_path, suffix);
        if current.exists() {
            std::fs::rename(&current, with_suffix(&kept, suffix))
                .with_context(|| format!("Could not move {} aside", current.display()))?;
        }
    }
    std::fs::rename(&staged, db_path).context("Could not put the restored database in place")?;
    Ok(Some(kept))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{list_products, open_connection, sign_in, test_support};

    #[test]
    fn backup_then_restore_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let conn = test_support::signed_in_conn();
        test_support::product(&conn, "CAM-1");
        let backup = dir.path().join("backup.sqlite");
        backup_database(&conn, &backup).unwrap();
        // A second backup to the same file replaces it.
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
        assert_eq!(list_products(&restored).unwrap()[0].sku, "CAM-1");

        assert_eq!(apply_staged_restore(&db_path).unwrap(), None);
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
}
