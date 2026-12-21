//! Everything loaded from the database for the signed-in user, what is selected in it, and the
//! loads that keep it current.

use std::collections::HashMap;

use anyhow::Result;
use gpui::{Context, Window};
use vassl_tools_core::{
    AuditEntry, AuthUser, Permission, PriceEntry, Product, Project, Quotation, QuotationItem,
    StockEntry, StockLevel, Supplier,
};
use vassl_tools_data::{
    last_backup_at, latest_audit, list_audit, list_price_entries, list_products, list_projects,
    list_quotation_items, list_quotations, list_stock_entries_for_product, list_suppliers,
    list_users, load_app_settings, stock_on_hand, AuditPage,
};

use crate::{
    app::Section,
    collection::{keep_selection, Collection},
    RootView,
};

/// Products with the stock on hand of each.
#[derive(Debug, Default)]
pub(crate) struct Inventory {
    pub products: Vec<Product>,
    pub on_hand: HashMap<i64, f64>,
}

#[derive(Default)]
pub(crate) struct Workspace {
    pub suppliers: Collection<Supplier>,
    pub products: Collection<Product>,
    pub on_hand: HashMap<i64, f64>,
    /// The workspace's minimum for products that set none; 0 until settings are read.
    pub low_stock_threshold: f64,
    /// When a backup was last saved, as RFC 3339.
    pub last_backup: Option<String>,
    pub price_entries: Collection<PriceEntry>,
    pub quotations: Collection<Quotation>,
    pub projects: Collection<Project>,
    /// Line items of the selected quotation, and which quotation they belong to.
    pub quotation_items: Collection<QuotationItem>,
    pub quotation_items_for: Option<i64>,
    /// Stock movements of the selected product, and which product they belong to.
    pub stock_history: Collection<StockEntry>,
    pub stock_history_for: Option<i64>,
    pub latest_audit: Option<AuditEntry>,
    /// The newest audit entries matching the filter, newest first; loaded for administrators only.
    pub audit: Collection<AuditEntry>,
    /// Totals over every entry the audit filter matches, loaded or not.
    pub audit_totals: AuditPage,
    /// Every account; loaded for administrators only.
    pub users: Collection<AuthUser>,
    /// The current price of each product, worked out once per price list and day.
    current_prices: std::cell::RefCell<CurrentPrices>,
}

/// Which price entry is in force for each product, as of `day`, for one version of the list.
#[derive(Default)]
struct CurrentPrices {
    day: String,
    generation: Option<u64>,
    by_product: HashMap<i64, usize>,
}

impl Workspace {
    pub fn collection_error(&self, section: Section) -> Option<&str> {
        match section {
            Section::Suppliers => self.suppliers.error.as_deref(),
            Section::Inventory => self.products.error.as_deref(),
            Section::Pricebook => self.price_entries.error.as_deref(),
            Section::Quotations => self.quotations.error.as_deref(),
            Section::Projects => self.projects.error.as_deref(),
            Section::AuditLog => self.audit.error.as_deref(),
            Section::Home | Section::Settings => None,
        }
    }

    pub fn collection_loading(&self, section: Section) -> bool {
        fn first_load<T>(collection: &Collection<T>) -> bool {
            collection.loading && collection.items.is_empty()
        }
        match section {
            Section::Suppliers => first_load(&self.suppliers),
            Section::Inventory => first_load(&self.products),
            Section::Pricebook => first_load(&self.price_entries),
            Section::Quotations => first_load(&self.quotations),
            Section::Projects => first_load(&self.projects),
            Section::AuditLog => first_load(&self.audit),
            Section::Home | Section::Settings => false,
        }
    }

    pub fn on_hand(&self, product_id: i64) -> f64 {
        self.on_hand.get(&product_id).copied().unwrap_or(0.0)
    }

    pub fn stock_level(&self, product: &Product) -> StockLevel {
        product.stock_level(self.on_hand(product.id), self.low_stock_threshold)
    }

    /// The minimum in force for `product`: its own, or the workspace's.
    pub fn minimum_stock(&self, product: &Product) -> f64 {
        product.minimum_stock(self.low_stock_threshold)
    }

    /// How many products need restocking, without sorting them (the sidebar badge).
    pub fn restock_count(&self) -> usize {
        self.products
            .items
            .iter()
            .filter(|product| self.stock_level(product).needs_restock())
            .count()
    }

    /// Products at or below their restock threshold, lowest cover first.
    pub fn restock_alerts(&self) -> Vec<&Product> {
        let mut alerts = self
            .products
            .items
            .iter()
            .filter(|product| self.stock_level(product).needs_restock())
            .collect::<Vec<_>>();
        alerts.sort_by(|left, right| {
            let cover = |product: &Product| self.on_hand(product.id) / self.minimum_stock(product);
            cover(left).total_cmp(&cover(right))
        });
        alerts
    }

