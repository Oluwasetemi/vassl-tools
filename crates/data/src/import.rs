//! Applies spreadsheet rows to the catalogue: products, their suppliers and their prices.

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use rusqlite::Connection;
use vassl_tools_core::{
    derive_sku, ImportRow, ImportSummary, NewPriceEntry, NewProduct, NewSupplier, Permission,
    Product,
};

use crate::{
    create_price_entry, create_product, create_supplier, list_products, list_suppliers, session,
    update_product, write,
};

/// Imports `rows` in one transaction. A row that fails is rolled back on its own and reported in
/// [`ImportSummary::errors`]; the rest are kept. Requires inventory and price book access.
///
/// A row updates an existing product with the same SKU, else the same part number, else the same
/// name; otherwise it creates one. Suppliers are matched by name, ignoring case, and created when
/// missing. Each row with a cost adds a price entry dated today.
pub fn import_rows(conn: &Connection, rows: &[ImportRow]) -> Result<ImportSummary> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Inventory, Permission::Pricebook])?;
        let mut importer = Importer::new(conn)?;
        for row in rows {
            conn.execute_batch("SAVEPOINT import_row")?;
            match importer.apply(row) {
                Ok(()) => conn.execute_batch("RELEASE import_row")?,
                Err(err) => {
                    conn.execute_batch("ROLLBACK TO import_row; RELEASE import_row")?;
                    importer.forget_unsaved();
                    importer
                        .summary
                        .errors
                        .push(format!("{}: {err:#}", row.source));
                }
            }
        }
        Ok(importer.summary)
    })
}

struct Importer<'c> {
    conn: &'c Connection,
    today: String,
    products: Vec<Product>,
    skus: HashSet<String>,
    suppliers: HashMap<String, i64>,
    /// What the current row added, so a rolled-back row can be forgotten again.
    pending_product: Option<usize>,
    pending_supplier: Option<String>,
    pending_counts: ImportSummary,
    summary: ImportSummary,
}

impl<'c> Importer<'c> {
    fn new(conn: &'c Connection) -> Result<Self> {
        let products = list_products(conn)?;
        let skus = products.iter().map(|product| product.sku.clone()).collect();
        let suppliers = list_suppliers(conn)?
            .into_iter()
            .map(|supplier| (supplier.name.to_lowercase(), supplier.id))
            .collect();
        Ok(Self {
            conn,
            today: chrono::Local::now().date_naive().to_string(),
            products,
            skus,
            suppliers,
            pending_product: None,
            pending_supplier: None,
            pending_counts: ImportSummary::default(),
            summary: ImportSummary::default(),
        })
    }

    fn apply(&mut self, row: &ImportRow) -> Result<()> {
        self.pending_product = None;
        self.pending_supplier = None;
        self.pending_counts = ImportSummary::default();

        let supplier_id = row
            .supplier
            .as_deref()
            .map(|name| self.supplier(name))
            .transpose()?;
        let product_id = self.product(row, supplier_id)?;
        if let Some(cost) = row.cost {
            create_price_entry(
                self.conn,
                NewPriceEntry {
                    product_id,
                    quantity: 1.0,
                    cost_price_usd: cost,
                    markup_percent: row.markup_percent,
                    effective_date: self.today.clone(),
                    notes: Some(format!("Imported from {}", row.source)),
                    currency: row.currency.clone(),
                },
            )?;
            self.pending_counts.price_entries += 1;
        }

        let counts = std::mem::take(&mut self.pending_counts);
        self.summary.products_created += counts.products_created;
        self.summary.products_updated += counts.products_updated;
        self.summary.suppliers_created += counts.suppliers_created;
        self.summary.price_entries += counts.price_entries;
        Ok(())
    }

    /// Drops what the failed row added to the in-memory lookups.
    fn forget_unsaved(&mut self) {
        if let Some(index) = self.pending_product.take() {
            let product = self.products.remove(index);
            self.skus.remove(&product.sku);
        }
        if let Some(name) = self.pending_supplier.take() {
            self.suppliers.remove(&name);
        }
    }

    fn supplier(&mut self, name: &str) -> Result<i64> {
        let key = name.to_lowercase();
        if let Some(id) = self.suppliers.get(&key) {
            return Ok(*id);
        }
        let created = create_supplier(
            self.conn,
            NewSupplier {
                name: name.to_owned(),
                contact_person: None,
                email: None,
                phone: None,
                address: None,
                notes: Some("Added by spreadsheet import.".into()),
            },
        )?;
        self.suppliers.insert(key.clone(), created.id);
        self.pending_supplier = Some(key);
        self.pending_counts.suppliers_created += 1;
        Ok(created.id)
    }

    fn find(&self, row: &ImportRow) -> Option<usize> {
        let same = |left: &str, right: &str| left.trim().eq_ignore_ascii_case(right.trim());
        row.sku
            .as_deref()
            .and_then(|sku| self.products.iter().position(|p| same(&p.sku, sku)))
            .or_else(|| {
                row.part_number.as_deref().and_then(|part| {
                    self.products
                        .iter()
                        .position(|p| p.part_number.as_deref().is_some_and(|p| same(p, part)))
                })
            })
            .or_else(|| self.products.iter().position(|p| same(&p.name, &row.name)))
    }

