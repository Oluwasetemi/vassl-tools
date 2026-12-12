mod app;
mod collection;
mod components;
mod session_view;
mod theme;

pub use app::{ActivityTone, AppState, Section};
pub use components::MetricCard;
pub use theme::Theme;

use gpui::{div, prelude::*, px, relative, Context, Entity, FontWeight, SharedString, Window};
use gpui_component::{
    button::{Button as ComponentButton, ButtonVariants},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
    form::{field, v_form},
    h_flex,
    input::{Input, InputState},
    notification::Notification,
    scroll::ScrollableElement as _,
    sidebar::{
        Sidebar, SidebarCollapsible, SidebarFooter, SidebarHeader, SidebarMenu, SidebarMenuItem,
        SidebarToggleButton,
    },
    status_bar::StatusBar,
    table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow},
    tag::Tag,
    v_flex, Disableable as _, Icon, IconName, Placement, Root as ComponentRoot, Sizable as _,
    WindowExt as _,
};

use anyhow::{anyhow, Result};
use vassl_tools_core::{
    AcquisitionType, AuditEntry, AuthUser, NewPriceEntry, NewProduct, NewQuotation, NewStockEntry,
    NewSupplier, Permission, PriceEntry, Product, Project, Quotation, QuotationStatus, Supplier,
};
use vassl_tools_data::{
    change_own_password, create_first_admin, create_price_entry, create_product, create_quotation,
    create_stock_entry, create_supplier, delete_price_entry, delete_product, delete_quotation,
    delete_supplier, ensure_general_project, latest_audit, list_price_entries, list_products,
    list_projects, list_quotations, list_suppliers, load_app_settings, next_quotation_reference,
    save_app_settings, sign_in, sign_out, update_price_entry, update_product, update_quotation,
    update_supplier, user_count, AppSettings, Connection, DbExecutor, LegacyImport, OpenReport,
};

use collection::{keep_selection, Collection};
use session_view::{auth_screen, validate, AuthForm, AuthMode, AuthRequest};

/// Everything loaded from the database for the signed-in user.
#[derive(Default)]
pub(crate) struct Workspace {
    suppliers: Collection<Supplier>,
    products: Collection<Product>,
    price_entries: Collection<PriceEntry>,
    quotations: Collection<Quotation>,
    projects: Collection<Project>,
    latest_audit: Option<AuditEntry>,
}

impl Workspace {
    fn collection_error(&self, section: Section) -> Option<&str> {
        match section {
            Section::Suppliers => self.suppliers.error.as_deref(),
            Section::Inventory => self.products.error.as_deref(),
            Section::Pricebook => self.price_entries.error.as_deref(),
            Section::Quotations => self.quotations.error.as_deref(),
            Section::Home | Section::Settings => None,
        }
    }

    fn collection_loading(&self, section: Section) -> bool {
        match section {
            Section::Suppliers => self.suppliers.loading && self.suppliers.items.is_empty(),
            Section::Inventory => self.products.loading && self.products.items.is_empty(),
            Section::Pricebook => self.price_entries.loading && self.price_entries.items.is_empty(),
            Section::Quotations => self.quotations.loading && self.quotations.items.is_empty(),
            Section::Home | Section::Settings => false,
        }
    }
}

/// How the database came up, as handed over by the desktop shell.
pub type Startup = Result<(DbExecutor, OpenReport)>;

pub struct RootView {
    state: AppState,
    theme: Theme,
    db: Option<DbExecutor>,
    startup_error: Option<String>,
    legacy_import: Option<LegacyImport>,
    session: Option<AuthUser>,
    auth: AuthForm,
    data: Workspace,
    selected_supplier_id: Option<i64>,
    selected_product_id: Option<i64>,
    selected_price_entry_id: Option<i64>,
    selected_quotation_id: Option<i64>,
    /// A form save is in flight; its form stays open until the worker answers.
    form_saving: bool,
    supplier_form_open: bool,
    supplier_editing_id: Option<i64>,
    supplier_delete_confirm: bool,
    supplier_sort_ascending: bool,
    supplier_form_error: Option<String>,
    product_form_open: bool,
    product_editing_id: Option<i64>,
    product_delete_confirm: bool,
    product_form_error: Option<String>,
    stock_form_open: bool,
    stock_withdraw_mode: bool,
    stock_form_error: Option<String>,
    price_form_open: bool,
    price_editing_id: Option<i64>,
    price_delete_confirm: bool,
    price_form_error: Option<String>,
    quotation_form_open: bool,
    quotation_editing_id: Option<i64>,
    quotation_delete_confirm: bool,
    quotation_form_error: Option<String>,
    settings_form_error: Option<String>,
    product_sku: Entity<InputState>,
    product_name: Entity<InputState>,
    product_category: Entity<InputState>,
    product_unit: Entity<InputState>,
    product_min_stock: Entity<InputState>,
    product_description: Entity<InputState>,
    product_model: Entity<InputState>,
    product_part: Entity<InputState>,
    product_duty: Entity<InputState>,
    product_replacement: Entity<InputState>,
    product_notes: Entity<InputState>,
    stock_quantity: Entity<InputState>,
    stock_unit_cost: Entity<InputState>,
    stock_supplier: Entity<InputState>,
    stock_invoice: Entity<InputState>,
    stock_notes: Entity<InputState>,
    price_product_id: Entity<InputState>,
    price_quantity: Entity<InputState>,
    price_cost: Entity<InputState>,
    price_markup: Entity<InputState>,
    price_effective_date: Entity<InputState>,
    price_currency: Entity<InputState>,
    price_notes: Entity<InputState>,
    quotation_project_id: Entity<InputState>,
    quotation_reference: Entity<InputState>,
    quotation_status: Entity<InputState>,
    quotation_notes: Entity<InputState>,
    quotation_date: Entity<InputState>,
    quotation_rate: Entity<InputState>,
    quotation_discount: Entity<InputState>,
    quotation_gct: Entity<InputState>,
    quotation_validity: Entity<InputState>,
    settings_currency: Entity<InputState>,
    settings_rate: Entity<InputState>,
    settings_margin: Entity<InputState>,
    settings_quote_prefix: Entity<InputState>,
    settings_tax_rate: Entity<InputState>,
    settings_notes_template: Entity<InputState>,
    settings_validity_days: Entity<InputState>,
    supplier_filter: Entity<InputState>,
    supplier_name: Entity<InputState>,
    supplier_contact: Entity<InputState>,
    supplier_email: Entity<InputState>,
    supplier_phone: Entity<InputState>,
    supplier_notes: Entity<InputState>,
}

impl RootView {
    pub fn new(startup: Startup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (db, startup_error, legacy_import) = match startup {
            Ok((db, report)) => (Some(db), None, Some(report.legacy_import)),
            Err(err) => (None, Some(format!("{err:#}")), None),
        };

        let mut view = Self {
            state: AppState::new(),
            theme: Theme::groknight(),
            db,
            startup_error,
            legacy_import,
            session: None,
            auth: AuthForm::new(window, cx),
            data: Workspace::default(),
            selected_supplier_id: None,
            selected_product_id: None,
            selected_price_entry_id: None,
            selected_quotation_id: None,
            form_saving: false,
            supplier_form_open: false,
            supplier_editing_id: None,
            supplier_delete_confirm: false,
            supplier_sort_ascending: true,
            supplier_form_error: None,
            product_form_open: false,
            product_editing_id: None,
            product_delete_confirm: false,
            product_form_error: None,
            stock_form_open: false,
            stock_withdraw_mode: false,
            stock_form_error: None,
            price_form_open: false,
            price_editing_id: None,
            price_delete_confirm: false,
            price_form_error: None,
            quotation_form_open: false,
            quotation_editing_id: None,
            quotation_delete_confirm: false,
            quotation_form_error: None,
            settings_form_error: None,
            product_sku: cx.new(|cx| InputState::new(window, cx).placeholder("SKU")),
            product_name: cx.new(|cx| InputState::new(window, cx).placeholder("Product name")),
            product_category: cx.new(|cx| InputState::new(window, cx).placeholder("Category")),
            product_unit: cx.new(|cx| InputState::new(window, cx).default_value("pcs")),
            product_min_stock: cx.new(|cx| InputState::new(window, cx).default_value("0")),
            product_description: cx
                .new(|cx| InputState::new(window, cx).placeholder("Description")),
            product_model: cx.new(|cx| InputState::new(window, cx).placeholder("Model number")),
            product_part: cx.new(|cx| InputState::new(window, cx).placeholder("Part number")),
            product_duty: cx.new(|cx| InputState::new(window, cx).default_value("0")),
            product_replacement: cx
                .new(|cx| InputState::new(window, cx).placeholder("Replacement")),
            product_notes: cx.new(|cx| InputState::new(window, cx).placeholder("Notes")),
            stock_quantity: cx.new(|cx| InputState::new(window, cx).placeholder("Quantity")),
            stock_unit_cost: cx.new(|cx| InputState::new(window, cx).placeholder("Unit cost USD")),
            stock_supplier: cx.new(|cx| InputState::new(window, cx).placeholder("Supplier")),
            stock_invoice: cx.new(|cx| InputState::new(window, cx).placeholder("Invoice ref")),
            stock_notes: cx.new(|cx| InputState::new(window, cx).placeholder("Notes")),
            price_product_id: cx.new(|cx| InputState::new(window, cx).placeholder("Product ID")),
            price_quantity: cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 10")),
            price_cost: cx.new(|cx| InputState::new(window, cx).placeholder("e.g. 120.00")),
            price_markup: cx.new(|cx| InputState::new(window, cx).default_value("30")),
            price_effective_date: cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(chrono::Utc::now().date_naive().to_string())
            }),
            price_currency: cx.new(|cx| InputState::new(window, cx).default_value("USD")),
            price_notes: cx.new(|cx| InputState::new(window, cx).placeholder("Notes")),
            quotation_project_id: cx
                .new(|cx| InputState::new(window, cx).placeholder("Project ID")),
            quotation_reference: cx
                .new(|cx| InputState::new(window, cx).placeholder("VASSL-YYYY-0001")),
            quotation_status: cx.new(|cx| InputState::new(window, cx).default_value("draft")),
            quotation_notes: cx.new(|cx| InputState::new(window, cx).placeholder("Notes")),
            quotation_date: cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(chrono::Utc::now().date_naive().to_string())
            }),
            quotation_rate: cx.new(|cx| InputState::new(window, cx).default_value("157.50")),
            quotation_discount: cx.new(|cx| InputState::new(window, cx).default_value("0.0")),
            quotation_gct: cx.new(|cx| InputState::new(window, cx).default_value("15.0")),
            quotation_validity: cx.new(|cx| InputState::new(window, cx).default_value("30")),
            settings_currency: cx.new(|cx| InputState::new(window, cx).default_value("USD")),
            settings_rate: cx.new(|cx| InputState::new(window, cx).default_value("157.50")),
            settings_margin: cx.new(|cx| InputState::new(window, cx).default_value("30")),
            settings_quote_prefix: cx.new(|cx| InputState::new(window, cx).default_value("VASSL")),
            settings_tax_rate: cx.new(|cx| InputState::new(window, cx).default_value("15.0")),
            settings_notes_template: cx
                .new(|cx| InputState::new(window, cx).placeholder("Quotation notes template")),
            settings_validity_days: cx.new(|cx| InputState::new(window, cx).default_value("30")),
            supplier_filter: cx
                .new(|cx| InputState::new(window, cx).placeholder("Filter suppliers")),
            supplier_name: cx.new(|cx| InputState::new(window, cx).placeholder("Supplier name")),
            supplier_contact: cx
                .new(|cx| InputState::new(window, cx).placeholder("Contact person")),
            supplier_email: cx
                .new(|cx| InputState::new(window, cx).placeholder("orders@example.com")),
            supplier_phone: cx.new(|cx| InputState::new(window, cx).placeholder("+1 555 0100")),
            supplier_notes: cx.new(|cx| InputState::new(window, cx).placeholder("Notes")),
        };

        view.run_db(
            window,
            cx,
            |conn| user_count(conn),
            |this, result, window, cx| match result {
                Ok(0) => this.auth.show(AuthMode::Setup, window, cx),
                Ok(_) => this.auth.show(AuthMode::SignIn, window, cx),
                Err(err) => this.startup_error = Some(format!("{err:#}")),
            },
        );
        view
    }
}

