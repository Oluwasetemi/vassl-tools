use anyhow::Result;
use rusqlite::{params, Connection};
use vassl_tools_core::{NewSupplier, Supplier};

use crate::audit::log_audit;

pub fn list_suppliers(conn: &Connection) -> Result<Vec<Supplier>> {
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

pub fn create_supplier(conn: &Connection, supplier: NewSupplier) -> Result<Supplier> {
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
}

pub fn update_supplier(conn: &Connection, id: i64, supplier: NewSupplier) -> Result<Supplier> {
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
}

pub fn delete_supplier(conn: &Connection, id: i64) -> Result<()> {
    let old = get_supplier(conn, id)?;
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
}

pub fn get_supplier(conn: &Connection, id: i64) -> Result<Supplier> {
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

pub fn seed_demo_suppliers_if_empty(conn: &Connection) -> Result<()> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM suppliers", [], |row| row.get(0))?;
    if count > 0 {
        return Ok(());
    }

    for supplier in [
        NewSupplier {
            name: "Sony Electronics".into(),
            contact_person: Some("Procurement Desk".into()),
            email: Some("orders@sony.example".into()),
            phone: Some("+1 555 0100".into()),
            address: None,
            notes: Some("Primary camera supplier".into()),
        },
        NewSupplier {
            name: "Axis Distribution".into(),
            contact_person: Some("Regional Sales".into()),
            email: Some("sales@axis.example".into()),
            phone: Some("+1 555 0180".into()),
            address: None,
            notes: Some("Network hardware and NVRs".into()),
        },
        NewSupplier {
            name: "CablePro".into(),
            contact_person: None,
            email: Some("quotes@cablepro.example".into()),
            phone: None,
            address: None,
            notes: Some("Cabling and accessories".into()),
        },
    ] {
        create_supplier(conn, supplier)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate;

    #[test]
    fn supplier_crud_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();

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
}
