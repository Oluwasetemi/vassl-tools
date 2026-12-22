use anyhow::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use vassl_tools_core::{tables_with_kind_matching, AuditEntry, Permission};

use crate::session::{self, AccessError};

/// Records a change, attributed to the signed-in user.
///
/// # Errors
///
/// Fails when nobody is signed in, serialization fails, or the database cannot be read or written.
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

/// One page of the audit trail and totals for everything the filter matches.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AuditPage {
    /// The newest matching entries, newest first, at most the requested number.
    pub entries: Vec<AuditEntry>,
    /// How many entries match, loaded or not.
    pub total: usize,
    pub created: usize,
    pub deleted: usize,
    /// How many different people made the matching changes.
    pub people: usize,
}

/// The newest `limit` entries matching `filter`, newest first, with totals over every match.
///
/// The filter matches, case ignored, part of the user's name, the table, what its records are
/// called ("stock movement"), or the action; `#12` or `12` also matches record 12. Filtering in
/// the database means older history stays searchable however much has been logged since.
///
/// Requires administrator rights, because old and new values can hold anything ever saved.
///
/// # Errors
///
/// Fails when the signed-in user is not an administrator, or the query fails.
pub fn list_audit(conn: &Connection, filter: &str, limit: usize) -> Result<AuditPage> {
    session::require(conn, &[Permission::Admin])?;
    let query = filter.trim().to_lowercase();
    let pattern = format!(
        "%{}%",
        query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let record_id = query
        .strip_prefix('#')
        .unwrap_or(&query)
        .parse::<i64>()
        .ok();
    let tables = serde_json::to_string(&tables_with_kind_matching(&query))?;
    let condition = "(?1 = '' \
         OR lower(changed_by) LIKE ?2 ESCAPE '\\' \
         OR lower(table_name) LIKE ?2 ESCAPE '\\' \
         OR lower(action) LIKE ?2 ESCAPE '\\' \
         OR record_id = ?3 \
         OR table_name IN (SELECT value FROM json_each(?4)))";
    let args = params![query, pattern, record_id, tables];

    let (total, created, deleted, people) = conn.query_row(
        &format!(
            "SELECT count(*), \
             coalesce(sum(lower(action) = 'create'), 0), \
             coalesce(sum(lower(action) = 'delete'), 0), \
             count(DISTINCT changed_by) \
             FROM audit_log WHERE {condition}"
        ),
        args,
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
            ))
        },
    )?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {AUDIT_COLUMNS} FROM audit_log WHERE {condition} ORDER BY id DESC LIMIT ?5"
    ))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let entries = stmt
        .query_map(params![query, pattern, record_id, tables, limit], audit_row)?
        .collect::<rusqlite::Result<_>>()?;
    let count = |n: i64| usize::try_from(n).unwrap_or(0);
    Ok(AuditPage {
        entries,
        total: count(total),
        created: count(created),
        deleted: count(deleted),
        people: count(people),
    })
}

/// The newest entry, for the status bar. Its old and new values are left out.
/// Requires administrator rights (see the crate's read policy).
///
/// # Errors
///
/// Fails when the signed-in user lacks administrator rights or the query fails.
pub fn latest_audit(conn: &Connection) -> Result<Option<AuditEntry>> {
    session::require(conn, &[Permission::Admin])?;
    let mut stmt = conn.prepare(
        "SELECT id, table_name, record_id, action, changed_by, changed_at, NULL, NULL \
         FROM audit_log WHERE action NOT IN ('sign_in', 'sign_out') ORDER BY id DESC LIMIT 1",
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
        let before = list_audit(&conn, "", 0).unwrap().total;
        for id in 1..=3 {
            log_audit(&conn, "products", id, "create", None::<&()>, None).unwrap();
        }
        let page = list_audit(&conn, "", 2).unwrap();
        assert_eq!(page.total, before + 3);
        assert_eq!(
            page.entries
                .iter()
                .map(|entry| entry.record_id)
                .collect::<Vec<_>>(),
            [3, 2]
        );
        assert_eq!(latest_audit(&conn).unwrap().unwrap().record_id, 3);
    }

    #[test]
    fn filters_in_the_database_beyond_the_page_and_counts_legacy_actions() {
        let conn = signed_in_conn();
        let before = list_audit(&conn, "", 0).unwrap();
        // The previous app wrote upper-case actions.
        log_audit(&conn, "stock_entries", 7, "CREATE", None::<&()>, None).unwrap();
        for id in 1..=600 {
            log_audit(&conn, "products", id, "update", None::<&()>, None).unwrap();
        }
        log_audit(&conn, "suppliers", 3, "DELETE", None::<&()>, None).unwrap();

        // The stock entry is far behind the newest 500, and is still found.
        let page = list_audit(&conn, "stock movement", 50).unwrap();
        assert_eq!(page.total, 1);
        assert_eq!(page.entries[0].record_id, 7);
        assert_eq!(page.created, 1);

        let all = list_audit(&conn, "", 10).unwrap();
        assert_eq!((all.total, all.entries.len()), (before.total + 602, 10));
        assert_eq!(
            (all.created, all.deleted, all.people),
            (before.created + 1, before.deleted + 1, before.people.max(1))
        );

        // Record 7: the stock entry and product 7.
        assert_eq!(list_audit(&conn, "#7", 10).unwrap().total, 2);
        assert_eq!(list_audit(&conn, "delete", 10).unwrap().total, 1);
        // `_` and `%` are matched literally, not as wildcards.
        assert_eq!(list_audit(&conn, "100%", 10).unwrap().total, 0);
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
        assert!(list_audit(&conn, "", 10).is_err());
        assert!(latest_audit(&conn).is_err());
        sign_out(&conn).unwrap();
        assert!(list_audit(&conn, "", 10).is_err());
        assert!(latest_audit(&conn).is_err());
    }
}