    pub fn product(&self, id: i64) -> Option<&Product> {
        self.products.get(id)
    }

    pub fn project(&self, id: i64) -> Option<&Project> {
        self.projects.get(id)
    }

    pub fn supplier(&self, id: i64) -> Option<&Supplier> {
        self.suppliers.get(id)
    }

    pub fn quotation(&self, id: i64) -> Option<&Quotation> {
        self.quotations.get(id)
    }

    pub fn quotation_count(&self, project_id: i64) -> usize {
        self.quotations
            .items
            .iter()
            .filter(|quotation| quotation.project_id == project_id)
            .count()
    }

    /// The selling price in force for `product_id`: the latest effective date not in the future.
    pub fn current_price(&self, product_id: i64) -> Option<&PriceEntry> {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        self.current_price_as_of(product_id, &today)
    }

    pub fn current_price_as_of(&self, product_id: i64, today: &str) -> Option<&PriceEntry> {
        let generation = self.price_entries.generation();
        let mut cache = self.current_prices.borrow_mut();
        if cache.generation != Some(generation) || cache.day != today {
            *cache = CurrentPrices {
                day: today.to_owned(),
                generation: Some(generation),
                by_product: current_price_index(&self.price_entries.items, today),
            };
        }
        let at = *cache.by_product.get(&product_id)?;
        drop(cache);
        self.price_entries.items.get(at)
    }
}

/// For each product, the index of its entry in force on `today`: the latest effective date not
/// in the future, ties broken by the newest id. One pass over the list.
fn current_price_index(entries: &[PriceEntry], today: &str) -> HashMap<i64, usize> {
    let mut best: HashMap<i64, usize> = HashMap::new();
    for (at, entry) in entries.iter().enumerate() {
        if entry.effective_date.as_str() > today {
            continue;
        }
        best.entry(entry.product_id)
            .and_modify(|current| {
                let held = &entries[*current];
                if (entry.effective_date.as_str(), entry.id)
                    > (held.effective_date.as_str(), held.id)
                {
                    *current = at;
                }
            })
            .or_insert(at);
    }
    best
}

/// The row picked in each section.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct Selection {
    pub supplier: Option<i64>,
    pub product: Option<i64>,
    pub price_entry: Option<i64>,
    pub quotation: Option<i64>,
    pub project: Option<i64>,
    pub audit: Option<i64>,
}

/// The record whose delete is waiting for confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeleteTarget {
    Supplier,
    Product,
    PriceEntry,
    Quotation,
    Project,
    QuotationItem(i64),
}

