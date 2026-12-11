use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::{
    NewQuotation, NewQuotationItem, Permission, Quotation, QuotationItem, QuotationStatus,
};

use crate::{audit::log_audit, session, unique_violation, write};

pub fn list_quotations(conn: &Connection) -> Result<Vec<Quotation>> {
    let mut stmt = conn.prepare(
        "SELECT id, project_id, reference_number, status, notes, quotation_date, exchange_rate_jmd, \
         discount_percent, gct_percent, validity_days, created_by, created_at, updated_at \
         FROM quotations ORDER BY updated_at DESC, id DESC",
    )?;
    {
        let rows = stmt
            .query_map([], quotation_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub fn create_quotation(conn: &Connection, quote: NewQuotation) -> Result<Quotation> {
    write(conn, |conn| {
        let author = session::require(conn, &[Permission::Quotations])?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO quotations (project_id, reference_number, status, notes, quotation_date, \
             exchange_rate_jmd, discount_percent, gct_percent, validity_days, created_by, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                quote.project_id,
                quote.reference_number,
                status_to_str(&quote.status),
                quote.notes,
                quote.quotation_date,
                quote.exchange_rate_jmd,
                quote.discount_percent,
                quote.gct_percent,
                quote.validity_days,
                author.username,
                now,
                now,
            ],
        )
        .map_err(unique_violation(format!(
            "The reference \"{}\" is already used by another quotation.",
            quote.reference_number
        )))?;
        let id = conn.last_insert_rowid();
        let created = get_quotation(conn, id)?;
        log_audit(
            conn,
            "quotations",
            id,
            "create",
            Option::<&Quotation>::None,
            Some(&created),
        )?;
        Ok(created)
    })
}

pub fn update_quotation(conn: &Connection, id: i64, quote: NewQuotation) -> Result<Quotation> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        let old = get_quotation(conn, id)?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE quotations SET project_id = ?1, reference_number = ?2, status = ?3, notes = ?4, \
             quotation_date = ?5, exchange_rate_jmd = ?6, discount_percent = ?7, gct_percent = ?8, \
             validity_days = ?9, updated_at = ?10 WHERE id = ?11",
            params![
                quote.project_id,
                quote.reference_number,
                status_to_str(&quote.status),
                quote.notes,
                quote.quotation_date,
                quote.exchange_rate_jmd,
                quote.discount_percent,
                quote.gct_percent,
                quote.validity_days,
                now,
                id,
            ],
        )
        .map_err(unique_violation(format!(
            "The reference \"{}\" is already used by another quotation.",
            quote.reference_number
        )))?;
        let updated = get_quotation(conn, id)?;
        log_audit(conn, "quotations", id, "update", Some(&old), Some(&updated))?;
        Ok(updated)
    })
}

pub fn delete_quotation(conn: &Connection, id: i64) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations, Permission::Delete])?;
        let old = get_quotation(conn, id)?;
        conn.execute("DELETE FROM quotations WHERE id = ?1", [id])?;
        log_audit(
            conn,
            "quotations",
            id,
            "delete",
            Some(&old),
            Option::<&Quotation>::None,
        )?;
        Ok(())
    })
}

pub fn get_quotation(conn: &Connection, id: i64) -> Result<Quotation> {
    Ok(conn.query_row(
        "SELECT id, project_id, reference_number, status, notes, quotation_date, exchange_rate_jmd, \
         discount_percent, gct_percent, validity_days, created_by, created_at, updated_at FROM quotations WHERE id = ?1",
        [id],
        quotation_from_row,
    )?)
}

/// Proposes the next free reference such as `VASSL-2026-0004` for the configured prefix.
///
/// Numbers continue from the highest one in use this year, so deleting a quotation never makes
/// the next proposal collide with one that still exists.
pub fn next_quotation_reference(conn: &Connection) -> Result<String> {
    let year = chrono::Utc::now().format("%Y").to_string();
    let prefix_setting = crate::get_setting(conn, "quotations.prefix")?
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "VASSL".into());
    let prefix = format!("{}-{year}-", prefix_setting.trim());

    // substr() compares the prefix literally; LIKE would treat `_` and `%` in it as wildcards.
    let mut stmt = conn.prepare(
        "SELECT reference_number FROM quotations \
         WHERE substr(reference_number, 1, length(?1)) = ?1",
    )?;
    let highest = stmt
        .query_map([&prefix], |row| row.get::<_, String>(0))?
        .filter_map(|reference| reference.ok())
        .filter_map(|reference| reference_sequence(&prefix, &reference))
        .max()
        .unwrap_or(0);
    Ok(format!("{prefix}{:04}", highest + 1))
}

fn reference_sequence(prefix: &str, reference: &str) -> Option<u32> {
    let suffix = reference.strip_prefix(prefix)?;
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok()
}