// Database plumbing.
impl RootView {
    /// Runs `job` on the database worker and hands its result to `done` on the UI thread, then
    /// re-renders. This is the only way views talk to the database.
    fn run_db<T, J, D>(&mut self, window: &mut Window, cx: &mut Context<Self>, job: J, done: D)
    where
        T: Send + 'static,
        J: FnOnce(&mut Connection) -> Result<T> + Send + 'static,
        D: FnOnce(&mut Self, Result<T>, &mut Window, &mut Context<Self>) + 'static,
    {
        let Some(db) = &self.db else {
            done(
                self,
                Err(anyhow!("The database is not available.")),
                window,
                cx,
            );
            cx.notify();
            return;
        };
        let task = db.submit(job);
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            // The view may have closed while the job ran; then there is nothing left to update.
            this.update_in(cx, |this, window, cx| {
                done(this, result, window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn notify_error(window: &mut Window, title: &str, err: &anyhow::Error, cx: &mut Context<Self>) {
        window.push_notification(
            Notification::error(format!("{err:#}")).title(title.to_owned()),
            cx,
        );
    }

    fn refresh_latest_audit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_db(
            window,
            cx,
            |conn| latest_audit(conn),
            |this, result, _, _| {
                // The status bar is informational; a failed read just keeps the previous entry.
                if let Ok(entry) = result {
                    this.data.latest_audit = entry;
                }
            },
        );
    }

    fn apply_suppliers(&mut self, result: Result<Vec<Supplier>>) {
        self.data.suppliers.finish(result);
        keep_selection(
            &mut self.selected_supplier_id,
            &self.data.suppliers.items,
            |supplier| supplier.id,
        );
    }

    fn apply_products(&mut self, result: Result<Vec<Product>>) {
        self.data.products.finish(result);
        keep_selection(
            &mut self.selected_product_id,
            &self.data.products.items,
            |product| product.id,
        );
    }

    fn apply_price_entries(&mut self, result: Result<Vec<PriceEntry>>) {
        self.data.price_entries.finish(result);
        keep_selection(
            &mut self.selected_price_entry_id,
            &self.data.price_entries.items,
            |entry| entry.id,
        );
    }

    fn apply_quotations(&mut self, result: Result<Vec<Quotation>>) {
        self.data.quotations.finish(result);
        keep_selection(
            &mut self.selected_quotation_id,
            &self.data.quotations.items,
            |quotation| quotation.id,
        );
    }

    fn reload_section(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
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
            Section::Inventory => {
                self.data.products.start_loading();
                self.run_db(
                    window,
                    cx,
                    |conn| list_products(conn),
                    |this, result, _, _| this.apply_products(result),
                );
            }
            Section::Pricebook => {
                self.data.price_entries.start_loading();
                self.run_db(
                    window,
                    cx,
                    |conn| list_price_entries(conn),
                    |this, result, _, _| this.apply_price_entries(result),
                );
            }
            Section::Quotations => {
                self.data.quotations.start_loading();
                self.run_db(
                    window,
                    cx,
                    |conn| list_quotations(conn),
                    |this, result, _, _| this.apply_quotations(result),
                );
                self.data.projects.start_loading();
                self.run_db(
                    window,
                    cx,
                    |conn| list_projects(conn),
                    |this, result, _, _| this.data.projects.finish(result),
                );
            }
            Section::Home | Section::Settings => {}
        }
    }

    /// Loads everything the signed-in user can see.
    fn load_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for section in Section::ALL {
            let visible = self
                .session
                .as_ref()
                .is_some_and(|user| section.is_visible_to(user));
            // Products back the price book and quotation views too.
            if visible || section == Section::Inventory {
                self.reload_section(section, window, cx);
            }
        }
        self.run_db(
            window,
            cx,
            |conn| load_app_settings(conn),
            |this, result, window, cx| match result {
                Ok(settings) => this.apply_settings(settings, window, cx),
                Err(err) => this.settings_form_error = Some(format!("{err:#}")),
            },
        );
        self.refresh_latest_audit(window, cx);
    }
}

// Session.
impl RootView {
    pub(crate) fn submit_auth(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.auth.busy {
            return;
        }
        let request = match self
            .auth
            .fields(cx, |fields| validate(self.auth.mode, fields))
        {
            Ok(request) => request,
            Err(message) => {
                self.auth.error = Some(message);
                cx.notify();
                return;
            }
        };
        self.auth.busy = true;
        self.auth.error = None;
        cx.notify();

        match request {
            AuthRequest::CreateAdmin { username, password } => self.run_db(
                window,
                cx,
                move |conn| create_first_admin(conn, &username, &password).map(Some),
                Self::finish_sign_in,
            ),
            AuthRequest::SignIn { username, password } => self.run_db(
                window,
                cx,
                move |conn| sign_in(conn, &username, &password),
                Self::finish_sign_in,
            ),
            AuthRequest::ChangePassword { current, new } => self.run_db(
                window,
                cx,
                move |conn| change_own_password(conn, &current, &new),
                |this, result, window, cx| {
                    this.auth.busy = false;
                    match result {
                        Ok(user) => {
                            let first_entry = this.session.is_none()
                                || this.auth.mode == (AuthMode::ChangePassword { forced: true });
                            this.session = Some(user);
                            this.auth.clear_secrets(window, cx);
                            this.auth.mode = AuthMode::SignIn;
                            window.push_notification(
                                Notification::success("Your password was changed."),
                                cx,
                            );
                            if first_entry {
                                this.enter_workspace(window, cx);
                            }
                        }
                        Err(err) => this.auth.error = Some(format!("{err:#}")),
                    }
                },
            ),
        }
    }

    fn finish_sign_in(
        &mut self,
        result: Result<Option<AuthUser>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.auth.busy = false;
        match result {
            Ok(Some(user)) => {
                let must_change = user.must_change_password;
                self.session = Some(user);
                if must_change {
                    self.auth
                        .show(AuthMode::ChangePassword { forced: true }, window, cx);
                } else {
                    self.auth.clear_secrets(window, cx);
                    self.enter_workspace(window, cx);
                }
            }
            Ok(None) => {
                self.auth.error = Some("That username and password do not match.".into());
                self.auth.clear_secrets(window, cx);
            }
            Err(err) => self.auth.error = Some(format!("{err:#}")),
        }
    }

    fn enter_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The import notice only matters until the first successful sign-in.
        self.legacy_import = None;
        if let Some(user) = &self.session {
            self.state.restrict_to(user);
        }
        self.load_workspace(window, cx);
    }

    pub(crate) fn sign_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_db(
            window,
            cx,
            |conn| sign_out(conn),
            |this, result, window, cx| {
                if let Err(err) = result {
                    Self::notify_error(window, "Could not sign out", &err, cx);
                    return;
                }
                this.session = None;
                this.data = Workspace::default();
                this.selected_supplier_id = None;
                this.selected_product_id = None;
                this.selected_price_entry_id = None;
                this.selected_quotation_id = None;
                this.close_all_forms();
                this.auth.show(AuthMode::SignIn, window, cx);
            },
        );
    }

    fn open_password_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.auth
            .show(AuthMode::ChangePassword { forced: false }, window, cx);
    }

    pub(crate) fn close_password_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.auth.clear_secrets(window, cx);
        self.auth.error = None;
        self.auth.mode = AuthMode::SignIn;
        cx.notify();
    }

    fn close_all_forms(&mut self) {
        self.form_saving = false;
        self.supplier_form_open = false;
        self.product_form_open = false;
        self.stock_form_open = false;
        self.price_form_open = false;
        self.quotation_form_open = false;
        self.supplier_delete_confirm = false;
        self.product_delete_confirm = false;
        self.price_delete_confirm = false;
        self.quotation_delete_confirm = false;
    }

    /// The credential screen to show instead of the workspace, if any.
    fn auth_gate(&self) -> Option<AuthMode> {
        match (&self.session, self.auth.mode) {
            (None, mode) => Some(mode),
            (Some(_), mode @ AuthMode::ChangePassword { .. }) => Some(mode),
            (Some(_), _) => None,
        }
    }
}

// Forms.
impl RootView {
    fn input_value(input: &Entity<InputState>, cx: &mut Context<Self>) -> String {
        input.read(cx).value().trim().to_string()
    }

    fn optional_input_value(input: &Entity<InputState>, cx: &mut Context<Self>) -> Option<String> {
        let value = Self::input_value(input, cx);
        (!value.is_empty()).then_some(value)
    }

    /// Marks a save as started. Returns false while another save is still running.
    fn begin_save(&mut self) -> bool {
        if self.form_saving {
            return false;
        }
        self.form_saving = true;
        true
    }