impl RootView {
    pub(crate) fn refresh_latest_audit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .session
            .as_ref()
            .is_some_and(|user| user.can(Permission::Admin))
        {
            return;
        }
        self.run_db(
            window,
            cx,
            |conn| latest_audit(conn),
            |this, result, _, _| {
                // The status bar is informational; a failed read keeps the previous entry.
                if let Ok(entry) = result {
                    this.data.latest_audit = entry;
                }
            },
        );
    }

    pub(crate) fn apply_suppliers(&mut self, result: Result<Vec<Supplier>>) {
        self.data.suppliers.finish(result);
        keep_selection(
            &mut self.selection.supplier,
            &self.data.suppliers.items,
            |supplier| supplier.id,
        );
    }

    pub(crate) fn apply_inventory(
        &mut self,
        result: Result<Inventory>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let products = result.map(|inventory| {
            self.data.on_hand = inventory.on_hand;
            inventory.products
        });
        self.data.products.finish(products);
        keep_selection(
            &mut self.selection.product,
            &self.data.products.items,
            |product| product.id,
        );
        // Movements change with every stock entry, so reload them even if the row is the same.
        self.load_stock_history(window, cx);
    }

    pub(crate) fn apply_price_entries(&mut self, result: Result<Vec<PriceEntry>>) {
        self.data.price_entries.finish(result);
        keep_selection(
            &mut self.selection.price_entry,
            &self.data.price_entries.items,
            |entry| entry.id,
        );
    }

    pub(crate) fn apply_quotations(
        &mut self,
        result: Result<Vec<Quotation>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.data.quotations.finish(result);
        keep_selection(
            &mut self.selection.quotation,
            &self.data.quotations.items,
            |quotation| quotation.id,
        );
        self.load_quotation_items(window, cx);
    }

    pub(crate) fn apply_projects(&mut self, result: Result<Vec<Project>>) {
        self.data.projects.finish(result);
        keep_selection(
            &mut self.selection.project,
            &self.data.projects.items,
            |project| project.id,
        );
    }

    pub(crate) fn reload_inventory(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.data.products.start_loading();
        self.run_db(window, cx, load_inventory, Self::apply_inventory);
    }

    pub(crate) fn reload_quotations(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The data layer refuses quotations to users who may not open them.
        if !self
            .session
            .as_ref()
            .is_some_and(|user| user.can(vassl_tools_core::Permission::Quotations))
        {
            return;
        }
        self.data.quotations.start_loading();
        self.run_db(
            window,
            cx,
            |conn| list_quotations(conn),
            Self::apply_quotations,
        );
    }

    pub(crate) fn reload_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match section {
            Section::Suppliers => {
                self.data.suppliers.start_loading();
                self.run_db(
                    window,
                    cx,
                    |conn| list_suppliers(conn),
                    |this, result, _, _| this.apply_suppliers(result),
                );
            }
            Section::Inventory => self.reload_inventory(window, cx),
            Section::Pricebook => {
                self.data.price_entries.start_loading();
                self.run_db(
                    window,
                    cx,
                    |conn| list_price_entries(conn),
                    |this, result, _, _| this.apply_price_entries(result),
                );
            }
            Section::Quotations => self.reload_quotations(window, cx),
            Section::Projects => {
                self.data.projects.start_loading();
                self.run_db(
                    window,
                    cx,
                    |conn| list_projects(conn),
                    |this, result, _, _| this.apply_projects(result),
                );
            }
            Section::AuditLog => {
                // Non-administrators would only be refused; the section is hidden from them.
                if !self
                    .session
                    .as_ref()
                    .is_some_and(|user| section.is_visible_to(user))
                {
                    return;
                }
                // The database filters and counts, so history older than one page stays findable.
                let filter = self.audit_filter.read(cx).value().to_string();
                let limit = self
                    .table_limits
                    .get(&Section::AuditLog)
                    .copied()
                    .unwrap_or(crate::views::TABLE_PAGE);
                self.audit_request_id = self.audit_request_id.wrapping_add(1);
                let request_id = self.audit_request_id;
                self.data.audit.start_loading();
                self.run_db(
                    window,
                    cx,
                    move |conn| list_audit(conn, &filter, limit),
                    move |this, result, _, _| {
                        if this.audit_request_id != request_id || this.session.is_none() {
                            return;
                        }
                        let entries = result.map(|mut page| {
                            let entries = std::mem::take(&mut page.entries);
                            this.data.audit_totals = page;
                            entries
                        });
                        this.data.audit.finish(entries);
                        keep_selection(
                            &mut this.selection.audit,
                            &this.data.audit.items,
                            |entry| entry.id,
                        );
                    },
                );
            }
            Section::Home | Section::Settings => {}
        }
    }

    /// Loads everything the signed-in user can see, plus the lists other views look things up
    /// in (products, prices, suppliers and projects).
    pub(crate) fn load_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for section in Section::ALL {
            self.reload_section(section, window, cx);
        }
        self.run_db(
            window,
            cx,
            |conn| Ok((load_app_settings(conn)?, last_backup_at(conn)?)),
            |this, result, window, cx| match result {
                Ok((settings, last_backup)) => {
                    this.data.last_backup = last_backup;
                    this.data.low_stock_threshold = settings.low_stock_threshold();
                    this.settings_form.apply(settings, window, cx);
                }
                Err(err) => this.settings_form.state.error = Some(format!("{err:#}")),
            },
        );
        self.refresh_latest_audit(window, cx);
        self.reload_users(window, cx);
    }

    /// Reads every account, for the Users page. Others are never shown it, so nothing is read.
    pub(crate) fn reload_users(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .session
            .as_ref()
            .is_some_and(|user| user.can(Permission::Admin))
        {
            return;
        }
        self.data.users.start_loading();
        self.run_db(
            window,
            cx,
            |conn| list_users(conn),
            |this, result, _, _| this.data.users.finish(result),
        );
    }

    pub(crate) fn load_quotation_items(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(quotation_id) = self.selection.quotation else {
            self.data.quotation_items = Collection::default();
            self.data.quotation_items_for = None;
            return;
        };
        if self.data.quotation_items_for != Some(quotation_id) {
            self.data.quotation_items = Collection::default();
            self.data.quotation_items_for = Some(quotation_id);
        }
        self.data.quotation_items.start_loading();
        self.run_db(
            window,
            cx,
            move |conn| list_quotation_items(conn, quotation_id),
            move |this, result, _, _| {
                // Ignore an answer for a quotation that is no longer selected.
                if this.selection.quotation == Some(quotation_id) {
                    this.data.quotation_items_for = Some(quotation_id);
                    this.data.quotation_items.finish(result);
                }
            },
        );
    }

    pub(crate) fn load_stock_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(product_id) = self.selection.product else {
            self.data.stock_history = Collection::default();
            self.data.stock_history_for = None;
            return;
        };
        if self.data.stock_history_for != Some(product_id) {
            self.data.stock_history = Collection::default();
            self.data.stock_history_for = Some(product_id);
        }
        self.data.stock_history.start_loading();
        self.run_db(
            window,
            cx,
            move |conn| list_stock_entries_for_product(conn, product_id),
            move |this, result, _, _| {
                if this.selection.product == Some(product_id) {
                    this.data.stock_history_for = Some(product_id);
                    this.data.stock_history.finish(result);
                }
            },
        );
    }

    pub(crate) fn select_quotation(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection.quotation != Some(id) {
            self.selection.quotation = Some(id);
            self.data.quotation_items = Collection::default();
            self.data.quotation_items_for = Some(id);
            self.load_quotation_items(window, cx);
        }
        self.pending_delete = None;
    }

    pub(crate) fn select_product(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selection.product != Some(id) {
            self.selection.product = Some(id);
            self.data.stock_history = Collection::default();
            self.data.stock_history_for = Some(id);
            self.load_stock_history(window, cx);
        }
        self.pending_delete = None;
    }
}

