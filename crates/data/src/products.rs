use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::{NewProduct, Product};

use crate::audit::log_audit;

pub fn list_products(conn: &Connection) -> Result<Vec<Product>> {
    let mut stmt = conn.prepare(
        "SELECT id, sku, name, category, unit, min_stock_level, description, notes, \
         preferred_supplier_id, created_at, model_number, part_number, duty_percent, \
         end_of_life, replacement FROM products ORDER BY name COLLATE NOCASE",
    )?;

    let products = stmt
        .query_map([], |row| {
            Ok(Product {
                id: row.get(0)?,
                sku: row.get(1)?,
                name: row.get(2)?,
                category: row.get(3)?,
                unit: row.get(4)?,
                min_stock_level: row.get(5)?,
                description: row.get(6)?,
                notes: row.get(7)?,
                preferred_supplier_id: row.get(8)?,
                created_at: row.get(9)?,
                model_number: row.get(10)?,
                part_number: row.get(11)?,
                duty_percent: row.get(12)?,
                end_of_life: row.get::<_, i64>(13)? != 0,
                replacement: row.get(14)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(products)
}

pub fn create_product(conn: &Connection, product: NewProduct) -> Result<Product> {
    let created_at = chrono::Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO products \
         (sku, name, category, unit, min_stock_level, description, notes, preferred_supplier_id, \
          created_at, model_number, part_number, duty_percent, end_of_life, replacement) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            product.sku,
            product.name,
            product.category,
            product.unit,
            product.min_stock_level,
            product.description,
            product.notes,
            product.preferred_supplier_id,
            created_at,
            product.model_number,
            product.part_number,
            product.duty_percent,
            if product.end_of_life { 1 } else { 0 },
            product.replacement,
        ],
    )?;

    let id = conn.last_insert_rowid();
    let created = get_product(conn, id)?;
    log_audit(
        conn,
        "products",
        id,
        "create",
        Option::<&Product>::None,
        Some(&created),
    )?;
    Ok(created)
}

pub fn update_product(conn: &Connection, id: i64, product: NewProduct) -> Result<Product> {
    let old = get_product(conn, id)?;
    conn.execute(
        "UPDATE products SET sku = ?1, name = ?2, category = ?3, unit = ?4, \
         min_stock_level = ?5, description = ?6, notes = ?7, preferred_supplier_id = ?8, \
         model_number = ?9, part_number = ?10, duty_percent = ?11, end_of_life = ?12, \
         replacement = ?13 WHERE id = ?14",
        params![
            product.sku,
            product.name,
            product.category,
            product.unit,
            product.min_stock_level,
            product.description,
            product.notes,
            product.preferred_supplier_id,
            product.model_number,
            product.part_number,
            product.duty_percent,
            if product.end_of_life { 1 } else { 0 },
            product.replacement,
            id,
        ],
    )?;
    let updated = get_product(conn, id)?;
    log_audit(conn, "products", id, "update", Some(&old), Some(&updated))?;
    Ok(updated)
}

pub fn delete_product(conn: &Connection, id: i64) -> Result<()> {
    let old = get_product(conn, id)?;
    conn.execute("DELETE FROM products WHERE id = ?1", [id])?;
    log_audit(
        conn,
        "products",
        id,
        "delete",
        Some(&old),
        Option::<&Product>::None,
    )?;
    Ok(())
}

pub fn get_product(conn: &Connection, id: i64) -> Result<Product> {
    Ok(conn.query_row(
        "SELECT id, sku, name, category, unit, min_stock_level, description, notes, \
         preferred_supplier_id, created_at, model_number, part_number, duty_percent, \
         end_of_life, replacement FROM products WHERE id = ?1",
        [id],
        |row| {
            Ok(Product {
                id: row.get(0)?,
                sku: row.get(1)?,
                name: row.get(2)?,
                category: row.get(3)?,
                unit: row.get(4)?,
                min_stock_level: row.get(5)?,
                description: row.get(6)?,
                notes: row.get(7)?,
                preferred_supplier_id: row.get(8)?,
                created_at: row.get(9)?,
                model_number: row.get(10)?,
                part_number: row.get(11)?,
                duty_percent: row.get(12)?,
                end_of_life: row.get::<_, i64>(13)? != 0,
                replacement: row.get(14)?,
            })
        },
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{latest_audit, migrate};

    #[test]
    fn product_create_roundtrip_logs_audit() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();

        let product = create_product(
            &conn,
            NewProduct {
                sku: "CAM-001".into(),
                name: "IP Camera".into(),
                category: Some("Security".into()),
                unit: "pcs".into(),
                min_stock_level: 2.0,
                description: Some("Outdoor camera".into()),
                notes: None,
                preferred_supplier_id: None,
                model_number: None,
                part_number: None,
                duty_percent: 0.0,
                end_of_life: false,
                replacement: None,
            },
        )
        .unwrap();

        assert_eq!(product.sku, "CAM-001");
        assert_eq!(list_products(&conn).unwrap().len(), 1);

        let updated = update_product(
            &conn,
            product.id,
            NewProduct {
                sku: "CAM-002".into(),
                name: "IP Camera Pro".into(),
                category: Some("Security".into()),
                unit: "pcs".into(),
                min_stock_level: 3.0,
                description: None,
                notes: None,
                preferred_supplier_id: None,
                model_number: None,
                part_number: None,
                duty_percent: 0.0,
                end_of_life: false,
                replacement: None,
            },
        )
        .unwrap();
        assert_eq!(updated.sku, "CAM-002");

        delete_product(&conn, updated.id).unwrap();
        assert!(list_products(&conn).unwrap().is_empty());
        assert_eq!(latest_audit(&conn).unwrap().unwrap().action, "delete");
    }
}