    fn clear_supplier_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.supplier_name,
            &self.supplier_contact,
            &self.supplier_email,
            &self.supplier_phone,
            &self.supplier_notes,
        ] {
            input.update(cx, |input, cx| input.clean(window, cx));
        }
        self.supplier_form_error = None;
    }

    fn delete_selected_supplier(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_supplier_id else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_supplier(conn, id)?;
                list_suppliers(conn)
            },
            |this, result, window, cx| {
                this.supplier_delete_confirm = false;
                match result {
                    Ok(suppliers) => {
                        this.apply_suppliers(Ok(suppliers));
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete supplier", &err, cx),
                }
            },
        );
    }

    fn submit_supplier_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = Self::input_value(&self.supplier_name, cx);
        if name.is_empty() {
            self.supplier_form_error = Some("Supplier name is required".into());
            return;
        }

        let supplier = NewSupplier {
            name,
            contact_person: Self::optional_input_value(&self.supplier_contact, cx),
            email: Self::optional_input_value(&self.supplier_email, cx),
            phone: Self::optional_input_value(&self.supplier_phone, cx),
            address: None,
            notes: Self::optional_input_value(&self.supplier_notes, cx),
        };
        if !self.begin_save() {
            return;
        }
        let editing_id = self.supplier_editing_id;
        self.run_db(
            window,
            cx,
            move |conn| {
                if let Some(id) = editing_id {
                    update_supplier(conn, id, supplier)?;
                } else {
                    create_supplier(conn, supplier)?;
                }
                list_suppliers(conn)
            },
            |this, result, window, cx| {
                this.form_saving = false;
                match result {
                    Ok(suppliers) => {
                        this.apply_suppliers(Ok(suppliers));
                        this.supplier_form_open = false;
                        this.supplier_editing_id = None;
                        this.clear_supplier_form(window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.supplier_form_error = Some(format!("{err:#}")),
                }
            },
        );
    }

    fn clear_product_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.product_sku,
            &self.product_name,
            &self.product_category,
            &self.product_description,
            &self.product_model,
            &self.product_part,
            &self.product_replacement,
            &self.product_notes,
        ] {
            input.update(cx, |input, cx| input.clean(window, cx));
        }
        self.product_unit
            .update(cx, |input, cx| input.set_value("pcs", window, cx));
        self.product_min_stock
            .update(cx, |input, cx| input.set_value("0", window, cx));
        self.product_duty
            .update(cx, |input, cx| input.set_value("0", window, cx));
        self.product_form_error = None;
    }

    fn open_product_form(&mut self) {
        self.product_editing_id = None;
        self.product_form_open = true;
        self.product_form_error = None;
    }

    fn open_product_edit_form(
        &mut self,
        product_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(product) = self
            .data
            .products
            .items
            .iter()
            .find(|product| product.id == product_id)
        else {
            return;
        };
        self.product_editing_id = Some(product_id);
        self.product_form_open = true;
        self.product_form_error = None;
        self.product_sku
            .update(cx, |input, cx| input.set_value(&product.sku, window, cx));
        self.product_name
            .update(cx, |input, cx| input.set_value(&product.name, window, cx));
        self.product_category.update(cx, |input, cx| {
            input.set_value(product.category.as_deref().unwrap_or(""), window, cx)
        });
        self.product_unit
            .update(cx, |input, cx| input.set_value(&product.unit, window, cx));
        self.product_min_stock.update(cx, |input, cx| {
            input.set_value(product.min_stock_level.to_string(), window, cx)
        });
        self.product_description.update(cx, |input, cx| {
            input.set_value(product.description.as_deref().unwrap_or(""), window, cx)
        });
        self.product_model.update(cx, |input, cx| {
            input.set_value(product.model_number.as_deref().unwrap_or(""), window, cx)
        });
        self.product_part.update(cx, |input, cx| {
            input.set_value(product.part_number.as_deref().unwrap_or(""), window, cx)
        });
        self.product_duty.update(cx, |input, cx| {
            input.set_value(product.duty_percent.to_string(), window, cx)
        });
        self.product_replacement.update(cx, |input, cx| {
            input.set_value(product.replacement.as_deref().unwrap_or(""), window, cx)
        });
        self.product_notes.update(cx, |input, cx| {
            input.set_value(product.notes.as_deref().unwrap_or(""), window, cx)
        });
    }

    fn derived_product_sku(&self, name: &str, cx: &mut Context<Self>) -> String {
        let model = Self::input_value(&self.product_model, cx);
        let part = Self::input_value(&self.product_part, cx);
        if !part.is_empty() && !model.is_empty() && part != model {
            return format!("{part}-{model}");
        }
        if !part.is_empty() {
            return part;
        }

        let description = Self::input_value(&self.product_description, cx);
        let sku_source = if description.is_empty() {
            name
        } else {
            description.as_str()
        };
        let slug = sku_source
            .split_whitespace()
            .take(3)
            .map(|word| word.chars().take(4).collect::<String>().to_uppercase())
            .collect::<Vec<_>>()
            .join("-");
        if slug.is_empty() {
            "PRODUCT".into()
        } else {
            slug
        }
    }

    fn submit_product_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = Self::input_value(&self.product_name, cx);
        let sku_input = Self::input_value(&self.product_sku, cx);
        let sku = if sku_input.is_empty() {
            self.derived_product_sku(&name, cx)
        } else {
            sku_input
        };
        let unit = Self::input_value(&self.product_unit, cx);
        let unit = if unit.is_empty() {
            "pcs".to_string()
        } else {
            unit
        };
        let min_stock = Self::input_value(&self.product_min_stock, cx)
            .parse::<f64>()
            .unwrap_or(-1.0);
        let duty_percent = Self::input_value(&self.product_duty, cx)
            .parse::<f64>()
            .unwrap_or(-1.0);
        if name.is_empty() || min_stock < 0.0 || duty_percent < 0.0 {
            self.product_form_error = Some(
                "Name, non-negative minimum stock, and non-negative duty percent are required"
                    .into(),
            );
            return;
        }
        let editing_id = self.product_editing_id;
        // Keep fields this form does not edit yet instead of resetting them on every save.
        let existing = editing_id.and_then(|id| self.data.products.find(|p| p.id == id));
        let product = NewProduct {
            sku,
            name,
            category: Self::optional_input_value(&self.product_category, cx),
            unit,
            min_stock_level: min_stock,
            description: Self::optional_input_value(&self.product_description, cx),
            notes: Self::optional_input_value(&self.product_notes, cx),
            preferred_supplier_id: existing.and_then(|p| p.preferred_supplier_id),
            model_number: Self::optional_input_value(&self.product_model, cx),
            part_number: Self::optional_input_value(&self.product_part, cx),
            duty_percent,
            end_of_life: existing.is_some_and(|p| p.end_of_life),
            replacement: Self::optional_input_value(&self.product_replacement, cx),
        };
        if !self.begin_save() {
            return;
        }
        self.run_db(
            window,
            cx,
            move |conn| {
                if let Some(id) = editing_id {
                    update_product(conn, id, product)?;
                } else {
                    create_product(conn, product)?;
                }
                list_products(conn)
            },
            |this, result, window, cx| {
                this.form_saving = false;
                match result {
                    Ok(products) => {
                        this.apply_products(Ok(products));
                        this.product_form_open = false;
                        this.product_editing_id = None;
                        this.clear_product_form(window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.product_form_error = Some(format!("{err:#}")),
                }
            },
        );
    }

    fn open_stock_form(&mut self, withdraw: StockDirection) {
        self.stock_withdraw_mode = withdraw == StockDirection::Withdraw;
        self.stock_form_open = true;
        self.stock_form_error = None;
    }

    fn clear_stock_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.stock_quantity,
            &self.stock_unit_cost,
            &self.stock_supplier,
            &self.stock_invoice,
            &self.stock_notes,
        ] {
            input.update(cx, |input, cx| input.clean(window, cx));
        }
        self.stock_form_error = None;
    }

    fn submit_stock_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(product_id) = self.selected_product_id else {
            self.stock_form_error = Some("Select a product first".into());
            return;
        };
        let quantity = Self::input_value(&self.stock_quantity, cx)
            .parse::<f64>()
            .unwrap_or(-1.0);
        let unit_cost = Self::input_value(&self.stock_unit_cost, cx)
            .parse::<f64>()
            .unwrap_or(-1.0);
        if quantity <= 0.0 || unit_cost < 0.0 {
            self.stock_form_error =
                Some("Quantity must be positive and unit cost must be non-negative".into());
            return;
        }
        let entry = NewStockEntry {
            product_id,
            quantity: if self.stock_withdraw_mode {
                -quantity
            } else {
                quantity
            },
            unit_cost_usd: unit_cost,
            supplier: Self::optional_input_value(&self.stock_supplier, cx),
            acquired_at: chrono::Utc::now().to_rfc3339(),
            acquisition_type: if self.stock_withdraw_mode {
                AcquisitionType::Adjustment
            } else {
                AcquisitionType::Restock
            },
            project_id: None,
            invoice_ref: Self::optional_input_value(&self.stock_invoice, cx),
            notes: Self::optional_input_value(&self.stock_notes, cx),
        };
        if !self.begin_save() {
            return;
        }
        self.run_db(
            window,
            cx,
            move |conn| {
                create_stock_entry(conn, entry)?;
                list_products(conn)
            },
            |this, result, window, cx| {
                this.form_saving = false;
                match result {
                    Ok(products) => {
                        this.apply_products(Ok(products));
                        this.stock_form_open = false;
                        this.clear_stock_form(window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.stock_form_error = Some(format!("{err:#}")),
                }
            },
        );
    }

    fn delete_selected_product(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_product_id else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_product(conn, id)?;
                Ok((list_products(conn)?, list_price_entries(conn)?))
            },
            |this, result, window, cx| {
                this.product_delete_confirm = false;
                match result {
                    Ok((products, prices)) => {
                        this.apply_products(Ok(products));
                        // The product's price history went with it.
                        this.apply_price_entries(Ok(prices));
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete product", &err, cx),
                }
            },
        );
    }

    fn open_price_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.price_editing_id = None;
        self.price_form_open = true;
        self.price_form_error = None;
        if let Some(product) = self.data.products.items.first() {
            self.price_product_id.update(cx, |input, cx| {
                input.set_value(product.id.to_string(), window, cx)
            });
            self.price_quantity
                .update(cx, |input, cx| input.set_value("1", window, cx));
            let margin = self.settings_margin.read(cx).value().to_string();
            let currency = self.settings_currency.read(cx).value().to_string();
            self.price_markup.update(cx, |input, cx| {
                input.set_value(if margin.is_empty() { "30" } else { &margin }, window, cx)
            });
            self.price_currency.update(cx, |input, cx| {
                input.set_value(
                    if currency.is_empty() {
                        "USD"
                    } else {
                        &currency
                    },
                    window,
                    cx,
                )
            });
        }
    }

    fn open_price_edit_form(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self
            .data
            .price_entries
            .items
            .iter()
            .find(|entry| entry.id == id)
        else {
            return;
        };
        self.price_editing_id = Some(id);
        self.price_form_open = true;
        self.price_form_error = None;
        self.price_product_id.update(cx, |input, cx| {
            input.set_value(entry.product_id.to_string(), window, cx)
        });
        self.price_quantity.update(cx, |input, cx| {
            input.set_value(entry.quantity.to_string(), window, cx)
        });
        self.price_cost.update(cx, |input, cx| {
            input.set_value(entry.cost_price_usd.to_string(), window, cx)
        });
        self.price_markup.update(cx, |input, cx| {
            input.set_value(entry.markup_percent.to_string(), window, cx)
        });
        self.price_effective_date.update(cx, |input, cx| {
            input.set_value(&entry.effective_date, window, cx)
        });
        self.price_currency
            .update(cx, |input, cx| input.set_value(&entry.currency, window, cx));
        self.price_notes.update(cx, |input, cx| {
            input.set_value(entry.notes.as_deref().unwrap_or(""), window, cx)
        });
    }

    fn clear_price_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.price_product_id,
            &self.price_quantity,
            &self.price_cost,
            &self.price_notes,
        ] {
            input.update(cx, |input, cx| input.clean(window, cx));
        }
        let margin = self.settings_margin.read(cx).value().to_string();
        let currency = self.settings_currency.read(cx).value().to_string();
        self.price_markup.update(cx, |input, cx| {
            input.set_value(if margin.is_empty() { "30" } else { &margin }, window, cx)
        });
        self.price_currency.update(cx, |input, cx| {
            input.set_value(
                if currency.is_empty() {
                    "USD"
                } else {
                    &currency
                },
                window,
                cx,
            )
        });
        self.price_effective_date.update(cx, |input, cx| {
            input.set_value(chrono::Utc::now().date_naive().to_string(), window, cx)
        });
        self.price_form_error = None;
    }

    fn submit_price_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let product_id = Self::input_value(&self.price_product_id, cx)
            .parse::<i64>()
            .unwrap_or(0);
        let quantity = Self::input_value(&self.price_quantity, cx)
            .parse::<f64>()
            .unwrap_or(-1.0);
        let cost = Self::input_value(&self.price_cost, cx)
            .parse::<f64>()
            .unwrap_or(-1.0);
        let markup = Self::input_value(&self.price_markup, cx)
            .parse::<f64>()
            .unwrap_or(0.0);
        if product_id <= 0 || quantity <= 0.0 || cost < 0.0 || markup <= 0.0 {
            self.price_form_error = Some("Product ID, positive quantity, non-negative cost, and positive markup are required".into());
            return;
        }
        let duty_percent = self
            .data
            .products
            .find(|p| p.id == product_id)
            .map(|p| p.duty_percent)
            .unwrap_or(0.0);
        let entry = NewPriceEntry {
            product_id,
            quantity,
            cost_price_usd: cost,
            duty_cost_usd: cost * duty_percent / 100.0,
            markup_percent: markup,
            effective_date: Self::input_value(&self.price_effective_date, cx),
            notes: Self::optional_input_value(&self.price_notes, cx),
            currency: {
                let value = Self::input_value(&self.price_currency, cx);
                if value.is_empty() {
                    "USD".into()
                } else {
                    value
                }
            },
        };
        if !self.begin_save() {
            return;
        }
        let editing_id = self.price_editing_id;
        self.run_db(
            window,
            cx,
            move |conn| {
                if let Some(id) = editing_id {
                    update_price_entry(conn, id, entry)?;
                } else {
                    create_price_entry(conn, entry)?;
                }
                list_price_entries(conn)
            },
            |this, result, window, cx| {
                this.form_saving = false;
                match result {
                    Ok(entries) => {
                        this.apply_price_entries(Ok(entries));
                        this.price_form_open = false;
                        this.price_editing_id = None;
                        this.clear_price_form(window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.price_form_error = Some(format!("{err:#}")),
                }
            },
        );
    }

    fn delete_selected_price_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_price_entry_id else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_price_entry(conn, id)?;
                list_price_entries(conn)
            },
            |this, result, window, cx| {
                this.price_delete_confirm = false;
                match result {
                    Ok(entries) => {
                        this.apply_price_entries(Ok(entries));
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete price", &err, cx),
                }
            },
        );
    }

    fn open_quotation_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quotation_editing_id = None;
        self.quotation_form_open = true;
        self.quotation_form_error = None;
        if let Some(project) = self.data.projects.items.first() {
            self.quotation_project_id.update(cx, |input, cx| {
                input.set_value(project.id.to_string(), window, cx)
            });
        }
        // Proposed in the background; filled in only if the user has not typed one meanwhile.
        self.run_db(
            window,
            cx,
            |conn| next_quotation_reference(conn),
            |this, result, window, cx| {
                let still_creating =
                    this.quotation_form_open && this.quotation_editing_id.is_none();
                let empty = this.quotation_reference.read(cx).value().trim().is_empty();
                match result {
                    Ok(reference) if still_creating && empty => {
                        this.quotation_reference
                            .update(cx, |input, cx| input.set_value(reference, window, cx));
                    }
                    Ok(_) => {}
                    Err(err) if still_creating => {
                        this.quotation_form_error =
                            Some(format!("Could not propose a reference number: {err:#}"));
                    }
                    Err(_) => {}
                }
            },
        );
    }

    fn open_quotation_edit_form(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(q) = self.data.quotations.items.iter().find(|q| q.id == id) else {
            return;
        };
        self.quotation_editing_id = Some(id);
        self.quotation_form_open = true;
        self.quotation_form_error = None;
        self.quotation_project_id.update(cx, |input, cx| {
            input.set_value(q.project_id.to_string(), window, cx)
        });
        self.quotation_reference.update(cx, |input, cx| {
            input.set_value(&q.reference_number, window, cx)
        });
        self.quotation_status.update(cx, |input, cx| {
            input.set_value(status_slug(&q.status), window, cx)
        });
        self.quotation_notes.update(cx, |input, cx| {
            input.set_value(q.notes.as_deref().unwrap_or(""), window, cx)
        });
        self.quotation_date.update(cx, |input, cx| {
            input.set_value(q.quotation_date.as_deref().unwrap_or(""), window, cx)
        });
        self.quotation_rate.update(cx, |input, cx| {
            input.set_value(q.exchange_rate_jmd.to_string(), window, cx)
        });
        self.quotation_discount.update(cx, |input, cx| {
            input.set_value(q.discount_percent.to_string(), window, cx)
        });
        self.quotation_gct.update(cx, |input, cx| {
            input.set_value(q.gct_percent.to_string(), window, cx)
        });
        self.quotation_validity.update(cx, |input, cx| {
            input.set_value(q.validity_days.to_string(), window, cx)
        });
    }

    fn clear_quotation_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.quotation_project_id,
            &self.quotation_reference,
            &self.quotation_notes,
        ] {
            input.update(cx, |input, cx| input.clean(window, cx));
        }
        self.quotation_status
            .update(cx, |input, cx| input.set_value("draft", window, cx));
        self.quotation_rate
            .update(cx, |input, cx| input.set_value("157.50", window, cx));
        self.quotation_discount
            .update(cx, |input, cx| input.set_value("0.0", window, cx));
        self.quotation_gct
            .update(cx, |input, cx| input.set_value("15.0", window, cx));
        self.quotation_validity
            .update(cx, |input, cx| input.set_value("30", window, cx));
        self.quotation_form_error = None;
    }

    fn submit_quotation_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project_id = Self::input_value(&self.quotation_project_id, cx)
            .parse::<i64>()
            .unwrap_or(0);
        let reference_number = Self::input_value(&self.quotation_reference, cx);
        if reference_number.is_empty() {
            self.quotation_form_error = Some("Reference number is required".into());
            return;
        }
        let quote = NewQuotation {
            project_id,
            reference_number,
            status: status_from_slug(&Self::input_value(&self.quotation_status, cx)),
            notes: Self::optional_input_value(&self.quotation_notes, cx),
            quotation_date: Self::optional_input_value(&self.quotation_date, cx),
            exchange_rate_jmd: Self::input_value(&self.quotation_rate, cx)
                .parse()
                .unwrap_or(157.50),
            discount_percent: Self::input_value(&self.quotation_discount, cx)
                .parse()
                .unwrap_or(0.0),
            gct_percent: Self::input_value(&self.quotation_gct, cx)
                .parse()
                .unwrap_or(15.0),
            validity_days: Self::input_value(&self.quotation_validity, cx)
                .parse()
                .unwrap_or(30),
        };
        if !self.begin_save() {
            return;
        }
        let editing_id = self.quotation_editing_id;
        self.run_db(
            window,
            cx,
            move |conn| {
                let mut quote = quote;
                if quote.project_id <= 0 {
                    quote.project_id = ensure_general_project(conn)?.id;
                }
                if let Some(id) = editing_id {
                    update_quotation(conn, id, quote)?;
                } else {
                    create_quotation(conn, quote)?;
                }
                Ok((list_quotations(conn)?, list_projects(conn)?))
            },
            |this, result, window, cx| {
                this.form_saving = false;
                match result {
                    Ok((quotations, projects)) => {
                        this.apply_quotations(Ok(quotations));
                        this.data.projects.replace(projects);
                        this.quotation_form_open = false;
                        this.quotation_editing_id = None;
                        this.clear_quotation_form(window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.quotation_form_error = Some(format!("{err:#}")),
                }
            },
        );
    }

    fn delete_selected_quotation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selected_quotation_id else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_quotation(conn, id)?;
                list_quotations(conn)
            },
            |this, result, window, cx| {
                this.quotation_delete_confirm = false;
                match result {
                    Ok(quotations) => {
                        this.apply_quotations(Ok(quotations));
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete quotation", &err, cx),
                }
            },
        );
    }

    fn apply_settings(
        &mut self,
        settings: AppSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings_currency.update(cx, |input, cx| {
            input.set_value(settings.pricebook_currency.clone(), window, cx)
        });
        self.settings_rate.update(cx, |input, cx| {
            input.set_value(settings.pricebook_usd_to_jmd_rate.clone(), window, cx)
        });
        self.settings_margin.update(cx, |input, cx| {
            input.set_value(settings.pricebook_default_margin.clone(), window, cx)
        });
        self.settings_quote_prefix.update(cx, |input, cx| {
            input.set_value(settings.quotations_prefix.clone(), window, cx)
        });
        self.settings_tax_rate.update(cx, |input, cx| {
            input.set_value(settings.quotations_tax_rate.clone(), window, cx)
        });
        self.settings_notes_template.update(cx, |input, cx| {
            input.set_value(settings.quotations_notes_template.clone(), window, cx)
        });
        self.settings_validity_days.update(cx, |input, cx| {
            input.set_value(settings.quotations_validity_days.clone(), window, cx)
        });
        self.quotation_rate.update(cx, |input, cx| {
            input.set_value(settings.pricebook_usd_to_jmd_rate, window, cx)
        });
        self.quotation_gct.update(cx, |input, cx| {
            input.set_value(settings.quotations_tax_rate, window, cx)
        });
        self.quotation_validity.update(cx, |input, cx| {
            input.set_value(settings.quotations_validity_days, window, cx)
        });
        self.price_currency.update(cx, |input, cx| {
            input.set_value(settings.pricebook_currency, window, cx)
        });
        self.price_markup.update(cx, |input, cx| {
            input.set_value(settings.pricebook_default_margin, window, cx)
        });
    }

    fn submit_settings_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let settings = AppSettings {
            pricebook_currency: Self::input_value(&self.settings_currency, cx),
            pricebook_usd_to_jmd_rate: Self::input_value(&self.settings_rate, cx),
            pricebook_default_margin: Self::input_value(&self.settings_margin, cx),
            quotations_prefix: Self::input_value(&self.settings_quote_prefix, cx),
            quotations_tax_rate: Self::input_value(&self.settings_tax_rate, cx),
            quotations_notes_template: Self::input_value(&self.settings_notes_template, cx),
            quotations_validity_days: Self::input_value(&self.settings_validity_days, cx),
        };
        if settings.pricebook_currency.is_empty()
            || settings
                .pricebook_usd_to_jmd_rate
                .parse::<f64>()
                .unwrap_or(0.0)
                <= 0.0
            || settings
                .pricebook_default_margin
                .parse::<f64>()
                .unwrap_or(-1.0)
                < 0.0
            || settings.quotations_tax_rate.parse::<f64>().unwrap_or(-1.0) < 0.0
            || settings
                .quotations_validity_days
                .parse::<i64>()
                .unwrap_or(0)
                <= 0
        {
            self.settings_form_error = Some(
                "Currency, positive exchange rate, non-negative margin/tax, and positive validity are required".into(),
            );
            return;
        }
        if !self.begin_save() {
            return;
        }
        self.settings_form_error = None;
        self.run_db(
            window,
            cx,
            move |conn| {
                save_app_settings(conn, &settings)?;
                load_app_settings(conn)
            },
            |this, result, window, cx| {
                this.form_saving = false;
                match result {
                    Ok(settings) => {
                        this.apply_settings(settings, window, cx);
                        window.push_notification(Notification::success("Settings saved."), cx);
                    }
                    Err(err) => this.settings_form_error = Some(format!("{err:#}")),
                }
            },
        );
    }

    fn open_supplier_form(&mut self) {
        self.supplier_editing_id = None;
        self.supplier_form_open = true;
        self.supplier_form_error = None;
    }

    fn open_supplier_edit_form(
        &mut self,
        supplier_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(supplier) = self
            .data
            .suppliers
            .items
            .iter()
            .find(|supplier| supplier.id == supplier_id)
        else {
            return;
        };

        self.supplier_editing_id = Some(supplier_id);
        self.supplier_form_open = true;
        self.supplier_form_error = None;
        self.supplier_name
            .update(cx, |input, cx| input.set_value(&supplier.name, window, cx));
        self.supplier_contact.update(cx, |input, cx| {
            input.set_value(supplier.contact_person.as_deref().unwrap_or(""), window, cx)
        });
        self.supplier_email.update(cx, |input, cx| {
            input.set_value(supplier.email.as_deref().unwrap_or(""), window, cx)
        });
        self.supplier_phone.update(cx, |input, cx| {
            input.set_value(supplier.phone.as_deref().unwrap_or(""), window, cx)
        });
        self.supplier_notes.update(cx, |input, cx| {
            input.set_value(supplier.notes.as_deref().unwrap_or(""), window, cx)
        });
    }
}

