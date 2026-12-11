use anyhow::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use vassl_tools_core::{AuditEntry, Permission};

use crate::session::{self, AccessError};

/// Records a change, attributed to the signed-in user. Fails when nobody is signed in.
pub fn log_audit<T: Serialize>(
    conn: &Connection,
    table_name: &str,
    record_id: i64,
    action: &str,
    old_value: Option<&T>,
    new_value: Option<&T>,
) -> Result<()> {
    let author = session::current_user(conn)?.ok_or(AccessError::SignedOut)?;
    let old_json = old_value.map(serde_json::to_string).transpose()?;
    let new_json = new_value.map(serde_json::to_string).transpose()?;

    conn.execute(
        "INSERT INTO audit_log \
         (table_name, record_id, action, changed_by, changed_at, old_value, new_value) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            table_name,
            record_id,
            action,
            author.username,
            chrono::Utc::now().to_rfc3339(),
            old_json,
            new_json,
        ],
    )?;

    Ok(())
}

/// How many entries the audit viewer reads at most.
pub const AUDIT_PAGE: usize = 500;

const AUDIT_COLUMNS: &str =
    "id, table_name, record_id, action, changed_by, changed_at, old_value, new_value";

fn audit_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuditEntry> {
    Ok(AuditEntry {
        id: row.get(0)?,
        table_name: row.get(1)?,
        record_id: row.get(2)?,
        action: row.get(3)?,
        changed_by: row.get(4)?,
        changed_at: row.get(5)?,
        old_value: row.get(6)?,
        new_value: row.get(7)?,
    })
}

/// The newest `limit` audit entries, newest first. Requires administrator rights, because old and
/// new values can hold anything that was ever saved.
pub fn list_audit(conn: &Connection, limit: usize) -> Result<Vec<AuditEntry>> {
    session::require(conn, &[Permission::Admin])?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {AUDIT_COLUMNS} FROM audit_log ORDER BY id DESC LIMIT ?1"
    ))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let rows = stmt.query_map([limit], audit_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The newest entry, for the status bar. Its old and new values are left out.
pub fn latest_audit(conn: &Connection) -> Result<Option<AuditEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, table_name, record_id, action, changed_by, changed_at, NULL, NULL \
         FROM audit_log ORDER BY id DESC LIMIT 1",
    )?;
    let mut rows = stmt.query_map([], audit_row)?;
    Ok(rows.next().transpose()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_user, sign_in, sign_out, test_support::signed_in_conn, NewUser};

    #[test]
    fn lists_newest_first_up_to_the_limit() {
        let conn = signed_in_conn();
        for id in 1..=3 {
            log_audit(&conn, "products", id, "create", None::<&()>, None).unwrap();
        }
        let entries = list_audit(&conn, 2).unwrap();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.record_id)
                .collect::<Vec<_>>(),
            [3, 2]
        );
        assert_eq!(latest_audit(&conn).unwrap().unwrap().record_id, 3);
    }

    #[test]
    fn only_administrators_may_read_the_trail() {
        let conn = signed_in_conn();
        create_user(
            &conn,
            &NewUser {
                username: "clerk".into(),
                password: "secret123".into(),
                is_admin: false,
                permissions: vassl_tools_core::Permissions::ALL,
            },
        )
        .unwrap();
        sign_out(&conn).unwrap();
        sign_in(&conn, "clerk", "secret123").unwrap().unwrap();
        assert!(list_audit(&conn, 10).is_err());
        sign_out(&conn).unwrap();
        assert!(list_audit(&conn, 10).is_err());
    }
}
