use anyhow::bail;
use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{NewProduct, Permission, Product};

use crate::{audit::log_audit, session, unique_violation, write};

/// A lookup list: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read or written.
pub fn list_products(conn: &Connection) -> Result<Vec<Product>> {
    session::require(conn, &[])?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {PRODUCT_COLUMNS} FROM products ORDER BY name COLLATE NOCASE"
    ))?;

    let products = stmt
        .query_map([], product_from_row)?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(products)
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn create_product(conn: &Connection, product: NewProduct) -> Result<Product> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Inventory])?;
        product.validate()?;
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
                product.end_of_life,
                product.replacement,
            ],
        )
        .map_err(unique_violation(format!(
            "The SKU \"{}\" is already used by another product.",
            product.sku
        )))?;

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
    })
}

/// Creates a product and records `initial_stock` units already on hand, or neither.
///
/// # Errors
///
/// Fails as [`create_product`] does, or when the quantity is negative or not finite.
pub fn create_product_with_stock(
    conn: &Connection,
    product: NewProduct,
    initial_stock: f64,
) -> Result<Product> {
    if !initial_stock.is_finite() || initial_stock < 0.0 {
        bail!("Initial stock must be 0 or more.");
    }
    write(conn, |conn| {
        let created = create_product(conn, product)?;
        if initial_stock > 0.0 {
            crate::stock_entries::record_initial(conn, created.id, initial_stock)?;
        }
        Ok(created)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn update_product(conn: &Connection, id: i64, product: NewProduct) -> Result<Product> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Inventory])?;
        product.validate()?;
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
                product.end_of_life,
                product.replacement,
                id,
            ],
        )
        .map_err(unique_violation(format!(
            "The SKU \"{}\" is already used by another product.",
            product.sku
        )))?;
        let updated = get_product(conn, id)?;
        log_audit(conn, "products", id, "update", Some(&old), Some(&updated))?;
        Ok(updated)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn delete_product(conn: &Connection, id: i64) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Inventory, Permission::Delete])?;
        let old = get_product(conn, id)?;
        // Matches the old app: a product's stock and price history go with it. Quotation lines
        // keep their description and price but lose the link to the deleted product. Each of
        // those rows is recorded in the audit log first, so the history can still be read.
        for price in crate::list_price_entries_for_product(conn, id)? {
            log_audit(
                conn,
                "price_book_entries",
                price.id,
                "delete",
                Some(&price),
                None,
            )?;
        }
        for movement in crate::list_stock_entries_for_product(conn, id)? {
            log_audit(
                conn,
                "stock_entries",
                movement.id,
                "delete",
                Some(&movement),
                None,
            )?;
        }
        for item in crate::quotations::items_for_product(conn, id)? {
            let unlinked = vassl_tools_core::QuotationItem {
                product_id: None,
                ..item.clone()
            };
            log_audit(
                conn,
                "quotation_items",
                item.id,
                "update",
                Some(&item),
                Some(&unlinked),
            )?;
        }
        conn.execute("DELETE FROM price_book_entries WHERE product_id = ?1", [id])?;
        conn.execute("DELETE FROM stock_entries WHERE product_id = ?1", [id])?;
        conn.execute(
            "UPDATE quotation_items SET product_id = NULL WHERE product_id = ?1",
            [id],
        )?;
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
    })
}

/// A lookup record: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, `id` does not exist, or the database cannot be read.
pub fn get_product(conn: &Connection, id: i64) -> Result<Product> {
    session::require(conn, &[])?;
    Ok(conn.query_row(
        &format!("SELECT {PRODUCT_COLUMNS} FROM products WHERE id = ?1"),
        [id],
        product_from_row,
    )?)
}

const PRODUCT_COLUMNS: &str =
    "id, sku, name, category, unit, min_stock_level, description, notes, \
     preferred_supplier_id, created_at, model_number, part_number, duty_percent, end_of_life, \
     replacement";

fn product_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Product> {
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
        end_of_life: row.get(13)?,
        replacement: row.get(14)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{latest_audit, test_support::signed_in_conn};

    #[test]
    fn product_create_roundtrip_logs_audit() {
        let conn = signed_in_conn();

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

    fn camera(sku: &str) -> NewProduct {
        NewProduct {
            sku: sku.into(),
            name: "IP Camera".into(),
            category: None,
            unit: "pcs".into(),
            min_stock_level: 0.0,
            description: None,
            notes: None,
            preferred_supplier_id: None,
            model_number: None,
            part_number: None,
            duty_percent: 0.0,
            end_of_life: false,
            replacement: None,
        }
    }

    #[test]
    fn deleting_a_product_with_history_removes_its_history() {
        use crate::{create_price_entry, create_stock_entry, current_stock_for_product};
        use vassl_tools_core::{AcquisitionType, NewPriceEntry, NewStockEntry};

        let conn = signed_in_conn();
        let product = create_product(&conn, camera("CAM-1")).unwrap();
        create_stock_entry(
            &conn,
            NewStockEntry {
                product_id: product.id,
                quantity: 5.0,
                unit_cost_usd: 10.0,
                supplier: None,
                acquired_at: "2026-01-01".into(),
                acquisition_type: AcquisitionType::Restock,
                project_id: None,
                invoice_ref: None,
                notes: None,
            },
        )
        .unwrap();
        create_price_entry(
            &conn,
            NewPriceEntry {
                product_id: product.id,
                quantity: 1.0,
                cost_price_usd: 10.0,
                markup_percent: 30.0,
                effective_date: "2026-01-01".into(),
                notes: None,
                currency: "USD".into(),
            },
        )
        .unwrap();

        delete_product(&conn, product.id).unwrap();

        assert!(get_product(&conn, product.id).is_err());
        assert_eq!(current_stock_for_product(&conn, product.id).unwrap(), 0.0);
        let prices: i64 = conn
            .query_row("SELECT COUNT(*) FROM price_book_entries", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(prices, 0);
    }

    #[test]
    fn deleting_requires_the_delete_permission() {
        use crate::{create_user, sign_in, NewUser};
        use vassl_tools_core::Permissions;

        let conn = signed_in_conn();
        let product = create_product(&conn, camera("CAM-1")).unwrap();
        create_user(
            &conn,
            &NewUser {
                username: "clerk".into(),
                password: "secret123".into(),
                is_admin: false,
                permissions: Permissions {
                    inventory: true,
                    ..Permissions::default()
                },
            },
        )
        .unwrap();
        sign_in(&conn, "clerk", "secret123").unwrap().unwrap();
        crate::change_own_password(&conn, "secret123", "clerkpass1").unwrap();

        let err = delete_product(&conn, product.id).unwrap_err();
        assert!(err.to_string().contains("delete"), "{err}");
        assert!(get_product(&conn, product.id).is_ok());
        // The clerk can still edit inventory.
        update_product(&conn, product.id, camera("CAM-2")).unwrap();

        crate::sign_out(&conn).unwrap();
        assert!(get_product(&conn, product.id).is_err());
    }
}