/// Whether a stock form adds or removes stock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StockDirection {
    Receive,
    Withdraw,
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let shell = div()
            .relative()
            .flex()
            .size_full()
            .bg(theme.window_fill())
            .text_color(theme.foreground);

        if let Some(error) = &self.startup_error {
            return shell
                .child(startup_error_screen(theme, error))
                .into_any_element();
        }

        let session = self.session.clone().filter(|_| self.auth_gate().is_none());
        let Some(user) = session else {
            return shell
                .child(auth_screen(
                    theme,
                    &self.auth,
                    self.legacy_import.as_ref(),
                    cx,
                ))
                .when_some(
                    ComponentRoot::render_notification_layer(window, cx),
                    |this, layer| this.child(layer),
                )
                .into_any_element();
        };

        let compact = window.viewport_size().width < px(1100.);
        let selected = self.state.selected_section;
        let supplier_filter = self.supplier_filter.read(cx).value().to_string();
        let collapsed = self.state.sidebar_collapsed;
        let saving = self.form_saving;

        shell
            .child(
                div()
                    .relative()
                    .flex()
                    .size_full()
                    .bg(theme.main_bg)
                    .child(sidebar(theme, selected, collapsed, &user, cx))
                    .child(main_content(
                        theme,
                        &self.state,
                        &self.data,
                        &user,
                        self.selected_supplier_id,
                        self.selected_product_id,
                        self.selected_price_entry_id,
                        self.selected_quotation_id,
                        &supplier_filter,
                        &self.supplier_filter,
                        self.supplier_sort_ascending,
                        self.supplier_delete_confirm,
                        self.product_delete_confirm,
                        self.price_delete_confirm,
                        self.quotation_delete_confirm,
                        &self.settings_currency,
                        &self.settings_rate,
                        &self.settings_margin,
                        &self.settings_quote_prefix,
                        &self.settings_tax_rate,
                        &self.settings_validity_days,
                        &self.settings_notes_template,
                        self.settings_form_error.as_deref(),
                        saving,
                        compact,
                        cx,
                    ))
                    .when(self.product_form_open, |this| {
                        this.child(product_form_overlay(
                            theme,
                            &self.product_sku,
                            &self.product_name,
                            &self.product_category,
                            &self.product_unit,
                            &self.product_min_stock,
                            &self.product_description,
                            &self.product_model,
                            &self.product_part,
                            &self.product_duty,
                            &self.product_replacement,
                            &self.product_notes,
                            self.product_form_error.as_deref(),
                            self.product_editing_id,
                            saving,
                            cx,
                        ))
                    })
                    .when(self.stock_form_open, |this| {
                        this.child(stock_form_overlay(
                            theme,
                            &self.stock_quantity,
                            &self.stock_unit_cost,
                            &self.stock_supplier,
                            &self.stock_invoice,
                            &self.stock_notes,
                            if self.stock_withdraw_mode {
                                StockDirection::Withdraw
                            } else {
                                StockDirection::Receive
                            },
                            self.stock_form_error.as_deref(),
                            saving,
                            cx,
                        ))
                    })
                    .when(self.price_form_open, |this| {
                        this.child(price_form_overlay(
                            theme,
                            &self.price_product_id,
                            &self.price_quantity,
                            &self.price_cost,
                            &self.price_markup,
                            &self.price_effective_date,
                            &self.price_currency,
                            &self.price_notes,
                            self.price_form_error.as_deref(),
                            self.price_editing_id,
                            saving,
                            cx,
                        ))
                    })
                    .when(self.quotation_form_open, |this| {
                        this.child(quotation_form_overlay(
                            theme,
                            &self.quotation_project_id,
                            &self.quotation_reference,
                            &self.quotation_status,
                            &self.quotation_notes,
                            &self.quotation_date,
                            &self.quotation_rate,
                            &self.quotation_discount,
                            &self.quotation_gct,
                            &self.quotation_validity,
                            self.quotation_form_error.as_deref(),
                            self.quotation_editing_id,
                            saving,
                            cx,
                        ))
                    })
                    .when(self.supplier_form_open, |this| {
                        this.child(supplier_form_overlay(
                            theme,
                            &self.supplier_name,
                            &self.supplier_contact,
                            &self.supplier_email,
                            &self.supplier_phone,
                            &self.supplier_notes,
                            self.supplier_form_error.as_deref(),
                            self.supplier_editing_id,
                            saving,
                            cx,
                        ))
                    })
                    .when_some(
                        ComponentRoot::render_sheet_layer(window, cx),
                        |this, layer| this.child(layer),
                    )
                    .when_some(
                        ComponentRoot::render_notification_layer(window, cx),
                        |this, layer| this.child(layer),
                    ),
            )
            .into_any_element()
    }
}

fn startup_error_screen(theme: Theme, error: &str) -> impl IntoElement {
    div()
        .flex()
        .size_full()
        .items_center()
        .justify_center()
        .child(
            v_flex()
                .w(px(520.))
                .gap_3()
                .p(px(24.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.bright_red)
                .bg(theme.surface_raised)
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .text_color(theme.bright_red)
                        .child(Icon::new(IconName::TriangleAlert))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("VASSL Tools could not open its database"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_strong)
                        .child(
                            "Nothing was changed. Check that the disk is not full and that the \
                             data folder is writable, then restart the app.",
                        ),
                )
                .child(
                    div()
                        .p(px(10.))
                        .rounded(px(10.))
                        .bg(theme.main_bg)
                        .text_size(px(12.))
                        .text_color(theme.foreground)
                        .child(error.to_owned()),
                ),
        )
}

