use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{NewSupplier, Permission, Supplier};

use crate::{audit::log_audit, session, write};

/// A lookup list: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read or written.
pub fn list_suppliers(conn: &Connection) -> Result<Vec<Supplier>> {
    session::require(conn, &[])?;
    let mut stmt = conn.prepare(
        "SELECT id, name, contact_person, email, phone, address, notes, created_at \
         FROM suppliers ORDER BY name COLLATE NOCASE",
    )?;

    let suppliers = stmt
        .query_map([], |row| {
            Ok(Supplier {
                id: row.get(0)?,
                name: row.get(1)?,
                contact_person: row.get(2)?,
                email: row.get(3)?,
                phone: row.get(4)?,
                address: row.get(5)?,
                notes: row.get(6)?,
                created_at: row.get(7)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(suppliers)
}

/// # Errors
///
/// Fails when nobody is signed in, the input is refused (the message says why), or the database
/// cannot be read or written.
pub fn create_supplier(conn: &Connection, supplier: NewSupplier) -> Result<Supplier> {
    write(conn, |conn| {
        session::require(conn, &[])?;
        supplier.validate()?;
        let created_at = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO suppliers (name, contact_person, email, phone, address, notes, created_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                supplier.name,
                supplier.contact_person,
                supplier.email,
                supplier.phone,
                supplier.address,
                supplier.notes,
                created_at,
            ],
        )?;

        let id = conn.last_insert_rowid();
        let created = get_supplier(conn, id)?;
        log_audit(
            conn,
            "suppliers",
            id,
            "create",
            Option::<&Supplier>::None,
            Some(&created),
        )?;
        Ok(created)
    })
}

/// # Errors
///
/// Fails when nobody is signed in, the input is refused (the message says why), or the database
/// cannot be read or written.
pub fn update_supplier(conn: &Connection, id: i64, supplier: NewSupplier) -> Result<Supplier> {
    write(conn, |conn| {
        session::require(conn, &[])?;
        supplier.validate()?;
        let old = get_supplier(conn, id)?;
        conn.execute(
            "UPDATE suppliers SET name = ?1, contact_person = ?2, email = ?3, phone = ?4, \
             address = ?5, notes = ?6 WHERE id = ?7",
            params![
                supplier.name,
                supplier.contact_person,
                supplier.email,
                supplier.phone,
                supplier.address,
                supplier.notes,
                id,
            ],
        )?;

        let updated = get_supplier(conn, id)?;
        log_audit(conn, "suppliers", id, "update", Some(&old), Some(&updated))?;
        Ok(updated)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn delete_supplier(conn: &Connection, id: i64) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Delete])?;
        let old = get_supplier(conn, id)?;
        // Products keep existing without a preferred supplier rather than blocking the delete.
        conn.execute(
            "UPDATE products SET preferred_supplier_id = NULL WHERE preferred_supplier_id = ?1",
            [id],
        )?;
        conn.execute("DELETE FROM suppliers WHERE id = ?1", [id])?;
        log_audit(
            conn,
            "suppliers",
            id,
            "delete",
            Some(&old),
            Option::<&Supplier>::None,
        )?;
        Ok(())
    })
}

/// A lookup record: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, `id` does not exist, or the database cannot be read.
pub fn get_supplier(conn: &Connection, id: i64) -> Result<Supplier> {
    session::require(conn, &[])?;
    Ok(conn.query_row(
        "SELECT id, name, contact_person, email, phone, address, notes, created_at \
         FROM suppliers WHERE id = ?1",
        [id],
        |row| {
            Ok(Supplier {
                id: row.get(0)?,
                name: row.get(1)?,
                contact_person: row.get(2)?,
                email: row.get(3)?,
                phone: row.get(4)?,
                address: row.get(5)?,
                notes: row.get(6)?,
                created_at: row.get(7)?,
            })
        },
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::signed_in_conn;

    #[test]
    fn supplier_crud_roundtrip() {
        let conn = signed_in_conn();

        create_supplier(
            &conn,
            NewSupplier {
                name: "Acme".into(),
                contact_person: Some("Jane".into()),
                email: None,
                phone: None,
                address: None,
                notes: None,
            },
        )
        .unwrap();

        let suppliers = list_suppliers(&conn).unwrap();
        assert_eq!(suppliers.len(), 1);
        assert_eq!(suppliers[0].name, "Acme");
        assert_eq!(suppliers[0].contact_person.as_deref(), Some("Jane"));

        let updated = update_supplier(
            &conn,
            suppliers[0].id,
            NewSupplier {
                name: "Acme Security".into(),
                contact_person: Some("John".into()),
                email: Some("john@acme.example".into()),
                phone: None,
                address: None,
                notes: Some("Updated".into()),
            },
        )
        .unwrap();
        assert_eq!(updated.name, "Acme Security");
        assert_eq!(updated.contact_person.as_deref(), Some("John"));

        delete_supplier(&conn, updated.id).unwrap();
        assert!(list_suppliers(&conn).unwrap().is_empty());
    }

    #[test]
    fn deleting_a_preferred_supplier_unlinks_its_products() {
        use crate::{create_product, get_product};
        use vassl_tools_core::NewProduct;

        let conn = signed_in_conn();
        let supplier = create_supplier(
            &conn,
            NewSupplier {
                name: "Acme".into(),
                contact_person: None,
                email: None,
                phone: None,
                address: None,
                notes: None,
            },
        )
        .unwrap();
        let product = create_product(
            &conn,
            NewProduct {
                sku: "CAM-1".into(),
                name: "IP Camera".into(),
                category: None,
                unit: "pcs".into(),
                min_stock_level: 0.0,
                description: None,
                notes: None,
                preferred_supplier_id: Some(supplier.id),
                model_number: None,
                part_number: None,
                duty_percent: 0.0,
                end_of_life: false,
                replacement: None,
            },
        )
        .unwrap();

        delete_supplier(&conn, supplier.id).unwrap();
        assert_eq!(
            get_product(&conn, product.id)
                .unwrap()
                .preferred_supplier_id,
            None
        );

        let kept = create_supplier(
            &conn,
            NewSupplier {
                name: "Hikvision".into(),
                contact_person: None,
                email: None,
                phone: None,
                address: None,
                notes: None,
            },
        )
        .unwrap();
        crate::sign_out(&conn).unwrap();
        assert!(get_supplier(&conn, kept.id).is_err());
    }
}