    fn product(&mut self, row: &ImportRow, supplier_id: Option<i64>) -> Result<i64> {
        if let Some(index) = self.find(row) {
            let existing = &self.products[index];
            let wanted = NewProduct {
                sku: existing.sku.clone(),
                name: row.name.clone(),
                category: row.category.clone().or_else(|| existing.category.clone()),
                unit: row.unit.clone(),
                min_stock_level: existing.min_stock_level,
                description: existing.description.clone(),
                notes: existing.notes.clone(),
                preferred_supplier_id: supplier_id.or(existing.preferred_supplier_id),
                model_number: row
                    .model_number
                    .clone()
                    .or_else(|| existing.model_number.clone()),
                part_number: row
                    .part_number
                    .clone()
                    .or_else(|| existing.part_number.clone()),
                duty_percent: row.duty_percent,
                end_of_life: existing.end_of_life,
                replacement: existing.replacement.clone(),
            };
            let id = existing.id;
            if wanted != NewProduct::from(existing) {
                self.products[index] = update_product(self.conn, id, wanted)?;
                self.pending_counts.products_updated += 1;
            }
            return Ok(id);
        }

        let sku = self.unique_sku(row);
        let created = create_product(
            self.conn,
            NewProduct {
                sku: sku.clone(),
                name: row.name.clone(),
                category: row.category.clone(),
                unit: row.unit.clone(),
                min_stock_level: 0.0,
                description: None,
                notes: None,
                preferred_supplier_id: supplier_id,
                model_number: row.model_number.clone(),
                part_number: row.part_number.clone(),
                duty_percent: row.duty_percent,
                end_of_life: false,
                replacement: None,
            },
        )?;
        let id = created.id;
        self.skus.insert(sku);
        self.products.push(created);
        self.pending_product = Some(self.products.len() - 1);
        self.pending_counts.products_created += 1;
        Ok(id)
    }

    /// The row's SKU, or one derived from its part, model or name, made unique with `-2`, `-3`…
    fn unique_sku(&self, row: &ImportRow) -> String {
        let base = row.sku.clone().unwrap_or_else(|| {
            derive_sku(
                &row.name,
                "",
                row.model_number.as_deref().unwrap_or_default(),
                row.part_number.as_deref().unwrap_or_default(),
            )
        });
        if !self.skus.contains(&base) {
            return base;
        }
        (2..)
            .map(|n| format!("{base}-{n}"))
            .find(|sku| !self.skus.contains(sku))
            .unwrap_or(base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{list_price_entries, test_support::signed_in_conn};

    fn row(name: &str) -> ImportRow {
        ImportRow {
            source: format!("Sheet!{name}"),
            sku: None,
            name: name.into(),
            category: Some("Cameras".into()),
            model_number: None,
            part_number: None,
            duty_percent: 20.0,
            markup_percent: 30.0,
            cost: Some(100.0),
            currency: "USD".into(),
            supplier: Some("Acme".into()),
            unit: "pcs".into(),
        }
    }

    #[test]
    fn creates_products_suppliers_and_prices_once() {
        let conn = signed_in_conn();
        let rows = [row("Dome camera"), row("Bullet camera")];
        let first = import_rows(&conn, &rows).unwrap();
        assert_eq!(first.products_created, 2);
        assert_eq!(first.suppliers_created, 1);
        assert_eq!(first.price_entries, 2);
        assert!(first.errors.is_empty());

        // The same sheet again matches by name: no new products, nothing to update, new prices.
        let again = import_rows(&conn, &rows).unwrap();
        assert_eq!(again.products_created, 0);
        assert_eq!(again.products_updated, 0);
        assert_eq!(again.suppliers_created, 0);
        assert_eq!(list_products(&conn).unwrap().len(), 2);
        assert_eq!(list_price_entries(&conn).unwrap().len(), 4);
    }

    #[test]
    fn changed_rows_update_the_matching_product() {
        let conn = signed_in_conn();
        import_rows(&conn, &[row("Dome camera")]).unwrap();
        let mut changed = row("Dome camera");
        changed.duty_percent = 25.0;
        changed.cost = None;
        let summary = import_rows(&conn, &[changed]).unwrap();
        assert_eq!(summary.products_updated, 1);
        assert_eq!(list_products(&conn).unwrap()[0].duty_percent, 25.0);
    }

    #[test]
    fn a_bad_row_is_skipped_and_the_rest_kept() {
        let conn = signed_in_conn();
        let mut bad = row("Broken");
        bad.markup_percent = 0.0; // Rejected by the price book.
        let summary = import_rows(&conn, &[bad, row("Good")]).unwrap();
        assert_eq!(summary.errors.len(), 1);
        assert!(summary.errors[0].starts_with("Sheet!Broken"));
        let names: Vec<_> = list_products(&conn)
            .unwrap()
            .into_iter()
            .map(|product| product.name)
            .collect();
        assert_eq!(names, ["Good"]);
        assert_eq!(summary.products_created, 1);
        assert_eq!(summary.suppliers_created, 1);
    }

    #[test]
    fn derived_skus_do_not_collide() {
        let conn = signed_in_conn();
        let mut one = row("Camera dome white");
        one.cost = None;
        let mut two = row("Camera dome white extra");
        two.cost = None;
        import_rows(&conn, &[one, two]).unwrap();
        let mut skus: Vec<_> = list_products(&conn)
            .unwrap()
            .into_iter()
            .map(|product| product.sku)
            .collect();
        skus.sort();
        assert_eq!(skus, ["CAME-DOME-WHIT", "CAME-DOME-WHIT-2"]);
    }
}