fn product_form_overlay(
    theme: Theme,
    sku: &Entity<InputState>,
    name: &Entity<InputState>,
    category: &Entity<InputState>,
    unit: &Entity<InputState>,
    min_stock: &Entity<InputState>,
    description: &Entity<InputState>,
    model: &Entity<InputState>,
    part: &Entity<InputState>,
    duty: &Entity<InputState>,
    replacement: &Entity<InputState>,
    notes: &Entity<InputState>,
    error: Option<&str>,
    editing_id: Option<i64>,
    saving: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000080))
        .child(
            v_flex()
                .w(px(520.))
                .h(relative(0.9))
                .overflow_y_scrollbar()
                .gap_4()
                .p(px(20.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface_raised)
                .child(
                    h_flex()
                        .items_center()
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.bright_white)
                                        .child(if editing_id.is_some() { "Edit product" } else { "New product" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(theme.muted_strong)
                                        .child("Product records drive inventory, quotations, and price history."),
                                ),
                        )
                        .child(div().flex_1())
                        .child(
                            ComponentButton::new("close-product-form")
                                .ghost()
                                .label("Close")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.product_form_open = false;
                                    this.product_form_error = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    v_form()
                        .child(
                            field()
                                .label("SKU")
                                .description("Generated from model/part number or product name when left blank.")
                                .child(Input::new(sku)),
                        )
                        .child(field().label("Name").required(true).child(Input::new(name)))
                        .child(field().label("Category").child(Input::new(category)))
                        .child(
                            field()
                                .label("Unit")
                                .description("Optional; defaults to pcs.")
                                .child(Input::new(unit)),
                        )
                        .child(field().label("Minimum stock").required(true).child(Input::new(min_stock)))
                        .child(field().label("Description").child(Input::new(description)))
                        .child(field().label("Model number").child(Input::new(model)))
                        .child(field().label("Part number").child(Input::new(part)))
                        .child(field().label("Duty percent").child(Input::new(duty)))
                        .child(field().label("Replacement").child(Input::new(replacement)))
                        .child(field().label("Notes").child(Input::new(notes))),
                )
                .when_some(error, |this, error| this.child(Tag::danger().outline().rounded_full().child(error.to_string())))
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            ComponentButton::new("cancel-product-form")
                                .secondary()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.product_form_open = false;
                                    this.product_form_error = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            ComponentButton::new("save-product-form")
                                .primary()
                                .loading(saving)
                                .disabled(saving)
                                .label(if editing_id.is_some() { "Save product" } else { "Create product" })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_product_form(window, cx);
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

fn stock_form_overlay(
    theme: Theme,
    quantity: &Entity<InputState>,
    unit_cost: &Entity<InputState>,
    supplier: &Entity<InputState>,
    invoice: &Entity<InputState>,
    notes: &Entity<InputState>,
    direction: StockDirection,
    error: Option<&str>,
    saving: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let withdraw = direction == StockDirection::Withdraw;
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000080))
        .child(
            v_flex()
                .w(px(480.))
                .h(relative(0.9))
                .overflow_y_scrollbar()
                .gap_4()
                .p(px(20.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface_raised)
                .child(
                    h_flex()
                        .items_center()
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.bright_white)
                                        .child(if withdraw { "Withdraw stock" } else { "New stock entry" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(theme.muted_strong)
                                        .child("Stock entries preserve quantity movement, acquisition cost, and audit history."),
                                ),
                        )
                        .child(div().flex_1())
                        .child(
                            ComponentButton::new("close-stock-form")
                                .ghost()
                                .label("Close")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.stock_form_open = false;
                                    this.stock_form_error = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    v_form()
                        .child(field().label("Quantity").required(true).child(Input::new(quantity)))
                        .child(field().label("Unit cost USD").required(true).child(Input::new(unit_cost)))
                        .child(field().label("Supplier").child(Input::new(supplier)))
                        .child(field().label("Invoice ref").child(Input::new(invoice)))
                        .child(field().label("Notes").child(Input::new(notes))),
                )
                .when_some(error, |this, error| this.child(Tag::danger().outline().rounded_full().child(error.to_string())))
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            ComponentButton::new("cancel-stock-form")
                                .secondary()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.stock_form_open = false;
                                    this.stock_form_error = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            ComponentButton::new("save-stock-form")
                                .primary()
                                .loading(saving)
                                .disabled(saving)
                                .label(if withdraw { "Withdraw" } else { "Add stock" })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_stock_form(window, cx);
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

fn price_form_overlay(
    theme: Theme,
    product_id: &Entity<InputState>,
    quantity: &Entity<InputState>,
    cost: &Entity<InputState>,
    markup: &Entity<InputState>,
    effective_date: &Entity<InputState>,
    currency: &Entity<InputState>,
    notes: &Entity<InputState>,
    error: Option<&str>,
    editing_id: Option<i64>,
    saving: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000080))
        .child(
            v_flex()
                .w(px(500.))
                .h(relative(0.9))
                .overflow_y_scrollbar()
                .gap_4()
                .p(px(20.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface_raised)
                .child(form_header(
                    theme,
                    if editing_id.is_some() { "Edit price entry" } else { "New price entry" },
                    "Matches the old price book: product, quantity, cost, duty-derived selling price, markup, effective date, currency.",
                    "close-price-form",
                    cx.listener(|this, _, _, cx| {
                        this.price_form_open = false;
                        this.price_form_error = None;
                        cx.notify();
                    }),
                ))
                .child(
                    v_form()
                        .child(field().label("Product ID").required(true).child(Input::new(product_id)))
                        .child(field().label("Quantity").required(true).child(Input::new(quantity)))
                        .child(field().label("Cost price USD").required(true).child(Input::new(cost)))
                        .child(field().label("Markup percent").required(true).child(Input::new(markup)))
                        .child(field().label("Effective date").required(true).child(Input::new(effective_date)))
                        .child(field().label("Currency").child(Input::new(currency)))
                        .child(field().label("Notes").child(Input::new(notes))),
                )
                .when_some(error, |this, error| this.child(Tag::danger().outline().rounded_full().child(error.to_string())))
                .child(form_actions(
                    "cancel-price-form",
                    "save-price-form",
                    if editing_id.is_some() { "Save price" } else { "Create price" },
                    saving,
                    cx.listener(|this, _, _, cx| {
                        this.price_form_open = false;
                        this.price_form_error = None;
                        cx.notify();
                    }),
                    cx.listener(|this, _, window, cx| {
                        this.submit_price_form(window, cx);
                        cx.notify();
                    }),
                )),
        )
}

fn quotation_form_overlay(
    theme: Theme,
    project_id: &Entity<InputState>,
    reference: &Entity<InputState>,
    status: &Entity<InputState>,
    notes: &Entity<InputState>,
    quote_date: &Entity<InputState>,
    rate: &Entity<InputState>,
    discount: &Entity<InputState>,
    gct: &Entity<InputState>,
    validity: &Entity<InputState>,
    error: Option<&str>,
    editing_id: Option<i64>,
    saving: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000080))
        .child(
            v_flex()
                .w(px(540.))
                .h(relative(0.9))
                .overflow_y_scrollbar()
                .gap_4()
                .p(px(20.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface_raised)
                .child(form_header(
                    theme,
                    if editing_id.is_some() { "Edit quotation" } else { "New quotation" },
                    "Project, reference, status, date, exchange rate, discount, GCT and validity. The creator is recorded from your sign-in.",
                    "close-quotation-form",
                    cx.listener(|this, _, _, cx| {
                        this.quotation_form_open = false;
                        this.quotation_form_error = None;
                        cx.notify();
                    }),
                ))
                .child(
                    v_form()
                        .child(field().label("Project ID").description("Leave blank to use/create a General quotation project.").child(Input::new(project_id)))
                        .child(field().label("Reference number").required(true).child(Input::new(reference)))
                        .child(field().label("Status").description("draft, sent, accepted, rejected").child(Input::new(status)))
                        .child(field().label("Quotation date").child(Input::new(quote_date)))
                        .child(field().label("Exchange rate JMD").child(Input::new(rate)))
                        .child(field().label("Discount percent").child(Input::new(discount)))
                        .child(field().label("GCT percent").child(Input::new(gct)))
                        .child(field().label("Validity days").child(Input::new(validity)))
                        .child(field().label("Notes").child(Input::new(notes))),
                )
                .when_some(error, |this, error| this.child(Tag::danger().outline().rounded_full().child(error.to_string())))
                .child(form_actions(
                    "cancel-quotation-form",
                    "save-quotation-form",
                    if editing_id.is_some() { "Save quotation" } else { "Create quotation" },
                    saving,
                    cx.listener(|this, _, _, cx| {
                        this.quotation_form_open = false;
                        this.quotation_form_error = None;
                        cx.notify();
                    }),
                    cx.listener(|this, _, window, cx| {
                        this.submit_quotation_form(window, cx);
                        cx.notify();
                    }),
                )),
        )
}

fn form_header(
    theme: Theme,
    title: &'static str,
    subtitle: &'static str,
    close_id: &'static str,
    on_close: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    h_flex()
        .items_center()
        .child(
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_strong)
                        .child(subtitle),
                ),
        )
        .child(div().flex_1())
        .child(
            ComponentButton::new(close_id)
                .ghost()
                .label("Close")
                .on_click(on_close),
        )
}

fn form_actions(
    cancel_id: &'static str,
    save_id: &'static str,
    save_label: &'static str,
    saving: bool,
    on_cancel: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_save: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    h_flex()
        .justify_end()
        .gap_2()
        .child(
            ComponentButton::new(cancel_id)
                .secondary()
                .label("Cancel")
                .on_click(on_cancel),
        )
        .child(
            ComponentButton::new(save_id)
                .primary()
                .loading(saving)
                .disabled(saving)
                .label(save_label)
                .on_click(on_save),
        )
}

fn supplier_form_overlay(
    theme: Theme,
    name: &Entity<InputState>,
    contact: &Entity<InputState>,
    email: &Entity<InputState>,
    phone: &Entity<InputState>,
    notes: &Entity<InputState>,
    error: Option<&str>,
    editing_id: Option<i64>,
    saving: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000080))
        .child(
            v_flex()
                .w(px(480.))
                .h(relative(0.9))
                .overflow_y_scrollbar()
                .gap_4()
                .p(px(20.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface_raised)
                .child(
                    h_flex()
                        .items_center()
                        .child(
                            v_flex()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.bright_white)
                                        .child(if editing_id.is_some() { "Edit supplier" } else { "New supplier" }),
                                )
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(theme.muted_strong)
                                        .child("Create a supplier profile for pricebook and inventory workflows."),
                                ),
                        )
                        .child(div().flex_1())
                        .child(
                            ComponentButton::new("close-supplier-form")
                                .ghost()
                                .label("Close")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.supplier_form_open = false;
                                    this.supplier_form_error = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    v_form()
                        .child(field().label("Name").required(true).child(Input::new(name)))
                        .child(field().label("Contact").child(Input::new(contact)))
                        .child(field().label("Email").child(Input::new(email)))
                        .child(field().label("Phone").child(Input::new(phone)))
                        .child(field().label("Notes").child(Input::new(notes))),
                )
                .when_some(error, |this, error| {
                    this.child(Tag::danger().outline().rounded_full().child(error.to_string()))
                })
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            ComponentButton::new("cancel-supplier-form")
                                .secondary()
                                .label("Cancel")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.supplier_form_open = false;
                                    this.supplier_form_error = None;
                                    cx.notify();
                                })),
                        )
                        .child(
                            ComponentButton::new("save-supplier-form")
                                .primary()
                                .loading(saving)
                                .disabled(saving)
                                .label(if editing_id.is_some() { "Save supplier" } else { "Create supplier" })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_supplier_form(window, cx);
                                    cx.notify();
                                })),
                        ),
                ),
        )
}

fn section_icon(section: Section) -> IconName {
    match section {
        Section::Home => IconName::LayoutDashboard,
        Section::Inventory => IconName::FolderOpen,
        Section::Pricebook => IconName::BookOpen,
        Section::Quotations => IconName::FileText,
        Section::Suppliers => IconName::Building2,
        Section::Settings => IconName::Settings,
    }
}

fn primary_action(section: Section) -> &'static str {
    match section {
        Section::Home => "Open command center",
        Section::Inventory => "New product",
        Section::Pricebook => "New price entry",
        Section::Quotations => "New quotation",
        Section::Suppliers => "New supplier",
        Section::Settings => "Save preferences",
    }
}

fn top_bar(theme: Theme) -> impl IntoElement {
    div()
        .h(px(58.))
        .flex()
        .items_center()
        .gap_3()
        .px(px(24.))
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .h(px(34.))
                .w(px(360.))
                .px(px(11.))
                .rounded(px(11.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .text_color(theme.muted_strong)
                .text_size(px(13.))
                .child(Icon::new(IconName::Search).size(px(15.)))
                .child(div().flex_1().child("Search modules, products, quotes…"))
                .child(
                    div()
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(5.))
                        .border_1()
                        .border_color(theme.border)
                        .text_size(px(10.))
                        .text_color(theme.muted)
                        .child("Ctrl P"),
                ),
        )
        .child(div().flex_1())
        .child(Tag::success().outline().rounded_full().child("SQLite WAL"))
        .child(
            Tag::info()
                .outline()
                .rounded_full()
                .child("Non-blocking IO"),
        )
}

fn status_bar(
    _theme: Theme,
    section: Section,
    latest_audit: Option<&AuditEntry>,
) -> impl IntoElement {
    let audit_label = latest_audit
        .map(|audit| {
            format!(
                "Last audit: {} {} #{}",
                audit.action, audit.table_name, audit.record_id
            )
        })
        .unwrap_or_else(|| "Last audit: no activity yet".into());

    StatusBar::new()
        .left(
            h_flex()
                .gap_2()
                .child(Icon::new(IconName::HardDrive).size(px(14.)))
                .child("Ready"),
        )
        .child(format!("{} workspace", section.label()))
        .right(audit_label)
}

struct ViewMetric {
    label: String,
    value: String,
    detail: String,
}

fn metric(
    label: impl Into<String>,
    value: impl Into<String>,
    detail: impl Into<String>,
) -> ViewMetric {
    ViewMetric {
        label: label.into(),
        value: value.into(),
        detail: detail.into(),
    }
}

fn section_metrics(state: &AppState, section: Section, data: &Workspace) -> Vec<ViewMetric> {
    let suppliers = &data.suppliers.items;
    let products = &data.products.items;
    let suppliers_loading = data.suppliers.loading;
    let products_loading = data.products.loading;
    if section == Section::Suppliers {
        let contacts = suppliers
            .iter()
            .filter(|supplier| supplier.contact_person.is_some())
            .count();
        let emails = suppliers
            .iter()
            .filter(|supplier| supplier.email.is_some())
            .count();
        return vec![
            metric(
                "Suppliers",
                suppliers.len().to_string(),
                if suppliers_loading {
                    "loading from database"
                } else {
                    "stored in SQLite"
                },
            ),
            metric(
                "Contacts",
                contacts.to_string(),
                "supplier profiles with contact person",
            ),
            metric(
                "Email coverage",
                emails.to_string(),
                "profiles with email addresses",
            ),
            metric("Database mode", "WAL", state.db_status),
        ];
    }

    if section == Section::Inventory {
        let categories = products
            .iter()
            .filter_map(|product| product.category.as_deref())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let eol = products
            .iter()
            .filter(|product| product.end_of_life)
            .count();
        return vec![
            metric(
                "Products",
                products.len().to_string(),
                if products_loading {
                    "loading from database"
                } else {
                    "stored in SQLite"
                },
            ),
            metric(
                "Categories",
                categories.to_string(),
                "unique product categories",
            ),
            metric(
                "End of life",
                eol.to_string(),
                "products flagged for replacement",
            ),
            metric("Database mode", "WAL", state.db_status),
        ];
    }

    state
        .metrics()
        .into_iter()
        .map(|item| metric(item.label, item.value, item.detail))
        .collect()
}

fn sidebar(
    theme: Theme,
    selected: Section,
    collapsed: bool,
    user: &AuthUser,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let role = if user.is_admin {
        "Administrator"
    } else {
        "Staff"
    };
    Sidebar::new("main-sidebar")
        .w(px(260.))
        .border_r_1()
        .border_color(theme.border)
        .bg(theme.sidebar_bg)
        .collapsible(SidebarCollapsible::Icon)
        .collapsed(collapsed)
        .header(
            SidebarHeader::new().child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(34.))
                            .rounded(px(10.))
                            .bg(theme.surface_raised)
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.bright_white)
                            .child("V"),
                    )
                    .when(!collapsed, |this| {
                        this.child(
                            v_flex()
                                .min_w_0()
                                .gap_0()
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.bright_white)
                                        .child("VASSL Tools"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.muted_strong)
                                        .child("Operations command center"),
                                ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        SidebarToggleButton::new()
                            .collapsed(collapsed)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.toggle_sidebar();
                                cx.notify();
                            })),
                    ),
            ),
        )
        .child(
            SidebarMenu::new().children(Section::visible_to(user).map(|section| {
                SidebarMenuItem::new(section.label())
                    .icon(section_icon(section))
                    .active(section == selected)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.state.select(section);
                        cx.notify();
                    }))
            })),
        )
        .footer(
            SidebarFooter::new().child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::CircleUser).size(px(15.)))
                            .when(!collapsed, |this| {
                                this.child(
                                    v_flex()
                                        .min_w_0()
                                        .gap_0()
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(theme.bright_white)
                                                .child(user.username.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(theme.muted)
                                                .child(role),
                                        ),
                                )
                            }),
                    )
                    .when(!collapsed, |this| {
                        this.child(
                            h_flex()
                                .gap_1()
                                .child(
                                    ComponentButton::new("change-password")
                                        .ghost()
                                        .small()
                                        .label("Password")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_password_change(window, cx);
                                        })),
                                )
                                .child(
                                    ComponentButton::new("sign-out")
                                        .ghost()
                                        .small()
                                        .icon(IconName::ArrowLeft)
                                        .label("Sign out")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.sign_out(window, cx);
                                        })),
                                ),
                        )
                    }),
            ),
        )
}

