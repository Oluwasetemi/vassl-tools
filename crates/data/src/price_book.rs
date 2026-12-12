use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{duty_cost, selling_price, NewPriceEntry, Permission, PriceEntry};

use crate::{audit::log_audit, session, write};

/// A lookup list: any signed-in user may read it (see the crate's read policy).
pub fn list_price_entries(conn: &Connection) -> Result<Vec<PriceEntry>> {
    session::require(conn, &[])?;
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

/// The entry in force for each product: the latest effective date, then the latest entry.
/// A lookup list: any signed-in user may read it (see the crate's read policy).
pub fn latest_price_entries(conn: &Connection) -> Result<Vec<PriceEntry>> {
    session::require(conn, &[])?;
    let mut stmt = conn.prepare(
        "SELECT id, product_id, quantity, cost_price_usd, duty_cost_usd, markup_percent, \
         selling_price_usd, effective_date, notes, currency FROM ( \
           SELECT *, ROW_NUMBER() OVER ( \
             PARTITION BY product_id ORDER BY effective_date DESC, id DESC) AS rank \
           FROM price_book_entries) \
         WHERE rank = 1 ORDER BY effective_date DESC, id DESC",
    )?;
    let rows = stmt
        .query_map([], price_entry_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// A lookup list: any signed-in user may read it (see the crate's read policy).
pub fn list_price_entries_for_product(
    conn: &Connection,
    product_id: i64,
) -> Result<Vec<PriceEntry>> {
    session::require(conn, &[])?;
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

/// Duty for `entry`, worked out from its product's duty rate as it is now.
fn product_duty(conn: &Connection, entry: &NewPriceEntry) -> Result<f64> {
    let duty_percent: f64 = conn
        .query_row(
            "SELECT duty_percent FROM products WHERE id = ?1",
            [entry.product_id],
            |row| row.get(0),
        )
        .map_err(|_| anyhow::anyhow!("Choose a product for this price."))?;
    Ok(duty_cost(entry.cost_price_usd, duty_percent))
}

pub fn create_price_entry(conn: &Connection, entry: NewPriceEntry) -> Result<PriceEntry> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Pricebook])?;
        entry.validate()?;
        let duty = product_duty(conn, &entry)?;
        let selling = selling_price(entry.cost_price_usd, duty, entry.markup_percent)?;
        conn.execute(
            "INSERT INTO price_book_entries (product_id, quantity, cost_price_usd, duty_cost_usd, \
             markup_percent, selling_price_usd, effective_date, notes, currency) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                entry.product_id,
                entry.quantity,
                entry.cost_price_usd,
                duty,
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
        entry.validate()?;
        let old = get_price_entry(conn, id)?;
        let duty = product_duty(conn, &entry)?;
        let selling = selling_price(entry.cost_price_usd, duty, entry.markup_percent)?;
        conn.execute(
            "UPDATE price_book_entries SET product_id = ?1, cost_price_usd = ?2, duty_cost_usd = ?3, \
             markup_percent = ?4, selling_price_usd = ?5, effective_date = ?6, notes = ?7, currency = ?8, quantity = ?9 \
             WHERE id = ?10",
            params![
                entry.product_id,
                entry.cost_price_usd,
                duty,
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
#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{product, signed_in_conn};

    #[test]
    fn latest_price_is_by_effective_date_not_insertion_order() {
        let conn = signed_in_conn();
        let id = product(&conn, "CAM-1").id;
        let entry = |date: &str, cost| NewPriceEntry {
            product_id: id,
            quantity: 1.0,
            cost_price_usd: cost,
            markup_percent: 30.0,
            effective_date: date.into(),
            notes: None,
            currency: "USD".into(),
        };
        create_price_entry(&conn, entry("2026-03-01", 20.0)).unwrap();
        create_price_entry(&conn, entry("2026-01-01", 10.0)).unwrap();
        let latest = latest_price_entries(&conn).unwrap();
        assert_eq!(latest.len(), 1);
        assert_eq!(latest[0].effective_date, "2026-03-01");
    }
}