pub fn add_quotation_item(conn: &Connection, item: NewQuotationItem) -> Result<QuotationItem> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        conn.execute(
            "INSERT INTO quotation_items (quotation_id, product_id, description, quantity, unit, unit_price_usd, discount_percent, total_usd) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![item.quotation_id, item.product_id, item.description, item.quantity, item.unit, item.unit_price_usd, item.discount_percent, item.total_usd],
        )?;
        let item = get_quotation_item(conn, conn.last_insert_rowid())?;
        log_audit(
            conn,
            "quotation_items",
            item.id,
            "create",
            None::<&QuotationItem>,
            Some(&item),
        )?;
        Ok(item)
    })
}

pub fn list_quotation_items(conn: &Connection, quotation_id: i64) -> Result<Vec<QuotationItem>> {
    let mut stmt = conn.prepare(
        "SELECT id, quotation_id, product_id, description, quantity, unit, unit_price_usd, discount_percent, total_usd \
         FROM quotation_items WHERE quotation_id = ?1 ORDER BY id",
    )?;
    {
        let rows = stmt
            .query_map([quotation_id], quotation_item_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub fn get_quotation_item(conn: &Connection, id: i64) -> Result<QuotationItem> {
    Ok(conn.query_row(
        "SELECT id, quotation_id, product_id, description, quantity, unit, unit_price_usd, discount_percent, total_usd FROM quotation_items WHERE id = ?1",
        [id],
        quotation_item_from_row,
    )?)
}

fn quotation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Quotation> {
    Ok(Quotation {
        id: row.get(0)?,
        project_id: row.get(1)?,
        reference_number: row.get(2)?,
        status: status_from_str(&row.get::<_, String>(3)?),
        notes: row.get(4)?,
        quotation_date: row.get(5)?,
        exchange_rate_jmd: row.get(6)?,
        discount_percent: row.get(7)?,
        gct_percent: row.get(8)?,
        validity_days: row.get(9)?,
        created_by: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn quotation_item_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuotationItem> {
    Ok(QuotationItem {
        id: row.get(0)?,
        quotation_id: row.get(1)?,
        product_id: row.get(2)?,
        description: row.get(3)?,
        quantity: row.get(4)?,
        unit: row.get(5)?,
        unit_price_usd: row.get(6)?,
        discount_percent: row.get(7)?,
        total_usd: row.get(8)?,
    })
}

fn status_to_str(status: &QuotationStatus) -> &'static str {
    match status {
        QuotationStatus::Draft => "draft",
        QuotationStatus::Sent => "sent",
        QuotationStatus::Accepted => "accepted",
        QuotationStatus::Rejected => "rejected",
    }
}

fn status_from_str(status: &str) -> QuotationStatus {
    match status {
        "sent" => QuotationStatus::Sent,
        "accepted" => QuotationStatus::Accepted,
        "rejected" => QuotationStatus::Rejected,
        _ => QuotationStatus::Draft,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_first_admin, ensure_general_project, migrate, set_setting};

    fn signed_in() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        create_first_admin(&conn, "admin", "secret123").unwrap();
        conn
    }

    fn quote(conn: &Connection, reference: String) -> NewQuotation {
        NewQuotation {
            project_id: ensure_general_project(conn).unwrap().id,
            reference_number: reference,
            status: QuotationStatus::Draft,
            notes: None,
            quotation_date: None,
            exchange_rate_jmd: 157.5,
            discount_percent: 0.0,
            gct_percent: 15.0,
            validity_days: 30,
        }
    }

    #[test]
    fn reference_numbers_skip_past_deleted_quotations() {
        let conn = signed_in();
        let mut ids = Vec::new();
        for _ in 0..3 {
            let reference = next_quotation_reference(&conn).unwrap();
            ids.push(create_quotation(&conn, quote(&conn, reference)).unwrap().id);
        }
        delete_quotation(&conn, ids[1]).unwrap();

        let next = next_quotation_reference(&conn).unwrap();
        assert!(next.ends_with("-0004"), "{next}");
        create_quotation(&conn, quote(&conn, next)).unwrap();
    }

    #[test]
    fn reference_prefix_is_matched_literally() {
        let conn = signed_in();
        set_setting(&conn, "quotations.prefix", "Q_").unwrap();
        let year = chrono::Utc::now().format("%Y");
        // `QX-…` would match `Q_-…` under LIKE.
        create_quotation(&conn, quote(&conn, format!("QX-{year}-0042"))).unwrap();
        assert_eq!(
            next_quotation_reference(&conn).unwrap(),
            format!("Q_-{year}-0001")
        );
    }

    #[test]
    fn created_by_comes_from_the_session_and_survives_edits() {
        let conn = signed_in();
        let created = create_quotation(&conn, quote(&conn, "R-1".into())).unwrap();
        assert_eq!(created.created_by, "admin");
        let mut edit = quote(&conn, "R-1".into());
        edit.notes = Some("revised".into());
        let updated = update_quotation(&conn, created.id, edit).unwrap();
        assert_eq!(updated.created_by, "admin");
    }

    #[test]
    fn reference_sequence_ignores_non_numeric_suffixes() {
        assert_eq!(reference_sequence("V-2026-", "V-2026-0012"), Some(12));
        assert_eq!(reference_sequence("V-2026-", "V-2026-12a"), None);
        assert_eq!(reference_sequence("V-2026-", "V-2026-"), None);
    }
}