fn main_content(
    theme: Theme,
    state: &AppState,
    data: &Workspace,
    user: &AuthUser,
    selected_supplier_id: Option<i64>,
    selected_product_id: Option<i64>,
    selected_price_entry_id: Option<i64>,
    selected_quotation_id: Option<i64>,
    supplier_filter: &str,
    supplier_filter_input: &Entity<InputState>,
    supplier_sort_ascending: bool,
    supplier_delete_confirm: bool,
    product_delete_confirm: bool,
    price_delete_confirm: bool,
    quotation_delete_confirm: bool,
    settings_currency: &Entity<InputState>,
    settings_rate: &Entity<InputState>,
    settings_margin: &Entity<InputState>,
    settings_quote_prefix: &Entity<InputState>,
    settings_tax_rate: &Entity<InputState>,
    settings_validity_days: &Entity<InputState>,
    settings_notes_template: &Entity<InputState>,
    settings_error: Option<&str>,
    saving: bool,
    compact: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let section = state.selected_section;
    let title: SharedString = section.label().into();
    let subtitle: SharedString = section.description().into();

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(top_bar(theme))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap_4()
                .p(px(24.))
                .overflow_y_scrollbar()
                .child(
                    div()
                        .flex()
                        .items_end()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(
                                    div()
                                        .text_size(px(30.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.bright_white)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .text_color(theme.muted_strong)
                                        .child(subtitle),
                                ),
                        )
                        .child(
                            ComponentButton::new("primary-action")
                                .info()
                                .icon(IconName::Plus)
                                .label(primary_action(section))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    if section == Section::Suppliers {
                                        this.open_supplier_form();
                                    } else if section == Section::Inventory {
                                        this.open_product_form();
                                    } else if section == Section::Pricebook {
                                        this.open_price_form(window, cx);
                                    } else if section == Section::Quotations {
                                        this.open_quotation_form(window, cx);
                                    } else if section == Section::Settings {
                                        this.submit_settings_form(window, cx);
                                    } else {
                                        this.state.record_launch();
                                    }
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div().grid().grid_cols(4).gap_3().children(
                        section_metrics(state, section, data)
                            .into_iter()
                            .map(|metric| {
                                MetricCard::new(metric.label, metric.value, metric.detail)
                                    .theme(theme)
                            }),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .gap_4()
                        .child(workbench_panel(
                            theme,
                            section,
                            data,
                            user,
                            selected_supplier_id,
                            selected_product_id,
                            selected_price_entry_id,
                            selected_quotation_id,
                            supplier_filter,
                            supplier_filter_input,
                            supplier_sort_ascending,
                            settings_currency,
                            settings_rate,
                            settings_margin,
                            settings_quote_prefix,
                            settings_tax_rate,
                            settings_validity_days,
                            settings_notes_template,
                            settings_error,
                            saving,
                            compact,
                            cx,
                        ))
                        .when(!compact, |this| {
                            this.child(detail_panel(
                                theme,
                                state,
                                section,
                                data,
                                user,
                                selected_supplier_id,
                                selected_product_id,
                                selected_price_entry_id,
                                selected_quotation_id,
                                supplier_delete_confirm,
                                product_delete_confirm,
                                price_delete_confirm,
                                quotation_delete_confirm,
                                cx,
                            ))
                        }),
                ),
        )
        .child(status_bar(theme, section, data.latest_audit.as_ref()))
}

fn workbench_panel(
    theme: Theme,
    section: Section,
    data: &Workspace,
    user: &AuthUser,
    selected_supplier_id: Option<i64>,
    selected_product_id: Option<i64>,
    selected_price_entry_id: Option<i64>,
    selected_quotation_id: Option<i64>,
    supplier_filter: &str,
    supplier_filter_input: &Entity<InputState>,
    supplier_sort_ascending: bool,
    settings_currency: &Entity<InputState>,
    settings_rate: &Entity<InputState>,
    settings_margin: &Entity<InputState>,
    settings_quote_prefix: &Entity<InputState>,
    settings_tax_rate: &Entity<InputState>,
    settings_validity_days: &Entity<InputState>,
    settings_notes_template: &Entity<InputState>,
    settings_error: Option<&str>,
    saving: bool,
    compact: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_3()
        .p(px(18.))
        .rounded(px(20.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface_raised)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(Icon::new(section_icon(section)).size(px(16.)))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child("Workspace"),
                )
                .child(div().flex_1())
                .when(section == Section::Inventory, |this| {
                    this.child(
                        ComponentButton::new("inventory-stock-entry")
                            .secondary()
                            .label("New stock entry")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_stock_form(StockDirection::Receive);
                                cx.notify();
                            })),
                    )
                    .child(
                        ComponentButton::new("inventory-withdraw-stock")
                            .ghost()
                            .label("Withdraw stock")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_stock_form(StockDirection::Withdraw);
                                cx.notify();
                            })),
                    )
                })
                .when(section == Section::Suppliers, |this| {
                    this.child(
                        div()
                            .w(px(220.))
                            .child(Input::new(supplier_filter_input).prefix(IconName::Search)),
                    )
                    .child(
                        ComponentButton::new("sort-workspace")
                            .ghost()
                            .label(if supplier_sort_ascending {
                                "Sort A-Z"
                            } else {
                                "Sort Z-A"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.supplier_sort_ascending = !this.supplier_sort_ascending;
                                cx.notify();
                            })),
                    )
                })
                .when(section == Section::Settings, |this| {
                    this.child(
                        ComponentButton::new("settings-save-inline")
                            .primary()
                            .label("Save settings")
                            .loading(saving)
                            .disabled(saving)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.submit_settings_form(window, cx);
                                cx.notify();
                            })),
                    )
                })
                .when(
                    section != Section::Suppliers && section != Section::Settings,
                    |this| {
                        this.child(
                            ComponentButton::new("filter-workspace")
                                .ghost()
                                .label("Filter"),
                        )
                        .child(ComponentButton::new("sort-workspace").ghost().label("Sort"))
                    },
                ),
        )
        .child(
            div()
                .grid()
                .grid_cols(3)
                .gap_3()
                .child(summary_tile(
                    theme,
                    "Primary view",
                    primary_view_name(section),
                ))
                .child(summary_tile(
                    theme,
                    "Create action",
                    primary_action(section),
                ))
                .child(summary_tile(theme, "Persistence", "Background DB worker")),
        )
        .when(section == Section::Settings, |this| {
            this.child(settings_workspace_content(
                theme,
                user,
                settings_currency,
                settings_rate,
                settings_margin,
                settings_quote_prefix,
                settings_tax_rate,
                settings_validity_days,
                settings_notes_template,
                settings_error,
            ))
        })
        .when(section != Section::Settings, |this| {
            this.child(workspace_table(
                theme,
                section,
                data,
                selected_supplier_id,
                selected_product_id,
                selected_price_entry_id,
                selected_quotation_id,
                supplier_filter,
                supplier_sort_ascending,
                compact,
                cx,
            ))
        })
}

fn settings_workspace_content(
    theme: Theme,
    user: &AuthUser,
    currency: &Entity<InputState>,
    rate: &Entity<InputState>,
    margin: &Entity<InputState>,
    quote_prefix: &Entity<InputState>,
    tax_rate: &Entity<InputState>,
    validity_days: &Entity<InputState>,
    notes_template: &Entity<InputState>,
    error: Option<&str>,
) -> impl IntoElement {
    v_flex()
        .gap_4()
        .child(
            div()
                .grid()
                .grid_cols(2)
                .gap_4()
                .child(
                    v_flex()
                        .gap_3()
                        .p(px(16.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.surface)
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.bright_white)
                                .child("General"),
                        )
                        .child(detail_line(theme, "Signed in as", &user.username))
                        .child(detail_line(
                            theme,
                            "Role",
                            if user.is_admin {
                                "Administrator"
                            } else {
                                "Staff"
                            },
                        ))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_strong)
                                .child("Every change you make is recorded under this account in the audit log."),
                        ),
                )
                .child(
                    v_flex()
                        .gap_3()
                        .p(px(16.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.surface)
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.bright_white)
                                .child("Price book defaults"),
                        )
                        .child(
                            v_form()
                                .child(
                                    field()
                                        .label("Currency")
                                        .required(true)
                                        .child(Input::new(currency)),
                                )
                                .child(
                                    field()
                                        .label("USD to JMD rate")
                                        .required(true)
                                        .child(Input::new(rate)),
                                )
                                .child(
                                    field()
                                        .label("Default margin percent")
                                        .required(true)
                                        .child(Input::new(margin)),
                                ),
                        ),
                ),
        )
        .child(
            v_flex()
                .gap_3()
                .p(px(16.))
                .rounded(px(14.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child("Quotation defaults"),
                )
                .child(
                    v_form()
                        .child(
                            field()
                                .label("Quote number prefix")
                                .child(Input::new(quote_prefix)),
                        )
                        .child(
                            field()
                                .label("Tax / GCT percent")
                                .child(Input::new(tax_rate)),
                        )
                        .child(
                            field()
                                .label("Validity days")
                                .child(Input::new(validity_days)),
                        )
                        .child(
                            field()
                                .label("Notes template")
                                .child(Input::new(notes_template)),
                        ),
                ),
        )
        .when_some(error, |this, error| {
            this.child(
                Tag::danger()
                    .outline()
                    .rounded_full()
                    .child(error.to_string()),
            )
        })
}

#[derive(Clone)]
struct WorkRow {
    primary: String,
    secondary: String,
    amount: String,
    status: String,
    supplier_id: Option<i64>,
    product_id: Option<i64>,
    price_entry_id: Option<i64>,
    quotation_id: Option<i64>,
}

impl WorkRow {
    fn new(
        primary: impl Into<String>,
        secondary: impl Into<String>,
        amount: impl Into<String>,
        status: impl Into<String>,
    ) -> Self {
        Self {
            primary: primary.into(),
            secondary: secondary.into(),
            amount: amount.into(),
            status: status.into(),
            supplier_id: None,
            product_id: None,
            price_entry_id: None,
            quotation_id: None,
        }
    }

    fn supplier(mut self, supplier_id: i64) -> Self {
        self.supplier_id = Some(supplier_id);
        self
    }

    fn product(mut self, product_id: i64) -> Self {
        self.product_id = Some(product_id);
        self
    }

    fn price_entry(mut self, price_entry_id: i64) -> Self {
        self.price_entry_id = Some(price_entry_id);
        self
    }

    fn quotation(mut self, quotation_id: i64) -> Self {
        self.quotation_id = Some(quotation_id);
        self
    }
}

fn primary_view_name(section: Section) -> &'static str {
    match section {
        Section::Home => "Operations overview",
        Section::Inventory => "Stock list",
        Section::Pricebook => "Price table",
        Section::Quotations => "Quote pipeline",
        Section::Suppliers => "Vendor directory",
        Section::Settings => "Preferences",
    }
}

fn workspace_rows(
    section: Section,
    data: &Workspace,
    supplier_filter: &str,
    supplier_sort_ascending: bool,
) -> Vec<WorkRow> {
    let suppliers = &data.suppliers.items;
    let products = &data.products.items;
    let price_entries = &data.price_entries.items;
    let quotations = &data.quotations.items;
    if section == Section::Inventory {
        if products.is_empty() {
            return vec![WorkRow::new(
                "No products yet",
                "Add products to begin tracking stock and price history",
                "0",
                "Review",
            )];
        }

        return products
            .iter()
            .map(|product| {
                WorkRow::new(
                    product.sku.clone(),
                    format!(
                        "{}{}",
                        product.name,
                        product
                            .category
                            .as_deref()
                            .map(|category| format!(" · {category}"))
                            .unwrap_or_default()
                    ),
                    format!("min {} {}", product.min_stock_level, product.unit),
                    if product.end_of_life {
                        "Review"
                    } else {
                        "Active"
                    },
                )
                .product(product.id)
            })
            .collect();
    }

    if section == Section::Pricebook {
        if price_entries.is_empty() {
            return vec![WorkRow::new(
                "No price entries yet",
                "Create price entries from product cost, duty, markup, quantity, and currency",
                "0",
                "Review",
            )];
        }
        return price_entries
            .iter()
            .map(|entry| {
                let product = products
                    .iter()
                    .find(|product| product.id == entry.product_id)
                    .map(|product| product.name.as_str())
                    .unwrap_or("Unknown product");
                WorkRow::new(
                    product,
                    format!(
                        "qty {} · cost ${:.2} + duty ${:.2} · {}",
                        entry.quantity,
                        entry.cost_price_usd,
                        entry.duty_cost_usd,
                        entry.effective_date
                    ),
                    format!("{} {:.2}", entry.currency, entry.selling_price_usd),
                    "Current",
                )
                .price_entry(entry.id)
            })
            .collect();
    }

    if section == Section::Quotations {
        if quotations.is_empty() {
            return vec![WorkRow::new(
                "No quotations yet",
                "Create a quotation with project, exchange rate, discount, GCT, and validity",
                "0",
                "Review",
            )];
        }
        return quotations
            .iter()
            .map(|quotation| {
                WorkRow::new(
                    quotation.reference_number.clone(),
                    format!(
                        "project #{} · rate {:.2} · discount {:.1}% · GCT {:.1}%",
                        quotation.project_id,
                        quotation.exchange_rate_jmd,
                        quotation.discount_percent,
                        quotation.gct_percent
                    ),
                    format!("{} days", quotation.validity_days),
                    status_slug(&quotation.status),
                )
                .quotation(quotation.id)
            })
            .collect();
    }

    if section == Section::Suppliers && !suppliers.is_empty() {
        {
            let filter = supplier_filter.trim().to_lowercase();
            let mut suppliers = suppliers.iter().collect::<Vec<_>>();
            suppliers.sort_by(|left, right| {
                let ordering = left.name.to_lowercase().cmp(&right.name.to_lowercase());
                if supplier_sort_ascending {
                    ordering
                } else {
                    ordering.reverse()
                }
            });

            let rows = suppliers
                .into_iter()
                .filter(|supplier| {
                    filter.is_empty()
                        || supplier.name.to_lowercase().contains(&filter)
                        || supplier
                            .contact_person
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&filter)
                        || supplier
                            .email
                            .as_deref()
                            .unwrap_or_default()
                            .to_lowercase()
                            .contains(&filter)
                })
                .map(|supplier| {
                    WorkRow::new(
                        supplier.name.clone(),
                        supplier
                            .notes
                            .clone()
                            .or_else(|| supplier.email.clone())
                            .unwrap_or_else(|| "Supplier profile".into()),
                        supplier.phone.clone().unwrap_or_else(|| "—".into()),
                        "Active",
                    )
                    .supplier(supplier.id)
                })
                .collect::<Vec<_>>();

            return if rows.is_empty() {
                vec![WorkRow::new(
                    "No matching suppliers",
                    "Try a different name, contact, or email filter",
                    "0",
                    "Review",
                )]
            } else {
                rows
            };
        }
    }

    match section {
        Section::Home => vec![
            WorkRow::new("RFQ queue", "6 need price validation", "18 open", "Active"),
            WorkRow::new(
                "Inventory health",
                "Restock alerts below threshold",
                "92%",
                "Healthy",
            ),
            WorkRow::new("Audit trail", "Latest user activity", "Live", "Ready"),
        ],
        Section::Inventory => vec![
            WorkRow::new("CAM-IP-001", "IP Camera · Security", "42 pcs", "Healthy"),
            WorkRow::new("NVR-16CH", "Network recorder", "5 pcs", "Low"),
            WorkRow::new("CAT6-305M", "Cable box", "18 boxes", "Healthy"),
        ],
        Section::Pricebook => vec![WorkRow::new(
            "No price entries yet",
            "Create a price entry to begin",
            "0",
            "Review",
        )],
        Section::Quotations => vec![WorkRow::new(
            "No quotations yet",
            "Create a quotation to begin",
            "0",
            "Review",
        )],
        Section::Suppliers => vec![WorkRow::new(
            "No suppliers yet",
            "Create a supplier to begin",
            "0",
            "Review",
        )],
        Section::Settings => vec![
            WorkRow::new("Current user", "Audit-log attribution", "Required", "Ready"),
            WorkRow::new("Theme", "Dark interface default", "Dark", "Active"),
            WorkRow::new("Database", "Per-worker local file", "WAL", "Ready"),
        ],
    }
}

