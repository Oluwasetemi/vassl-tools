use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::{AcquisitionType, NewStockEntry, Permission, StockEntry};

use crate::{audit::log_audit, session, write};

fn acquisition_type_to_str(value: &AcquisitionType) -> &'static str {
    match value {
        AcquisitionType::Project => "project",
        AcquisitionType::Restock => "restock",
        AcquisitionType::Adjustment => "adjustment",
    }
}

fn acquisition_type_from_str(value: String) -> AcquisitionType {
    match value.as_str() {
        "project" => AcquisitionType::Project,
        "adjustment" => AcquisitionType::Adjustment,
        _ => AcquisitionType::Restock,
    }
}

pub fn create_stock_entry(conn: &Connection, entry: NewStockEntry) -> Result<StockEntry> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Inventory])?;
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
    })
}

pub fn list_stock_entries_for_product(
    conn: &Connection,
    product_id: i64,
) -> Result<Vec<StockEntry>> {
    let mut stmt = conn.prepare(
        "SELECT id, product_id, quantity, unit_cost_usd, supplier, acquired_at, acquisition_type, \
         project_id, invoice_ref, notes FROM stock_entries WHERE product_id = ?1 \
         ORDER BY acquired_at DESC, id DESC",
    )?;

    let entries = stmt
        .query_map([product_id], |row| {
            Ok(StockEntry {
                id: row.get(0)?,
                product_id: row.get(1)?,
                quantity: row.get(2)?,
                unit_cost_usd: row.get(3)?,
                supplier: row.get(4)?,
                acquired_at: row.get(5)?,
                acquisition_type: acquisition_type_from_str(row.get(6)?),
                project_id: row.get(7)?,
                invoice_ref: row.get(8)?,
                notes: row.get(9)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(entries)
}

pub fn current_stock_for_product(conn: &Connection, product_id: i64) -> Result<f64> {
    Ok(conn.query_row(
        "SELECT COALESCE(SUM(quantity), 0) FROM stock_entries WHERE product_id = ?1",
        [product_id],
        |row| row.get(0),
    )?)
}

pub fn get_stock_entry(conn: &Connection, id: i64) -> Result<StockEntry> {
    Ok(conn.query_row(
        "SELECT id, product_id, quantity, unit_cost_usd, supplier, acquired_at, acquisition_type, \
         project_id, invoice_ref, notes FROM stock_entries WHERE id = ?1",
        [id],
        |row| {
            Ok(StockEntry {
                id: row.get(0)?,
                product_id: row.get(1)?,
                quantity: row.get(2)?,
                unit_cost_usd: row.get(3)?,
                supplier: row.get(4)?,
                acquired_at: row.get(5)?,
                acquisition_type: acquisition_type_from_str(row.get(6)?),
                project_id: row.get(7)?,
                invoice_ref: row.get(8)?,
                notes: row.get(9)?,
            })
        },
    )?)
}
