use std::collections::HashMap;
use vassl_tools_core::Validate as _;

use anyhow::{bail, Result};
use rusqlite::{params, Connection};
use vassl_tools_core::{AcquisitionType, NewStockEntry, Permission, StockEntry};

use crate::{audit::log_audit, session, write};

const STOCK_COLUMNS: &str = "id, product_id, quantity, unit_cost_usd, supplier, acquired_at, \
     acquisition_type, project_id, invoice_ref, notes";

fn acquisition_type_to_str(value: &AcquisitionType) -> &'static str {
    match value {
        AcquisitionType::Project => "project",
        AcquisitionType::Restock => "restock",
        AcquisitionType::Adjustment => "adjustment",
    }
}

fn acquisition_type_from_str(value: &str) -> AcquisitionType {
    match value {
        "project" => AcquisitionType::Project,
        "adjustment" => AcquisitionType::Adjustment,
        _ => AcquisitionType::Restock,
    }
}

/// Records a stock movement typed in by a user. Withdrawals may not take more than is on hand.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn create_stock_entry(conn: &Connection, entry: NewStockEntry) -> Result<StockEntry> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Inventory])?;
        entry.validate()?;
        if entry.quantity < 0.0 {
            let on_hand = current_stock_for_product(conn, entry.product_id)?;
            if on_hand + entry.quantity < 0.0 {
                bail!(
                    "Only {} on hand, so {} cannot be withdrawn.",
                    format_quantity(on_hand),
                    format_quantity(-entry.quantity)
                );
            }
        }
        insert(conn, &entry)
    })
}

/// Moves stock for a quotation: negative `quantity` takes it out for the project, positive puts
/// it back. Unlike [`create_stock_entry`] this may leave stock negative, because an accepted job
/// is a commitment that a restock has to cover.
pub(crate) fn record_project_movement(
    conn: &Connection,
    product_id: i64,
    quantity: f64,
    project_id: i64,
    note: String,
) -> Result<StockEntry> {
    insert(
        conn,
        &NewStockEntry {
            product_id,
            quantity,
            unit_cost_usd: 0.0,
            supplier: None,
            acquired_at: chrono::Utc::now().to_rfc3339(),
            acquisition_type: AcquisitionType::Project,
            project_id: Some(project_id),
            invoice_ref: None,
            notes: Some(note),
        },
    )
}

/// Puts the units bought with a new price into stock. The price book grant covers it, since
/// recording the purchase is part of recording its price.
pub(crate) fn record_purchase(
    conn: &Connection,
    product_id: i64,
    quantity: f64,
    unit_cost_usd: f64,
) -> Result<StockEntry> {
    insert(
        conn,
        &NewStockEntry {
            product_id,
            quantity,
            unit_cost_usd,
            supplier: None,
            acquired_at: chrono::Utc::now().to_rfc3339(),
            acquisition_type: AcquisitionType::Restock,
            project_id: None,
            invoice_ref: None,
            notes: Some("Recorded with a new price.".into()),
        },
    )
}

/// The stock a new product is entered with. Creating the product already checked the grant.
pub(crate) fn record_initial(
    conn: &Connection,
    product_id: i64,
    quantity: f64,
) -> Result<StockEntry> {
    insert(
        conn,
        &NewStockEntry {
            product_id,
            quantity,
            unit_cost_usd: 0.0,
            supplier: None,
            acquired_at: chrono::Utc::now().to_rfc3339(),
            acquisition_type: AcquisitionType::Restock,
            project_id: None,
            invoice_ref: None,
            notes: Some("Initial stock.".into()),
        },
    )
}

fn insert(conn: &Connection, entry: &NewStockEntry) -> Result<StockEntry> {
    conn.execute(
        "INSERT INTO stock_entries \
         (product_id, quantity, unit_cost_usd, supplier, acquired_at, acquisition_type, \
          project_id, invoice_ref, notes) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            entry.product_id,
            entry.quantity,
            entry.unit_cost_usd,
            entry.supplier,
            entry.acquired_at,
            acquisition_type_to_str(&entry.acquisition_type),
            entry.project_id,
            entry.invoice_ref,
            entry.notes,
        ],
    )?;
    let id = conn.last_insert_rowid();
    let created = get_stock_entry(conn, id)?;
    log_audit(
        conn,
        "stock_entries",
        id,
        "create",
        Option::<&StockEntry>::None,
        Some(&created),
    )?;
    Ok(created)
}