fn workspace_table(
    theme: Theme,
    section: Section,
    data: &Workspace,
    selected_supplier_id: Option<i64>,
    selected_product_id: Option<i64>,
    selected_price_entry_id: Option<i64>,
    selected_quotation_id: Option<i64>,
    supplier_filter: &str,
    supplier_sort_ascending: bool,
    compact: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let error = data.collection_error(section);
    let loading = data.collection_loading(section);
    let suppliers_empty = section == Section::Suppliers && data.suppliers.items.is_empty();

    div()
        .flex()
        .flex_col()
        .min_h(px(260.))
        .overflow_hidden()
        .border_1()
        .border_color(theme.border)
        .bg(theme.main_bg)
        .when_some(error, |this, error| {
            this.child(load_error_state(section, error, cx))
        })
        .when(error.is_none() && loading, |this| {
            this.child(loading_state(section))
        })
        .when(error.is_none() && !loading && suppliers_empty, |this| {
            this.child(supplier_empty_state(cx))
        })
        .when(error.is_none() && !loading && !suppliers_empty, |this| {
            this.child(workspace_data_table(
                theme,
                section,
                workspace_rows(section, data, supplier_filter, supplier_sort_ascending),
                selected_supplier_id,
                selected_product_id,
                selected_price_entry_id,
                selected_quotation_id,
                compact,
                cx,
            ))
        })
}

fn supplier_empty_state(cx: &mut Context<RootView>) -> impl IntoElement {
    Empty::new()
        .m(px(14.))
        .header(
            EmptyHeader::new()
                .media(
                    EmptyMedia::new()
                        .with_variant(EmptyMediaVariant::Icon)
                        .child(Icon::new(IconName::Building2)),
                )
                .title(EmptyTitle::new().child("No suppliers yet"))
                .description(
                    EmptyDescription::new()
                        .child("Create your first supplier to connect vendors to inventory, pricebook entries, and quotations."),
                ),
        )
        .child(
            ComponentButton::new("empty-create-supplier")
                .primary()
                .label("Create supplier")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_supplier_form();
                    cx.notify();
                })),
        )
}

fn loading_state(section: Section) -> impl IntoElement {
    Empty::new().m(px(14.)).header(
        EmptyHeader::new()
            .media(
                EmptyMedia::new()
                    .with_variant(EmptyMediaVariant::Icon)
                    .child(Icon::new(IconName::LoaderCircle)),
            )
            .title(EmptyTitle::new().child(format!("Loading {}", section.label().to_lowercase())))
            .description(EmptyDescription::new().child("Records are loading from the database.")),
    )
}

fn load_error_state(section: Section, error: &str, cx: &mut Context<RootView>) -> impl IntoElement {
    Empty::new()
        .m(px(14.))
        .header(
            EmptyHeader::new()
                .media(
                    EmptyMedia::new()
                        .with_variant(EmptyMediaVariant::Icon)
                        .child(Icon::new(IconName::TriangleAlert)),
                )
                .title(
                    EmptyTitle::new()
                        .child(format!("Could not load {}", section.label().to_lowercase())),
                )
                .description(EmptyDescription::new().child(error.to_string())),
        )
        .child(
            ComponentButton::new("retry-load")
                .secondary()
                .label("Retry")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.reload_section(section, window, cx);
                })),
        )
}

fn summary_tile(theme: Theme, label: &'static str, value: &'static str) -> impl IntoElement {
    v_flex()
        .gap_1()
        .p(px(12.))
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme.muted)
                .child(label),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.bright_white)
                .child(value),
        )
}

fn workspace_data_table(
    theme: Theme,
    section: Section,
    rows: Vec<WorkRow>,
    selected_supplier_id: Option<i64>,
    selected_product_id: Option<i64>,
    selected_price_entry_id: Option<i64>,
    selected_quotation_id: Option<i64>,
    compact: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    Table::new()
        .accessibility_label(format!("{} table", section.label()))
        .bg(theme.main_bg)
        .text_color(theme.foreground)
        .child(
            TableHeader::new().child(
                TableRow::new()
                    .bg(theme.surface)
                    .child(
                        TableHead::new()
                            .bg(theme.surface)
                            .text_color(theme.muted_strong)
                            .child(primary_view_name(section)),
                    )
                    .child(
                        TableHead::new()
                            .bg(theme.surface)
                            .text_color(theme.muted_strong)
                            .child("Value"),
                    )
                    .child(
                        TableHead::new()
                            .bg(theme.surface)
                            .text_color(theme.muted_strong)
                            .child("Status"),
                    )
                    .child(
                        TableHead::new()
                            .bg(theme.surface)
                            .text_color(theme.muted_strong)
                            .child("Action"),
                    ),
            ),
        )
        .child(TableBody::new().children(rows.into_iter().map(|row| {
            let supplier_id = row.supplier_id;
            let product_id = row.product_id;
            let price_entry_id = row.price_entry_id;
            let quotation_id = row.quotation_id;
            let selected = (section == Section::Suppliers && supplier_id == selected_supplier_id)
                || (section == Section::Inventory && product_id == selected_product_id)
                || (section == Section::Pricebook && price_entry_id == selected_price_entry_id)
                || (section == Section::Quotations && quotation_id == selected_quotation_id);
            let row_bg = if selected {
                theme.selected
            } else {
                theme.main_bg
            };
            TableRow::new()
                .bg(row_bg)
                .child(
                    TableCell::new().bg(row_bg).child(
                        v_flex()
                            .gap_1()
                            .child(div().text_color(theme.bright_white).child(row.primary))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.muted_strong)
                                    .child(row.secondary),
                            ),
                    ),
                )
                .child(
                    TableCell::new()
                        .bg(row_bg)
                        .text_color(theme.foreground)
                        .child(row.amount),
                )
                .child(TableCell::new().bg(row_bg).child(status_tag(row.status)))
                .child(TableCell::new().bg(row_bg).child(
                    match (supplier_id, product_id, price_entry_id, quotation_id) {
                        (Some(id), _, _, _) => {
                            let button = ComponentButton::new(format!("select-supplier-{id}"))
                                .label(if compact {
                                    "Details"
                                } else if selected {
                                    "Selected"
                                } else {
                                    "Select"
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.selected_supplier_id = Some(id);
                                    this.supplier_delete_confirm = false;
                                    if compact {
                                        if let Some(supplier) = this
                                            .data
                                            .suppliers
                                            .items
                                            .iter()
                                            .find(|supplier| supplier.id == id)
                                            .cloned()
                                        {
                                            let theme = this.theme;
                                            window.open_sheet_at(
                                                Placement::Right,
                                                cx,
                                                move |sheet, _, _| {
                                                    sheet
                                                        .bg(theme.surface_raised)
                                                        .border_color(theme.border)
                                                        .text_color(theme.foreground)
                                                        .title(
                                                            div()
                                                                .text_color(theme.bright_white)
                                                                .child("Supplier details"),
                                                        )
                                                        .child(supplier_sheet_content(
                                                            theme,
                                                            supplier.clone(),
                                                        ))
                                                },
                                            );
                                        }
                                    }
                                    cx.notify();
                                }));
                            if selected {
                                button.primary().into_any_element()
                            } else {
                                button.secondary().into_any_element()
                            }
                        }
                        (_, Some(id), _, _) => {
                            let button = ComponentButton::new(format!("select-product-{id}"))
                                .label(if compact {
                                    "Details"
                                } else if selected {
                                    "Selected"
                                } else {
                                    "Select"
                                })
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.selected_product_id = Some(id);
                                    this.product_delete_confirm = false;
                                    if compact {
                                        if let Some(product) = this
                                            .data
                                            .products
                                            .items
                                            .iter()
                                            .find(|product| product.id == id)
                                            .cloned()
                                        {
                                            let theme = this.theme;
                                            window.open_sheet_at(
                                                Placement::Right,
                                                cx,
                                                move |sheet, _, _| {
                                                    sheet
                                                        .bg(theme.surface_raised)
                                                        .border_color(theme.border)
                                                        .text_color(theme.foreground)
                                                        .title(
                                                            div()
                                                                .text_color(theme.bright_white)
                                                                .child("Product details"),
                                                        )
                                                        .child(product_sheet_content(
                                                            theme,
                                                            product.clone(),
                                                        ))
                                                },
                                            );
                                        }
                                    }
                                    cx.notify();
                                }));
                            if selected {
                                button.primary().into_any_element()
                            } else {
                                button.secondary().into_any_element()
                            }
                        }
                        (_, _, Some(id), _) => {
                            let button = ComponentButton::new(format!("select-price-{id}"))
                                .label(if selected { "Selected" } else { "Select" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selected_price_entry_id = Some(id);
                                    this.price_delete_confirm = false;
                                    cx.notify();
                                }));
                            if selected {
                                button.primary().into_any_element()
                            } else {
                                button.secondary().into_any_element()
                            }
                        }
                        (_, _, _, Some(id)) => {
                            let button = ComponentButton::new(format!("select-quotation-{id}"))
                                .label(if selected { "Selected" } else { "Select" })
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.selected_quotation_id = Some(id);
                                    this.quotation_delete_confirm = false;
                                    cx.notify();
                                }));
                            if selected {
                                button.primary().into_any_element()
                            } else {
                                button.secondary().into_any_element()
                            }
                        }
                        _ => div().text_color(theme.muted).child("—").into_any_element(),
                    },
                ))
        })))
}

fn status_slug(status: &QuotationStatus) -> &'static str {
    match status {
        QuotationStatus::Draft => "draft",
        QuotationStatus::Sent => "sent",
        QuotationStatus::Accepted => "accepted",
        QuotationStatus::Rejected => "rejected",
    }
}

fn status_from_slug(status: &str) -> QuotationStatus {
    match status.trim().to_ascii_lowercase().as_str() {
        "sent" => QuotationStatus::Sent,
        "accepted" => QuotationStatus::Accepted,
        "rejected" => QuotationStatus::Rejected,
        _ => QuotationStatus::Draft,
    }
}

fn status_tag(status: String) -> impl IntoElement {
    match status.as_str() {
        "Healthy" | "Ready" | "Current" | "Accepted" | "Active" => {
            Tag::success().outline().rounded_full().child(status)
        }
        "Low" | "Review" | "Draft" => Tag::warning().outline().rounded_full().child(status),
        "Sent" => Tag::info().outline().rounded_full().child(status),
        _ => Tag::secondary().outline().rounded_full().child(status),
    }
}

fn product_sheet_content(theme: Theme, product: Product) -> impl IntoElement {
    v_flex()
        .gap_3()
        .p(px(4.))
        .child(
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(product.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_strong)
                        .child(
                            product
                                .description
                                .clone()
                                .or_else(|| product.notes.clone())
                                .unwrap_or_else(|| "No product notes yet".into()),
                        ),
                ),
        )
        .child(detail_line(theme, "SKU", product.sku.as_str()))
        .child(detail_line(
            theme,
            "Category",
            product.category.as_deref().unwrap_or("—"),
        ))
        .child(detail_line(theme, "Unit", product.unit.as_str()))
        .child(detail_line(
            theme,
            "Minimum stock",
            &format!("{} {}", product.min_stock_level, product.unit),
        ))
        .child(detail_line(
            theme,
            "Model number",
            product.model_number.as_deref().unwrap_or("—"),
        ))
        .child(detail_line(
            theme,
            "Part number",
            product.part_number.as_deref().unwrap_or("—"),
        ))
        .child(detail_line(theme, "Created", product.created_at.as_str()))
}

fn supplier_sheet_content(theme: Theme, supplier: Supplier) -> impl IntoElement {
    v_flex()
        .gap_3()
        .p(px(4.))
        .child(
            v_flex()
                .gap_1()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(supplier.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_strong)
                        .child(
                            supplier
                                .notes
                                .clone()
                                .unwrap_or_else(|| "No notes yet".into()),
                        ),
                ),
        )
        .child(detail_line(
            theme,
            "Contact",
            supplier.contact_person.as_deref().unwrap_or("—"),
        ))
        .child(detail_line(
            theme,
            "Email",
            supplier.email.as_deref().unwrap_or("—"),
        ))
        .child(detail_line(
            theme,
            "Phone",
            supplier.phone.as_deref().unwrap_or("—"),
        ))
        .child(detail_line(theme, "Created", supplier.created_at.as_str()))
}

