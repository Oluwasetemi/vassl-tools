//! Applies spreadsheet rows to the catalogue: products, their suppliers and their prices.

use std::collections::{HashMap, HashSet};

use anyhow::{bail, Result};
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
/// [`ImportSummary::errors`]; the rest are kept. Requires inventory, price book, and price edit
/// access because imports create/update products and add effective prices.
///
/// A row matches by SKU when present, else by part number when present, else by name scoped by
/// supplier. Conflicting explicit identifiers never fall back to name matching.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permissions required to import, or the database
/// cannot be read or written.
pub fn import_rows(conn: &Connection, rows: &[ImportRow]) -> Result<ImportSummary> {
    write(conn, |conn| {
        session::require(
            conn,
            &[
                Permission::Inventory,
                Permission::Pricebook,
                Permission::PriceEdit,
            ],
        )?;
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

enum MatchResult {
    Found(usize),
    Missing,
}

struct Importer<'c> {
    conn: &'c Connection,
    today: String,
    products: Vec<Product>,
    skus: HashSet<String>,
    suppliers: HashMap<String, i64>,
    /// What the current row added or mutated, so a rolled-back row can be reverted cleanly.
    pending_product: Option<usize>,
    pending_update: Option<(usize, Product)>,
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
            pending_update: None,
            pending_supplier: None,
            pending_counts: ImportSummary::default(),
            summary: ImportSummary::default(),
        })
    }

    fn apply(&mut self, row: &ImportRow) -> Result<()> {
        self.pending_product = None;
        self.pending_update = None;
        self.pending_supplier = None;
        self.pending_counts = ImportSummary::default();

        if !row.errors.is_empty() {
            bail!("{}", row.errors.join("; "));
        }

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

    /// Drops or reverts what the failed row changed in the in-memory lookups.
    fn forget_unsaved(&mut self) {
        if let Some(index) = self.pending_product.take() {
            let product = self.products.remove(index);
            self.skus.remove(&product.sku);
        }
        if let Some((index, previous)) = self.pending_update.take() {
            self.products[index] = previous;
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

    fn find(&self, row: &ImportRow, supplier_id: Option<i64>) -> Result<MatchResult> {
        let same = |left: &str, right: &str| left.trim().eq_ignore_ascii_case(right.trim());
        if let Some(sku) = row.sku.as_deref() {
            return Ok(self
                .products
                .iter()
                .position(|product| same(&product.sku, sku))
                .map_or(MatchResult::Missing, MatchResult::Found));
        }
        if let Some(part) = row.part_number.as_deref() {
            return Ok(self
                .products
                .iter()
                .position(|product| {
                    product
                        .part_number
                        .as_deref()
                        .is_some_and(|existing| same(existing, part))
                })
                .map_or(MatchResult::Missing, MatchResult::Found));
        }
        let matches: Vec<usize> = self
            .products
            .iter()
            .enumerate()
            .filter(|(_, product)| {
                same(&product.name, &row.name)
                    && match (supplier_id, product.preferred_supplier_id) {
                        (Some(incoming), Some(existing)) => incoming == existing,
                        _ => true,
                    }
            })
            .map(|(index, _)| index)
            .collect();
        match matches.as_slice() {
            [] => Ok(MatchResult::Missing),
            [index] => Ok(MatchResult::Found(*index)),
            _ => bail!(
                "Multiple products named \"{}\" match; add a SKU or part number.",
                row.name
            ),
        }
    }

    fn product(&mut self, row: &ImportRow, supplier_id: Option<i64>) -> Result<i64> {
        if let MatchResult::Found(index) = self.find(row, supplier_id)? {
            let existing = &self.products[index];
            let wanted = NewProduct {
                sku: existing.sku.clone(),
                name: row.name.clone(),
                category: row.category.clone().or_else(|| existing.category.clone()),
                unit: row.unit.clone().unwrap_or_else(|| existing.unit.clone()),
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
                duty_percent: row.duty_percent.unwrap_or(existing.duty_percent),
                end_of_life: existing.end_of_life,
                replacement: existing.replacement.clone(),
            };
            let id = existing.id;
            if wanted != NewProduct::from(existing) {
                self.pending_update = Some((index, existing.clone()));
                self.products[index] = update_product(self.conn, id, wanted)?;
                self.pending_counts.products_updated += 1;
            }
            return Ok(id);
        }

        let sku = self.unique_sku(row)?;
        let created = create_product(
            self.conn,
            NewProduct {
                sku: sku.clone(),
                name: row.name.clone(),
                category: row.category.clone().or_else(|| row.sheet_category.clone()),
                unit: row.unit.clone().unwrap_or_else(|| "pcs".into()),
                min_stock_level: 0.0,
                description: None,
                notes: None,
                preferred_supplier_id: supplier_id,
                model_number: row.model_number.clone(),
                part_number: row.part_number.clone(),
                duty_percent: row.duty_percent.unwrap_or(0.0),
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
    fn unique_sku(&self, row: &ImportRow) -> Result<String> {
        let base = row.sku.clone().unwrap_or_else(|| {
            derive_sku(
                &row.name,
                "",
                row.model_number.as_deref().unwrap_or_default(),
                row.part_number.as_deref().unwrap_or_default(),
            )
        });
        if !self.skus.contains(&base) {
            return Ok(base);
        }
        for n in 2u64..=u64::MAX {
            let candidate = format!("{base}-{n}");
            if !self.skus.contains(&candidate) {
                return Ok(candidate);
            }
        }
        bail!("Could not derive a unique SKU from {base}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{list_price_entries, sign_in, test_support::signed_in_conn, AccessError};
    use vassl_tools_core::Permissions;

    fn row(name: &str) -> ImportRow {
        ImportRow {
            source: format!("Sheet!{name}"),
            sku: None,
            name: name.into(),
            category: Some("Cameras".into()),
            sheet_category: Some("Sheet1".into()),
            model_number: None,
            part_number: None,
            duty_percent: Some(20.0),
            markup_percent: 30.0,
            cost: Some(100.0),
            currency: "USD".into(),
            supplier: Some("Acme".into()),
            unit: Some("pcs".into()),
            errors: Vec::new(),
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

        // The same sheet again matches by name + supplier: no new products, nothing to update.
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
        changed.duty_percent = Some(25.0);
        changed.cost = None;
        let summary = import_rows(&conn, &[changed]).unwrap();
        assert_eq!(summary.products_updated, 1);
        assert_eq!(list_products(&conn).unwrap()[0].duty_percent, 25.0);
    }

    #[test]
    fn reimporting_without_duty_unit_or_category_preserves_existing_values_and_pricing() {
        let conn = signed_in_conn();
        let mut initial = row("NVR Pro");
        initial.sku = Some("NVR-1".into());
        initial.category = Some("Recorders".into());
        initial.unit = Some("box".into());
        initial.duty_percent = Some(20.0);
        import_rows(&conn, &[initial]).unwrap();

        let reimport = ImportRow {
            source: "Sheet2!2".into(),
            sku: Some("NVR-1".into()),
            name: "NVR Pro".into(),
            category: None,
            sheet_category: Some("Sheet2".into()),
            model_number: None,
            part_number: None,
            duty_percent: None,
            markup_percent: 30.0,
            cost: Some(100.0),
            currency: "USD".into(),
            supplier: Some("Acme".into()),
            unit: None,
            errors: Vec::new(),
        };
        let summary = import_rows(&conn, &[reimport]).unwrap();
        assert_eq!(summary.products_updated, 0);
        assert_eq!(summary.price_entries, 1);
        let product = &list_products(&conn).unwrap()[0];
        assert_eq!(product.category.as_deref(), Some("Recorders"));
        assert_eq!(product.unit, "box");
        assert_eq!(product.duty_percent, 20.0);
        let latest = list_price_entries(&conn).unwrap();
        assert!((latest[0].duty_cost_usd - 20.0).abs() < 1e-6);
        assert!((latest[0].selling_price_usd - 156.0).abs() < 1e-6);
    }

    #[test]
    fn unmatched_sku_or_part_or_other_supplier_does_not_merge_by_name() {
        let conn = signed_in_conn();
        let mut first = row("Dome camera");
        first.sku = Some("SKU-A".into());
        first.supplier = Some("Acme".into());
        import_rows(&conn, &[first]).unwrap();

        let mut other_sku = row("Dome camera");
        other_sku.sku = Some("SKU-B".into());
        let mut other_supplier = row("Dome camera");
        other_supplier.supplier = Some("Hikvision".into());

        let summary = import_rows(&conn, &[other_sku, other_supplier]).unwrap();
        assert_eq!(summary.products_created, 2);
        assert_eq!(summary.products_updated, 0);
        assert_eq!(list_products(&conn).unwrap().len(), 3);
    }

    #[test]
    fn rolled_back_product_update_does_not_poison_in_memory_cache() {
        let conn = signed_in_conn();
        let mut first = row("Dome camera");
        first.sku = Some("SKU-1".into());
        first.duty_percent = Some(20.0);
        import_rows(&conn, &[first]).unwrap();

        // Updates duty to 50%, then fails in price_book because markup is 0.
        let mut failing_update = row("Dome camera");
        failing_update.sku = Some("SKU-1".into());
        failing_update.duty_percent = Some(50.0);
        failing_update.markup_percent = 0.0;

        // Follow-up row omits duty: must preserve DB duty 20%, not rolled-back 50%.
        let mut follow_up = row("Dome camera");
        follow_up.sku = Some("SKU-1".into());
        follow_up.duty_percent = None;
        follow_up.cost = Some(100.0);

        let summary = import_rows(&conn, &[failing_update, follow_up]).unwrap();
        assert_eq!(summary.errors.len(), 1);
        let product = &list_products(&conn).unwrap()[0];
        assert_eq!(product.duty_percent, 20.0);
        let entries = list_price_entries(&conn).unwrap();
        assert!((entries[0].duty_cost_usd - 20.0).abs() < 1e-6);
    }

    #[test]
    fn import_requires_price_edit_permission() {
        let conn = signed_in_conn();
        crate::create_user(
            &conn,
            &crate::NewUser {
                username: "clerk".into(),
                password: "password1".into(),
                is_admin: false,
                permissions: Permissions {
                    inventory: true,
                    pricebook: true,
                    price_edit: false,
                    ..Permissions::default()
                },
            },
        )
        .unwrap();
        let clerk = sign_in(&conn, "clerk", "password1").unwrap().unwrap();
        crate::change_own_password(&conn, "password1", "newpass1").unwrap();
        assert_eq!(clerk.username, "clerk");

        let err = import_rows(&conn, &[row("Dome camera")]).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<AccessError>(),
                Some(AccessError::Denied(Permission::PriceEdit))
            ),
            "{err:#}"
        );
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
