use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{duty_cost, selling_price, NewPriceEntry, Permission, PriceEntry};

use crate::{audit::log_audit, load_app_settings, session, stock_entries, write};

/// A lookup list: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read or written.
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

/// A lookup list: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read or written.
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

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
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

/// Records a price typed in by a user and puts the quantity bought into stock, together or not at
/// all. Spreadsheet imports use [`create_price_entry`], which leaves stock alone.
///
/// # Errors
///
/// Fails as [`create_price_entry`] does.
pub fn record_purchase_price(conn: &Connection, entry: NewPriceEntry) -> Result<PriceEntry> {
    write(conn, |conn| {
        let created = create_price_entry(conn, entry)?;
        // Stock costs are kept in US dollars; a cost in a currency with no rate is left at 0.
        let unit_cost_usd = if created.currency.eq_ignore_ascii_case("USD") {
            created.cost_price_usd
        } else if created.currency.eq_ignore_ascii_case("JMD") {
            created.cost_price_usd / load_app_settings(conn)?.exchange_rate_jmd()
        } else {
            0.0
        };
        stock_entries::record_purchase(conn, created.product_id, created.quantity, unit_cost_usd)?;
        Ok(created)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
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

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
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

/// A lookup record: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, `id` does not exist, or the database cannot be read.
pub fn get_price_entry(conn: &Connection, id: i64) -> Result<PriceEntry> {
    session::require(conn, &[])?;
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

    fn entry_for(product_id: i64, quantity: f64, currency: &str) -> NewPriceEntry {
        NewPriceEntry {
            product_id,
            quantity,
            cost_price_usd: 315.0,
            markup_percent: 25.0,
            effective_date: "2026-12-01".into(),
            notes: None,
            currency: currency.into(),
        }
    }

    #[test]
    fn a_purchase_price_adds_its_quantity_to_stock() {
        let conn = signed_in_conn();
        let prod = product(&conn, "CAM-1");
        record_purchase_price(&conn, entry_for(prod.id, 4.0, "USD")).unwrap();
        record_purchase_price(&conn, entry_for(prod.id, 2.0, "JMD")).unwrap();
        assert_eq!(crate::stock_on_hand(&conn).unwrap()[&prod.id], 6.0);
        let costs: Vec<f64> = crate::list_stock_entries_for_product(&conn, prod.id)
            .unwrap()
            .into_iter()
            .map(|movement| movement.unit_cost_usd)
            .collect();
        // The J$ cost is converted at the default rate of 157.5.
        assert!(costs.contains(&315.0) && costs.contains(&2.0), "{costs:?}");
    }

    #[test]
    fn a_refused_price_adds_no_stock_and_an_imported_one_never_does() {
        let conn = signed_in_conn();
        let prod = product(&conn, "CAM-1");
        assert!(record_purchase_price(&conn, entry_for(prod.id, 0.0, "USD")).is_err());
        create_price_entry(&conn, entry_for(prod.id, 3.0, "USD")).unwrap();
        assert!(crate::list_stock_entries_for_product(&conn, prod.id)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn reading_a_price_entry_requires_signing_in() {
        let conn = signed_in_conn();
        let prod = product(&conn, "CAM-1");
        let entry = create_price_entry(
            &conn,
            NewPriceEntry {
                product_id: prod.id,
                quantity: 1.0,
                cost_price_usd: 10.0,
                markup_percent: 25.0,
                effective_date: "2026-12-01".into(),
                notes: None,
                currency: "USD".into(),
            },
        )
        .unwrap();
        assert_eq!(get_price_entry(&conn, entry.id).unwrap().id, entry.id);
        crate::sign_out(&conn).unwrap();
        assert!(get_price_entry(&conn, entry.id).is_err());
    }
}