fn format_quantity(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{value:.0}")
    } else {
        format!("{value:.2}")
    }
}

/// A lookup list: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read or written.
pub fn list_stock_entries_for_product(
    conn: &Connection,
    product_id: i64,
) -> Result<Vec<StockEntry>> {
    session::require(conn, &[])?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {STOCK_COLUMNS} FROM stock_entries WHERE product_id = ?1 \
         ORDER BY acquired_at DESC, id DESC"
    ))?;
    let entries = stmt
        .query_map([product_id], stock_entry_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(entries)
}

/// A lookup value: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read.
pub fn current_stock_for_product(conn: &Connection, product_id: i64) -> Result<f64> {
    session::require(conn, &[])?;
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(quantity), 0) FROM stock_entries WHERE product_id = ?1",
        [product_id],
        |row| row.get(0),
    )?)
}

/// Stock on hand for every product that has any movement, keyed by product id.
/// A lookup list: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read or written.
pub fn stock_on_hand(conn: &Connection) -> Result<HashMap<i64, f64>> {
    session::require(conn, &[])?;
    let mut stmt =
        conn.prepare("SELECT product_id, SUM(quantity) FROM stock_entries GROUP BY product_id")?;
    let totals = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<HashMap<_, _>, _>>()?;
    Ok(totals)
}

/// A lookup record: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, `id` does not exist, or the database cannot be read.
pub fn get_stock_entry(conn: &Connection, id: i64) -> Result<StockEntry> {
    session::require(conn, &[])?;
    Ok(conn.query_row(
        &format!("SELECT {STOCK_COLUMNS} FROM stock_entries WHERE id = ?1"),
        [id],
        stock_entry_from_row,
    )?)
}

fn stock_entry_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StockEntry> {
    Ok(StockEntry {
        id: row.get(0)?,
        product_id: row.get(1)?,
        quantity: row.get(2)?,
        unit_cost_usd: row.get(3)?,
        supplier: row.get(4)?,
        acquired_at: row.get(5)?,
        acquisition_type: acquisition_type_from_str(&row.get::<_, String>(6)?),
        project_id: row.get(7)?,
        invoice_ref: row.get(8)?,
        notes: row.get(9)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{product, signed_in_conn};

    fn movement(product_id: i64, quantity: f64) -> NewStockEntry {
        NewStockEntry {
            product_id,
            quantity,
            unit_cost_usd: 10.0,
            supplier: None,
            acquired_at: "2026-01-01T00:00:00Z".into(),
            acquisition_type: if quantity > 0.0 {
                AcquisitionType::Restock
            } else {
                AcquisitionType::Adjustment
            },
            project_id: None,
            invoice_ref: None,
            notes: None,
        }
    }

    #[test]
    fn withdrawals_cannot_exceed_stock_on_hand() {
        let conn = signed_in_conn();
        let id = product(&conn, "CAM-1").id;
        create_stock_entry(&conn, movement(id, 5.0)).unwrap();
        create_stock_entry(&conn, movement(id, -3.0)).unwrap();

        let err = create_stock_entry(&conn, movement(id, -3.0)).unwrap_err();
        assert!(err.to_string().contains("Only 2 on hand"), "{err}");
        assert_eq!(current_stock_for_product(&conn, id).unwrap(), 2.0);
        assert_eq!(stock_on_hand(&conn).unwrap().get(&id), Some(&2.0));
    }

    #[test]
    fn zero_quantity_is_refused() {
        let conn = signed_in_conn();
        let id = product(&conn, "CAM-1").id;
        assert!(create_stock_entry(&conn, movement(id, 0.0)).is_err());
    }

    #[test]
    fn signed_out_stock_lookups_are_refused() {
        let conn = signed_in_conn();
        let id = product(&conn, "CAM-1").id;
        let entry = create_stock_entry(&conn, movement(id, 3.0)).unwrap();
        crate::sign_out(&conn).unwrap();
        assert!(current_stock_for_product(&conn, id).is_err());
        assert!(get_stock_entry(&conn, entry.id).is_err());
    }
}