fn detail_panel(
    theme: Theme,
    state: &AppState,
    section: Section,
    data: &Workspace,
    user: &AuthUser,
    selected_supplier_id: Option<i64>,
    selected_product_id: Option<i64>,
    selected_price_entry_id: Option<i64>,
    selected_quotation_id: Option<i64>,
    supplier_delete_confirm: bool,
    product_delete_confirm: bool,
    price_delete_confirm: bool,
    quotation_delete_confirm: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let selected_supplier = data
        .suppliers
        .find(|supplier| Some(supplier.id) == selected_supplier_id);
    let selected_product = data
        .products
        .find(|product| Some(product.id) == selected_product_id);
    let selected_price = data
        .price_entries
        .find(|entry| Some(entry.id) == selected_price_entry_id);
    let selected_quotation = data
        .quotations
        .find(|quotation| Some(quotation.id) == selected_quotation_id);

    div()
        .flex()
        .flex_col()
        .w(px(340.))
        .gap_3()
        .p(px(20.))
        .rounded(px(20.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(
            h_flex()
                .items_center()
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(theme.bright_white)
                        .child("Detail panel"),
                )
                .child(div().flex_1())
                .child(Tag::info().outline().rounded_full().child(
                    if section == Section::Suppliers {
                        "Live"
                    } else {
                        "Preview"
                    },
                )),
        )
        .when(section == Section::Inventory, |this| {
            this.child(product_detail_content(
                theme,
                selected_product,
                user,
                product_delete_confirm,
                cx,
            ))
        })
        .when(section == Section::Pricebook, |this| {
            this.child(price_detail_content(
                theme,
                selected_price,
                &data.products.items,
                user,
                price_delete_confirm,
                cx,
            ))
        })
        .when(section == Section::Quotations, |this| {
            this.child(quotation_detail_content(
                theme,
                selected_quotation,
                user,
                quotation_delete_confirm,
                cx,
            ))
        })
        .when(section == Section::Suppliers, |this| {
            this.child(supplier_detail_content(
                theme,
                selected_supplier,
                user,
                supplier_delete_confirm,
                cx,
            ))
        })
        .when(
            section != Section::Suppliers
                && section != Section::Inventory
                && section != Section::Pricebook
                && section != Section::Quotations,
            |this| {
                this.child(
                    v_flex()
                        .gap_2()
                        .child(
                            ComponentButton::new("detail-open")
                                .primary()
                                .label("Open selected record"),
                        )
                        .child(
                            ComponentButton::new("detail-audit")
                                .secondary()
                                .label("View audit history"),
                        )
                        .child(
                            ComponentButton::new("detail-export")
                                .ghost()
                                .label("Export view"),
                        ),
                )
                .children(state.activities().into_iter().map(|activity| {
                    let color = match activity.tone {
                        ActivityTone::Good => theme.bright_green,
                        ActivityTone::Warning => theme.bright_yellow,
                        ActivityTone::Info => theme.bright_blue,
                    };

                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .p(px(12.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.main_bg)
                        .child(
                            div()
                                .text_size(px(14.))
                                .text_color(color)
                                .child(activity.title),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(theme.muted_strong)
                                .child(activity.body),
                        )
                }))
            },
        )
}

fn price_detail_content(
    theme: Theme,
    entry: Option<&PriceEntry>,
    products: &[Product],
    user: &AuthUser,
    delete_confirm: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    match entry {
        Some(entry) => {
            let product = products
                .iter()
                .find(|product| product.id == entry.product_id)
                .map(|product| product.name.as_str())
                .unwrap_or("Unknown product");
            v_flex()
                .gap_3()
                .child(detail_line(theme, "Product", product))
                .child(detail_line(theme, "Quantity", &entry.quantity.to_string()))
                .child(detail_line(
                    theme,
                    "Cost USD",
                    &format!("{:.2}", entry.cost_price_usd),
                ))
                .child(detail_line(
                    theme,
                    "Duty USD",
                    &format!("{:.2}", entry.duty_cost_usd),
                ))
                .child(detail_line(
                    theme,
                    "Markup",
                    &format!("{:.1}%", entry.markup_percent),
                ))
                .child(detail_line(
                    theme,
                    "Selling",
                    &format!("{} {:.2}", entry.currency, entry.selling_price_usd),
                ))
                .child(detail_line(
                    theme,
                    "Effective",
                    entry.effective_date.as_str(),
                ))
                .child(
                    h_flex()
                        .gap_2()
                        .when(user.can(Permission::PriceEdit), |this| {
                            this.child(
                                ComponentButton::new("price-edit")
                                    .primary()
                                    .label("Edit")
                                    .on_click({
                                        let id = entry.id;
                                        cx.listener(move |this, _, window, cx| {
                                            this.open_price_edit_form(id, window, cx);
                                            cx.notify();
                                        })
                                    }),
                            )
                        })
                        .when(user.can(Permission::Delete), |this| {
                            this.child(
                                ComponentButton::new("price-delete")
                                    .danger()
                                    .label("Delete")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.price_delete_confirm = true;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .when(delete_confirm, |this| {
                    this.child(confirm_delete_box(
                        theme,
                        "Delete this price entry?",
                        "price-delete-confirm",
                        "price-delete-cancel",
                        cx.listener(|this, _, window, cx| {
                            this.delete_selected_price_entry(window, cx);
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.price_delete_confirm = false;
                            cx.notify();
                        }),
                    ))
                })
        }
        None => v_flex().gap_3().child(
            Empty::new()
                .header(EmptyHeader::new().title(EmptyTitle::new().child("Select a price entry"))),
        ),
    }
}

fn quotation_detail_content(
    theme: Theme,
    quotation: Option<&Quotation>,
    user: &AuthUser,
    delete_confirm: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    match quotation {
        Some(q) => v_flex()
            .gap_3()
            .child(detail_line(theme, "Reference", q.reference_number.as_str()))
            .child(detail_line(theme, "Project ID", &q.project_id.to_string()))
            .child(detail_line(theme, "Status", status_slug(&q.status)))
            .child(detail_line(
                theme,
                "Exchange rate",
                &format!("{:.2}", q.exchange_rate_jmd),
            ))
            .child(detail_line(
                theme,
                "Discount",
                &format!("{:.1}%", q.discount_percent),
            ))
            .child(detail_line(theme, "GCT", &format!("{:.1}%", q.gct_percent)))
            .child(detail_line(
                theme,
                "Validity",
                &format!("{} days", q.validity_days),
            ))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        ComponentButton::new("quotation-edit")
                            .primary()
                            .label("Edit")
                            .on_click({
                                let id = q.id;
                                cx.listener(move |this, _, window, cx| {
                                    this.open_quotation_edit_form(id, window, cx);
                                    cx.notify();
                                })
                            }),
                    )
                    .when(user.can(Permission::Delete), |this| {
                        this.child(
                            ComponentButton::new("quotation-delete")
                                .danger()
                                .label("Delete")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.quotation_delete_confirm = true;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(delete_confirm, |this| {
                this.child(confirm_delete_box(
                    theme,
                    "Delete this quotation?",
                    "quotation-delete-confirm",
                    "quotation-delete-cancel",
                    cx.listener(|this, _, window, cx| {
                        this.delete_selected_quotation(window, cx);
                        cx.notify();
                    }),
                    cx.listener(|this, _, _, cx| {
                        this.quotation_delete_confirm = false;
                        cx.notify();
                    }),
                ))
            }),
        None => v_flex().gap_3().child(
            Empty::new()
                .header(EmptyHeader::new().title(EmptyTitle::new().child("Select a quotation"))),
        ),
    }
}

fn confirm_delete_box(
    theme: Theme,
    message: &'static str,
    confirm_id: &'static str,
    cancel_id: &'static str,
    on_confirm: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    on_cancel: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    v_flex()
        .gap_2()
        .p(px(12.))
        .rounded(px(12.))
        .border_1()
        .border_color(theme.bright_red)
        .child(div().text_color(theme.bright_red).child(message))
        .child(
            h_flex()
                .gap_2()
                .child(
                    ComponentButton::new(confirm_id)
                        .danger()
                        .label("Confirm delete")
                        .on_click(on_confirm),
                )
                .child(
                    ComponentButton::new(cancel_id)
                        .secondary()
                        .label("Cancel")
                        .on_click(on_cancel),
                ),
        )
}

fn product_detail_content(
    theme: Theme,
    product: Option<&Product>,
    user: &AuthUser,
    delete_confirm: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    match product {
        Some(product) => v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .p(px(12.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.main_bg)
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.bright_white)
                            .child(product.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.muted_strong)
                            .child(
                                product
                                    .description
                                    .clone()
                                    .or_else(|| product.notes.clone())
                                    .unwrap_or_else(|| "No product notes yet".into()),
                            ),
                    ),
            )
            .child(detail_line(theme, "SKU", product.sku.as_str()))
            .child(detail_line(
                theme,
                "Category",
                product.category.as_deref().unwrap_or("—"),
            ))
            .child(detail_line(theme, "Unit", product.unit.as_str()))
            .child(detail_line(
                theme,
                "Minimum stock",
                &format!("{} {}", product.min_stock_level, product.unit),
            ))
            .child(detail_line(theme, "Created", product.created_at.as_str()))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        ComponentButton::new("product-stock-entry")
                            .secondary()
                            .label("New stock")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_stock_form(StockDirection::Receive);
                                cx.notify();
                            })),
                    )
                    .child(
                        ComponentButton::new("product-withdraw-stock")
                            .ghost()
                            .label("Withdraw")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_stock_form(StockDirection::Withdraw);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        ComponentButton::new("product-edit")
                            .primary()
                            .label("Edit")
                            .on_click({
                                let id = product.id;
                                cx.listener(move |this, _, window, cx| {
                                    this.open_product_edit_form(id, window, cx);
                                    cx.notify();
                                })
                            }),
                    )
                    .when(user.can(Permission::Delete), |this| {
                        this.child(
                            ComponentButton::new("product-delete")
                                .danger()
                                .label("Delete")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.product_delete_confirm = true;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(delete_confirm, |this| {
                this.child(
                    v_flex()
                        .gap_2()
                        .p(px(12.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(theme.bright_red)
                        .child(
                            div()
                                .text_color(theme.bright_red)
                                .child("Delete this product?"),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    ComponentButton::new("product-delete-confirm")
                                        .danger()
                                        .label("Confirm delete")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.delete_selected_product(window, cx);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    ComponentButton::new("product-delete-cancel")
                                        .secondary()
                                        .label("Cancel")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.product_delete_confirm = false;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            }),
        None => v_flex().gap_3().child(
            Empty::new().header(
                EmptyHeader::new()
                    .media(
                        EmptyMedia::new()
                            .with_variant(EmptyMediaVariant::Icon)
                            .child(Icon::new(IconName::FolderOpen)),
                    )
                    .title(EmptyTitle::new().child("Select a product"))
                    .description(
                        EmptyDescription::new()
                            .child("Choose a product row to view details, edit, or delete."),
                    ),
            ),
        ),
    }
}

fn supplier_detail_content(
    theme: Theme,
    supplier: Option<&Supplier>,
    user: &AuthUser,
    delete_confirm: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    match supplier {
        Some(supplier) => v_flex()
            .gap_3()
            .child(
                v_flex()
                    .gap_1()
                    .p(px(12.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.main_bg)
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.bright_white)
                            .child(supplier.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.muted_strong)
                            .child(
                                supplier
                                    .notes
                                    .clone()
                                    .unwrap_or_else(|| "No notes yet".into()),
                            ),
                    ),
            )
            .child(detail_line(
                theme,
                "Contact",
                supplier.contact_person.as_deref().unwrap_or("—"),
            ))
            .child(detail_line(
                theme,
                "Email",
                supplier.email.as_deref().unwrap_or("—"),
            ))
            .child(detail_line(
                theme,
                "Phone",
                supplier.phone.as_deref().unwrap_or("—"),
            ))
            .child(detail_line(theme, "Created", supplier.created_at.as_str()))
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        ComponentButton::new("supplier-edit")
                            .primary()
                            .label("Edit")
                            .on_click({
                                let id = supplier.id;
                                cx.listener(move |this, _, window, cx| {
                                    this.open_supplier_edit_form(id, window, cx);
                                    cx.notify();
                                })
                            }),
                    )
                    .when(user.can(Permission::Delete), |this| {
                        this.child(
                            ComponentButton::new("supplier-delete")
                                .danger()
                                .label("Delete")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.supplier_delete_confirm = true;
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .when(delete_confirm, |this| {
                this.child(
                    v_flex()
                        .gap_2()
                        .p(px(12.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(theme.bright_red)
                        .child(
                            div()
                                .text_color(theme.bright_red)
                                .child("Delete this supplier?"),
                        )
                        .child(
                            h_flex()
                                .gap_2()
                                .child(
                                    ComponentButton::new("supplier-delete-confirm")
                                        .danger()
                                        .label("Confirm delete")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.delete_selected_supplier(window, cx);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    ComponentButton::new("supplier-delete-cancel")
                                        .secondary()
                                        .label("Cancel")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.supplier_delete_confirm = false;
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            })
            .child(
                ComponentButton::new("supplier-audit")
                    .secondary()
                    .label("View audit history"),
            ),
        None => {
            v_flex().gap_3().child(
                Empty::new().header(
                    EmptyHeader::new()
                        .media(
                            EmptyMedia::new()
                                .with_variant(EmptyMediaVariant::Icon)
                                .child(Icon::new(IconName::Building2)),
                        )
                        .title(EmptyTitle::new().child("Select a supplier"))
                        .description(EmptyDescription::new().child(
                            "Choose a supplier row to view contact, notes, and audit actions.",
                        )),
                ),
            )
        }
    }
}

fn detail_line(theme: Theme, label: &'static str, value: &str) -> impl IntoElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme.muted)
                .child(label),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.bright_white)
                .child(value.to_string()),
        )
}
