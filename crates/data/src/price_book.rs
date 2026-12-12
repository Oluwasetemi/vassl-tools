use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::{selling_price, NewPriceEntry, Permission, PriceEntry};

use crate::{audit::log_audit, session, write};

pub fn list_price_entries(conn: &Connection) -> Result<Vec<PriceEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, product_id, quantity, cost_price_usd, duty_cost_usd, markup_percent, \
         selling_price_usd, effective_date, notes, currency FROM price_book_entries \
         ORDER BY effective_date DESC, id DESC",
    )?;
    {
        let rows = stmt
            .query_map([], price_entry_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub fn latest_price_entries(conn: &Connection) -> Result<Vec<PriceEntry>> {
    let mut stmt = conn.prepare(
        "SELECT p.id, p.product_id, p.quantity, p.cost_price_usd, p.duty_cost_usd, p.markup_percent, \
         p.selling_price_usd, p.effective_date, p.notes, p.currency \
         FROM price_book_entries p \
         JOIN (SELECT product_id, MAX(id) AS id FROM price_book_entries GROUP BY product_id) latest \
         ON latest.id = p.id ORDER BY p.effective_date DESC, p.id DESC",
    )?;
    {
        let rows = stmt
            .query_map([], price_entry_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub fn list_price_entries_for_product(
    conn: &Connection,
    product_id: i64,
) -> Result<Vec<PriceEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, product_id, quantity, cost_price_usd, duty_cost_usd, markup_percent, \
         selling_price_usd, effective_date, notes, currency FROM price_book_entries \
         WHERE product_id = ?1 ORDER BY effective_date DESC, id DESC",
    )?;
    {
        let rows = stmt
            .query_map([product_id], price_entry_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub fn create_price_entry(conn: &Connection, entry: NewPriceEntry) -> Result<PriceEntry> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Pricebook])?;
        let selling = selling_price(
            entry.cost_price_usd,
            entry.duty_cost_usd,
            entry.markup_percent,
        )?;
        conn.execute(
            "INSERT INTO price_book_entries (product_id, quantity, cost_price_usd, duty_cost_usd, \
             markup_percent, selling_price_usd, effective_date, notes, currency) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                entry.product_id,
                entry.quantity,
                entry.cost_price_usd,
                entry.duty_cost_usd,
                entry.markup_percent,
                selling,
                entry.effective_date,
                entry.notes,
                entry.currency,
            ],
        )?;
        let id = conn.last_insert_rowid();
        let created = get_price_entry(conn, id)?;
        log_audit(
            conn,
            "price_book_entries",
            id,
            "create",
            Option::<&PriceEntry>::None,
            Some(&created),
        )?;
        Ok(created)
    })
}

pub fn update_price_entry(conn: &Connection, id: i64, entry: NewPriceEntry) -> Result<PriceEntry> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Pricebook, Permission::PriceEdit])?;
        let old = get_price_entry(conn, id)?;
        let selling = selling_price(
            entry.cost_price_usd,
            entry.duty_cost_usd,
            entry.markup_percent,
        )?;
        conn.execute(
            "UPDATE price_book_entries SET product_id = ?1, cost_price_usd = ?2, duty_cost_usd = ?3, \
             markup_percent = ?4, selling_price_usd = ?5, effective_date = ?6, notes = ?7, currency = ?8, quantity = ?9 \
             WHERE id = ?10",
            params![
                entry.product_id,
                entry.cost_price_usd,
                entry.duty_cost_usd,
                entry.markup_percent,
                selling,
                entry.effective_date,
                entry.notes,
                entry.currency,
                entry.quantity,
                id,
            ],
        )?;
        let updated = get_price_entry(conn, id)?;
        log_audit(
            conn,
            "price_book_entries",
            id,
            "update",
            Some(&old),
            Some(&updated),
        )?;
        Ok(updated)
    })
}

pub fn delete_price_entry(conn: &Connection, id: i64) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Pricebook, Permission::Delete])?;
        let old = get_price_entry(conn, id)?;
        conn.execute("DELETE FROM price_book_entries WHERE id = ?1", [id])?;
        log_audit(
            conn,
            "price_book_entries",
            id,
            "delete",
            Some(&old),
            Option::<&PriceEntry>::None,
        )?;
        Ok(())
    })
}

pub fn get_price_entry(conn: &Connection, id: i64) -> Result<PriceEntry> {
    Ok(conn.query_row(
        "SELECT id, product_id, quantity, cost_price_usd, duty_cost_usd, markup_percent, \
         selling_price_usd, effective_date, notes, currency FROM price_book_entries WHERE id = ?1",
        [id],
        price_entry_from_row,
    )?)
}

fn price_entry_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PriceEntry> {
    Ok(PriceEntry {
        id: row.get(0)?,
        product_id: row.get(1)?,
        quantity: row.get(2)?,
        cost_price_usd: row.get(3)?,
        duty_cost_usd: row.get(4)?,
        markup_percent: row.get(5)?,
        selling_price_usd: row.get(6)?,
        effective_date: row.get(7)?,
        notes: row.get(8)?,
        currency: row.get(9)?,
    })
}
