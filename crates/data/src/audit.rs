use anyhow::Result;
use rusqlite::{params, Connection};
use serde::Serialize;
use vassl_tools_core::AuditEntry;

const LOCAL_WORKER: &str = "local worker";

fn current_audit_user(conn: &Connection) -> Result<String> {
    let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = 'current_user'")?;
    let mut rows = stmt.query([])?;
    Ok(rows
        .next()?
        .map(|row| row.get::<_, String>(0))
        .transpose()?
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| LOCAL_WORKER.into()))
}

pub fn log_audit<T: Serialize>(
    conn: &Connection,
    table_name: &str,
    record_id: i64,
    action: &str,
    old_value: Option<&T>,
    new_value: Option<&T>,
) -> Result<()> {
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
            current_audit_user(conn)?,
            chrono::Utc::now().to_rfc3339(),
            old_json,
            new_json,
        ],
    )?;

    Ok(())
}

pub fn latest_audit(conn: &Connection) -> Result<Option<AuditEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, table_name, record_id, action, changed_by, changed_at, old_value, new_value \
         FROM audit_log ORDER BY id DESC LIMIT 1",
    )?;
    let mut rows = stmt.query([])?;

    if let Some(row) = rows.next()? {
        Ok(Some(AuditEntry {
            id: row.get(0)?,
            table_name: row.get(1)?,
            record_id: row.get(2)?,
            action: row.get(3)?,
            changed_by: row.get(4)?,
            changed_at: row.get(5)?,
            old_value: row.get(6)?,
            new_value: row.get(7)?,
        }))
    } else {
        Ok(None)
    }
}