/// Products and stock on hand, read together so they agree.
pub(crate) fn load_inventory(conn: &mut vassl_tools_data::Connection) -> Result<Inventory> {
    Ok(Inventory {
        products: list_products(conn)?,
        on_hand: stock_on_hand(conn)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn product(id: i64, minimum: f64) -> Product {
        Product {
            id,
            sku: format!("SKU-{id}"),
            name: format!("Product {id}"),
            category: None,
            unit: "pcs".into(),
            min_stock_level: minimum,
            description: None,
            notes: None,
            preferred_supplier_id: None,
            created_at: String::new(),
            model_number: None,
            part_number: None,
            duty_percent: 0.0,
            end_of_life: false,
            replacement: None,
        }
    }

    #[test]
    fn restock_alerts_list_lowest_cover_first() {
        let mut data = Workspace::default();
        data.products.replace(vec![
            product(1, 10.0),
            product(2, 10.0),
            product(3, 0.0),
            product(4, 5.0),
        ]);
        data.on_hand = HashMap::from([(1, 11.0), (2, 2.0), (3, 0.0), (4, 50.0)]);
        let alerts = data
            .restock_alerts()
            .into_iter()
            .map(|product| product.id)
            .collect::<Vec<_>>();
        assert_eq!(alerts, vec![2, 1]);
    }

    #[test]
    fn current_price_uses_latest_effective_date() {
        let entry = |id, date: &str, price| PriceEntry {
            id,
            product_id: 7,
            quantity: 1.0,
            cost_price_usd: 0.0,
            duty_cost_usd: 0.0,
            markup_percent: 0.0,
            selling_price_usd: price,
            effective_date: date.into(),
            notes: None,
            currency: "USD".into(),
        };
        let mut data = Workspace::default();
        // The back-dated entry was inserted last but must not win.
        data.price_entries.replace(vec![
            entry(1, "2026-03-01", 20.0),
            entry(2, "2026-01-01", 10.0),
        ]);
        assert_eq!(
            data.current_price_as_of(7, "2026-04-01")
                .map(|e| e.selling_price_usd),
            Some(20.0)
        );
        assert_eq!(
            data.current_price_as_of(7, "2026-02-01")
                .map(|e| e.selling_price_usd),
            Some(10.0)
        );
        assert!(data.current_price_as_of(8, "2026-04-01").is_none());

        // Future-dated entries must not win over today's active price.
        data.price_entries.replace(vec![
            entry(1, "2020-01-01", 10.0),
            entry(2, "2099-01-01", 99.0),
        ]);
        assert_eq!(
            data.current_price(7).map(|e| e.selling_price_usd),
            Some(10.0)
        );
    }

    #[test]
    fn current_price_breaks_same_day_ties_by_newest_entry_per_product() {
        let entry = |id, product_id, date: &str, price| PriceEntry {
            id,
            product_id,
            quantity: 1.0,
            cost_price_usd: 0.0,
            duty_cost_usd: 0.0,
            markup_percent: 0.0,
            selling_price_usd: price,
            effective_date: date.into(),
            notes: None,
            currency: "USD".into(),
        };
        let mut data = Workspace::default();
        data.price_entries.replace(vec![
            entry(5, 1, "2026-01-01", 50.0),
            entry(3, 1, "2026-01-01", 30.0),
            entry(4, 2, "2026-02-01", 40.0),
            entry(6, 2, "2026-03-01", 60.0),
        ]);
        let price = |id| {
            data.current_price_as_of(id, "2026-02-15")
                .map(|e| e.selling_price_usd)
        };
        assert_eq!(price(1), Some(50.0));
        assert_eq!(price(2), Some(40.0));
        assert_eq!(
            data.current_price_as_of(2, "2026-03-01")
                .map(|e| e.selling_price_usd),
            Some(60.0),
            "a new day is worked out again"
        );
    }
}
