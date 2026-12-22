//! The VASSL Tools window: sign-in, then the workspace of the signed-in user.

pub mod actions;
mod app;
mod appearance;
mod collection;
mod components;
mod data_tools;
#[cfg(test)]
mod dialog_tests;
mod forms;
mod help;
mod license_view;
mod nav;
mod row_actions;
mod search;
mod session_view;
mod settings_pages;
#[cfg(test)]
mod settings_tests;
mod shortcuts;
mod theme;
mod updates;
mod views;
mod workspace;

pub use app::{AppState, Section};
pub(crate) use appearance::text_size;
pub use components::MetricCard;
pub use theme::Theme;

use anyhow::{anyhow, Result};
use gpui::{
    div, prelude::*, px, Context, Entity, FocusHandle, FontWeight, ScrollHandle, Subscription,
    Window,
};
use gpui_component::{
    h_flex,
    input::{InputEvent, InputState},
    menu::AppMenuBar,
    notification::Notification,
    searchable_list::SearchableVec,
    select::SelectEvent,
    v_flex, FocusTrapElement as _, Icon, IconName, Root as ComponentRoot, WindowExt as _,
};
use vassl_tools_core::AuthUser;
use vassl_tools_data::{
    change_own_password, create_first_admin, load_preferences, sign_in, sign_out, user_count,
    Connection, DbExecutor, LegacyImport, OpenReport,
};

use actions::{
    CheckForUpdates, DismissOverlay, NewRecord, OpenSearch, SelectNextRow, SelectPreviousRow,
    ShowAbout, ShowAuditLog, ShowChangelog, ShowDashboard, ShowHelp, ShowInventory, ShowPricebook,
    ShowProjects, ShowQuotations, ShowSettings, ShowSuppliers, SubmitOverlay, ZoomIn, ZoomOut,
};
use forms::{
    text_input, LineItemForm, PriceForm, ProductForm, ProjectForm, QuotationForm, SaveState,
    SettingsForm, StockForm, SupplierForm, UserForm,
};
use license_view::Licensing;
use search::GlobalSearch;
use session_view::{auth_screen, validate, AuthForm, AuthMode, AuthRequest};
use views::ViewCtx;
use workspace::{DeleteTarget, Selection, Workspace};

/// How the database came up, as handed over by the desktop shell.
pub type Startup = Result<(DbExecutor, OpenReport)>;

pub struct RootView {
    state: AppState,
    theme: Theme,
    /// Appearance and shortcut overrides, by setting key.
    preferences: std::collections::HashMap<String, String>,
    /// The keys bound now, one per entry of [`actions::SHORTCUTS`].
    bound_shortcuts: Vec<String>,
    recording: Option<shortcuts::Recording>,
    db: Option<DbExecutor>,
    db_path: Option<std::path::PathBuf>,
    startup_error: Option<String>,
    legacy_import: Option<LegacyImport>,
    session: Option<AuthUser>,
    /// The form that last took keyboard focus, so a newly opened form gets it once.
    focused_form: Option<OpenForm>,
    auth: AuthForm,
    data: Workspace,
    selection: Selection,
    pending_delete: Option<DeleteTarget>,
    /// A form save is in flight; its form stays open until the worker answers.
    save: SaveState,
    supplier_filter: Entity<InputState>,
    supplier_sort_ascending: bool,
    inventory_filter: Entity<InputState>,
    pricebook_filter: Entity<InputState>,
    /// The ids of the table rows drawn last, in order, for the arrow keys.
    row_ids: std::cell::RefCell<Vec<i64>>,
    /// The page's scroll position, moved to keep a row picked with the arrows on screen.
    main_scroll: ScrollHandle,
    reveal_selection: std::rc::Rc<std::cell::Cell<bool>>,
    /// Set when a delete is asked for from a row, to scroll its confirmation into view.
    reveal_confirm: std::rc::Rc<std::cell::Cell<bool>>,
    audit_filter: Entity<InputState>,
    supplier_form: SupplierForm,
    product_form: ProductForm,
    stock_form: StockForm,
    price_form: PriceForm,
    quotation_form: QuotationForm,
    line_item_form: LineItemForm,
    project_form: ProjectForm,
    settings_form: SettingsForm,
    user_form: UserForm,
    restore: data_tools::RestoreConfirm,
    /// A spreadsheet import is being read or applied.
    importing: bool,
    updates: updates::Updates,
    licensing: Licensing,
    search: GlobalSearch,
    menu_bar: Option<Entity<AppMenuBar>>,
    /// Holds focus in the workspace so window-level actions reach this view.
    focus_handle: FocusHandle,
    /// Keeps Tab and Shift-Tab cycling inside an open form or search.
    overlay_trap: FocusHandle,
    /// Rows shown per table, raised by each table's "Show more" button.
    table_limits: std::collections::HashMap<Section, usize>,
    /// Monotonic counter so stale audit queries never overwrite newer results.
    audit_request_id: u64,
    _subscriptions: Vec<Subscription>,
    /// Redraws once a minute so "5m ago" style times in the sidebar stay current.
    _clock: Option<gpui::Task<()>>,
}

/// A form that can be open over the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenForm {
    Restore,
    LineItem,
    User,
    Project,
    Quotation,
    Price,
    Stock,
    Product,
    Supplier,
}

/// Open forms from bottom to top of the overlay stack. Shared by `top_form` and `render` so
/// keyboard targeting and paint order always agree.
const FORM_STACK: [OpenForm; 9] = [
    OpenForm::Supplier,
    OpenForm::Product,
    OpenForm::Stock,
    OpenForm::Price,
    OpenForm::Quotation,
    OpenForm::Project,
    OpenForm::User,
    OpenForm::LineItem,
    OpenForm::Restore,
];

impl RootView {
    pub fn new(startup: Startup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (db, db_path, startup_error, legacy_import) = match startup {
            Ok((db, report)) => {
                if let Some(kept) = report.restored_over {
                    // The notification layer exists only once this view is mounted.
                    window.defer(cx, move |window, cx| {
                        window.push_notification(
                            Notification::success(format!(
                                "The previous data was kept at {}",
                                kept.display()
                            ))
                            .title("Backup restored"),
                            cx,
                        );
                    });
                }
                (
                    Some(db),
                    Some(report.path),
                    None,
                    Some(report.legacy_import),
                )
            }
            Err(err) => (None, None, Some(format!("{err:#}")), None),
        };
        let line_item_form = LineItemForm::new(window, cx);
        let subscriptions = vec![cx.subscribe_in(
            &line_item_form.product,
            window,
            Self::on_line_product_picked,
        )];

        let mut view = Self {
            state: AppState::new(),
            theme: Theme::groknight(),
            preferences: std::collections::HashMap::new(),
            bound_shortcuts: shortcuts::effective(&std::collections::HashMap::new()),
            recording: None,
            db,
            db_path,
            startup_error,
            legacy_import,
            session: None,
            focused_form: None,
            auth: AuthForm::new(window, cx),
            data: Workspace::default(),
            selection: Selection::default(),
            pending_delete: None,
            save: SaveState::Idle,
            supplier_filter: text_input("Filter suppliers", window, cx),
            supplier_sort_ascending: true,
            inventory_filter: text_input("Filter products", window, cx),
            pricebook_filter: text_input("Filter by product or SKU", window, cx),
            row_ids: Default::default(),
            main_scroll: ScrollHandle::new(),
            reveal_selection: Default::default(),
            reveal_confirm: Default::default(),
            audit_filter: text_input("Filter by user, record or action", window, cx),
            supplier_form: SupplierForm::new(window, cx),
            product_form: ProductForm::new(window, cx),
            stock_form: StockForm::new(window, cx),
            price_form: PriceForm::new(window, cx),
            quotation_form: QuotationForm::new(window, cx),
            line_item_form,
            project_form: ProjectForm::new(window, cx),
            settings_form: SettingsForm::new(window, cx),
            user_form: UserForm::new(window, cx),
            restore: data_tools::RestoreConfirm::default(),
            importing: false,
            updates: updates::Updates::new(),
            licensing: Licensing::new(window, cx),
            search: GlobalSearch::new(window, cx),
            menu_bar: (!cfg!(target_os = "macos")).then(|| AppMenuBar::new(cx)),
            focus_handle: cx.focus_handle(),
            overlay_trap: cx.focus_handle(),
            table_limits: std::collections::HashMap::new(),
            audit_request_id: 0,
            _subscriptions: subscriptions,
            _clock: None,
        };

        let font = view.settings_form.font.clone();
        view._subscriptions.push(cx.subscribe_in(
            &font,
            window,
            |this, _, event: &SelectEvent<SearchableVec<forms::Choice<String>>>, window, cx| {
                let SelectEvent::Confirm(chosen) = event;
                let value = chosen.clone().filter(|font| !font.is_empty());
                this.set_preference(appearance::FONT.into(), value, window, cx);
            },
        ));
        view.run_db(
            window,
            cx,
            |conn| load_preferences(conn),
            |this, result, window, cx| match result {
                Ok(preferences) => {
                    this.preferences = preferences;
                    this.apply_preferences(window, cx);
                    let font = appearance::Appearance::from_preferences(&this.preferences)
                        .font
                        .unwrap_or_default();
                    this.settings_form.font.update(cx, |picker, cx| {
                        picker.set_selected_value(&font, window, cx)
                    });
                }
                Err(err) => tracing::warn!("could not read appearance settings: {err:#}"),
            },
        );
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
        // The audit log is filtered in the database, so a new filter means a new first page.
        let audit_filter = view.audit_filter.clone();
        view._subscriptions.push(cx.subscribe_in(
            &audit_filter,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.table_limits.remove(&Section::AuditLog);
                    this.reload_section(Section::AuditLog, window, cx);
                }
            },
        ));
        // Searching Settings selects the page it shows, so Save, errors and a cleared search all
        // follow what is on screen. Enter opens that page in full, without needing a mouse.
        let settings_search = view.settings_form.search.clone();
        view._subscriptions.push(cx.subscribe_in(
            &settings_search,
            window,
            |this, search, event: &InputEvent, window, cx| {
                let submitted = matches!(event, InputEvent::PressEnter { .. });
                if !submitted && !matches!(event, InputEvent::Change) {
                    return;
                }
                let Some(user) = &this.session else {
                    return;
                };
                let query = search.read(cx).value().to_string();
                let Some(page) = settings_pages::shown_page(this.settings_form.page, &query, user)
                else {
                    return;
                };
                if page != this.settings_form.page {
                    this.settings_form.page = page;
                    this.settings_form.state.error = None;
                }
                if submitted {
                    search.update(cx, |input, cx| input.set_value("", window, cx));
                }
                cx.notify();
            },
        ));
        view.schedule_update_check(window, cx);
        view._clock = Some(cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(60))
                .await;
            // Ends with the view.
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }));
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
        tracing::warn!("{title}: {err:#}");
        window.push_notification(
            Notification::error(format!("{err:#}")).title(title.to_owned()),
            cx,
        );
    }

    /// Marks a save as started. Returns false while another save is still running.
    fn begin_save(&mut self) -> bool {
        if self.save.is_saving() {
            return false;
        }
        self.save = SaveState::Saving;
        true
    }

    fn finish_save(&mut self) {
        self.save = SaveState::Idle;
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
        self.check_license(window, cx);
    }

    /// Shows the workspace once the user is signed in and licensed.
    fn open_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_handle.focus(window, cx);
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
                this.search.open = false;
                this.data = Workspace::default();
                this.selection = Selection::default();
                this.table_limits.clear();
                this.audit_request_id = this.audit_request_id.wrapping_add(1);
                this.supplier_sort_ascending = true;
                forms::clear(
                    &[
                        &this.supplier_filter,
                        &this.inventory_filter,
                        &this.pricebook_filter,
                        &this.audit_filter,
                        &this.settings_form.search,
                    ],
                    window,
                    cx,
                );
                this.close_all_forms();
                this.licensing.reset(window, cx);
                this.recording = None;
                this.auth.show(AuthMode::SignIn, window, cx);
            },
        );
    }

    pub(crate) fn open_password_change(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        self.save = SaveState::Idle;
        self.pending_delete = None;
        for form in [
            &mut self.supplier_form.state,
            &mut self.product_form.state,
            &mut self.stock_form.state,
            &mut self.price_form.state,
            &mut self.quotation_form.state,
            &mut self.line_item_form.state,
            &mut self.project_form.state,
            &mut self.user_form.state,
            &mut self.restore.state,
        ] {
            form.close();
        }
    }

    fn form_state(&self, form: OpenForm) -> &forms::FormState {
        match form {
            OpenForm::Restore => &self.restore.state,
            OpenForm::LineItem => &self.line_item_form.state,
            OpenForm::User => &self.user_form.state,
            OpenForm::Project => &self.project_form.state,
            OpenForm::Quotation => &self.quotation_form.state,
            OpenForm::Price => &self.price_form.state,
            OpenForm::Stock => &self.stock_form.state,
            OpenForm::Product => &self.product_form.state,
            OpenForm::Supplier => &self.supplier_form.state,
        }
    }

    fn render_form(
        &self,
        form: OpenForm,
        theme: &Theme,
        save: SaveState,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match form {
            OpenForm::Restore => self.render_restore_confirm(theme, save, cx),
            OpenForm::LineItem => self.line_item_form.render(theme, save, cx),
            OpenForm::User => self.user_form.render(theme, save, cx),
            OpenForm::Project => self.project_form.render(theme, save, cx),
            OpenForm::Quotation => self.quotation_form.render(theme, save, cx),
            OpenForm::Price => self.price_form.render(theme, save, cx),
            OpenForm::Stock => self.stock_form.render(theme, save, cx),
            OpenForm::Product => self.product_form.render(theme, save, cx),
            OpenForm::Supplier => self.supplier_form.render(theme, save, cx),
        }
    }

    /// Whether a form or the search palette covers the workspace.
    fn overlay_open(&self) -> bool {
        self.search.open || self.top_form().is_some()
    }

    /// The form drawn on top, if any. Forms sit in [`FORM_STACK`] order from bottom to top: the
    /// restore confirmation and the line-item form can open over other screens' forms.
    fn top_form(&self) -> Option<OpenForm> {
        FORM_STACK
            .into_iter()
            .rev()
            .find(|&form| self.form_state(form).open)
    }

    /// Moves the keyboard into a form when it opens, and back to the workspace when it closes,
    /// so Tab, typing, Escape and Enter work without a click first.
    fn sync_form_focus(&mut self, window: &mut Window) {
        let top = self.top_form();
        if top == self.focused_form {
            return;
        }
        self.focused_form = top;
        let target = match top {
            Some(form) => match self.first_field(form).cloned() {
                Some(field) => Err(field),
                None => Ok(self.overlay_trap.clone()),
            },
            None => Ok(self.focus_handle.clone()),
        };
        window.on_next_frame(move |window, cx| match target {
            Err(field) => field.update(cx, |input, cx| input.focus(window, cx)),
            Ok(handle) => handle.focus(window, cx),
        });
    }

    fn first_field(&self, form: OpenForm) -> Option<&Entity<InputState>> {
        Some(match form {
            OpenForm::Restore => return None,
            OpenForm::LineItem => self.line_item_form.first_field(),
            OpenForm::User => self.user_form.first_field(),
            OpenForm::Project => self.project_form.first_field(),
            OpenForm::Quotation => self.quotation_form.first_field(),
            OpenForm::Price => self.price_form.first_field(),
            OpenForm::Stock => self.stock_form.first_field(),
            OpenForm::Product => self.product_form.first_field(),
            OpenForm::Supplier => self.supplier_form.first_field(),
        })
    }

    /// Escape: closes search or the top form without saving.
    fn dismiss_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.open {
            self.close_search(window, cx);
            return;
        }
        let Some(form) = self.top_form() else {
            if self.state.selected_section == Section::Settings {
                self.close_settings(window, cx);
            } else {
                cx.propagate();
            }
            return;
        };
        match form {
            OpenForm::Restore => {
                self.restore.state.close();
                self.restore.source = None;
            }
            OpenForm::LineItem => self.line_item_form.state.close(),
            OpenForm::User => self.user_form.state.close(),
            OpenForm::Project => self.project_form.state.close(),
            OpenForm::Quotation => self.quotation_form.state.close(),
            OpenForm::Price => self.price_form.state.close(),
            OpenForm::Stock => self.stock_form.state.close(),
            OpenForm::Product => self.product_form.state.close(),
            OpenForm::Supplier => self.supplier_form.state.close(),
        }
        // The focused field went with the form; keep shortcuts working.
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Enter: saves the top form, as its main button would. The restore confirmation is left to
    /// its button, since it replaces all data.
    fn submit_overlay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.open {
            return;
        }
        let Some(form) = self.top_form() else {
            cx.propagate();
            return;
        };
        if self.save.is_saving() {
            return;
        }
        match form {
            OpenForm::Restore => return,
            OpenForm::LineItem => self.submit_line_item_form(window, cx),
            OpenForm::User => self.submit_user_form(window, cx),
            OpenForm::Project => self.submit_project_form(window, cx),
            OpenForm::Quotation => self.submit_quotation_form(window, cx),
            OpenForm::Price => self.submit_price_form(window, cx),
            OpenForm::Stock => self.submit_stock_form(window, cx),
            OpenForm::Product => self.submit_product_form(window, cx),
            OpenForm::Supplier => self.submit_supplier_form(window, cx),
        }
        cx.notify();
    }

    /// Runs the current page's main button from the New Record shortcut.
    fn new_record(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let section = self.state.selected_section;
        let allowed = self.auth_gate().is_none()
            && self
                .session
                .as_ref()
                .is_some_and(|user| views::primary_action(section, user).is_some());
        // Settings' main button saves rather than creates, so the shortcut leaves it alone.
        if allowed && section != Section::Settings && !self.overlay_open() {
            self.primary_action(section, window, cx);
            cx.notify();
        }
    }

    /// Opens `section` from a shortcut or menu, if the signed-in user may see it.
    fn show(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        let allowed = self.auth_gate().is_none()
            && self
                .session
                .as_ref()
                .is_some_and(|user| section.is_visible_to(user));
        if !allowed || (self.overlay_open() && !self.search.open) {
            return;
        }
        if self.search.open {
            self.close_search(window, cx);
        }
        self.open_section(section, window, cx);
    }

    fn show_settings_page(
        &mut self,
        page: settings_pages::SettingsPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlay_open() && !self.search.open {
            return;
        }
        // A search left in the box would show its own match instead.
        let search = self.settings_form.search.clone();
        search.update(cx, |input, cx| input.set_value("", window, cx));
        self.settings_form.page = page;
        self.settings_form.state.error = None;
        self.show(Section::Settings, window, cx);
    }

    pub(crate) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let back = self.state.before_settings;
        self.open_section(back, window, cx);
    }

    /// Switches to `section`. The audit log grows with every save elsewhere, so it is re-read
    /// each time it is opened.
    pub(crate) fn open_section(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let reopened = self.state.selected_section == section;
        self.state.select(section);
        self.pending_delete = None;
        if section == Section::AuditLog && !reopened {
            self.reload_section(section, window, cx);
        }
        cx.notify();
    }

    /// The credential screen to show instead of the workspace, if any.
    pub(crate) fn auth_gate(&self) -> Option<AuthMode> {
        match (&self.session, self.auth.mode) {
            (None, mode) => Some(mode),
            (Some(_), mode @ AuthMode::ChangePassword { .. }) => Some(mode),
            (Some(_), _) => None,
        }
    }
}

impl Render for RootView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme.clone();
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

        if self.licensing.build_expired() {
            return shell
                .child(self.expired_screen(theme, window, cx))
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

        if self.licensing.blocks_workspace() {
            return shell
                .child(self.license_screen(theme, window, cx))
                .into_any_element();
        }

        self.drop_unseen_recording(cx);
        let section = self.state.selected_section;
        let supplier_filter = self.supplier_filter.read(cx).value().to_string();
        let audit_filter = self.audit_filter.read(cx).value().to_string();
        let inventory_filter = self.inventory_filter.read(cx).value().to_string();
        let pricebook_filter = self.pricebook_filter.read(cx).value().to_string();
        self.row_ids.borrow_mut().clear();
        let overlay_open = self.overlay_open();
        let view = ViewCtx {
            theme,
            user: &user,
            data: &self.data,
            selection: self.selection,
            pending_delete: self.pending_delete,
            supplier_filter: &supplier_filter,
            supplier_filter_input: &self.supplier_filter,
            supplier_sort_ascending: self.supplier_sort_ascending,
            inventory_filter: &inventory_filter,
            inventory_filter_input: &self.inventory_filter,
            pricebook_filter: &pricebook_filter,
            pricebook_filter_input: &self.pricebook_filter,
            row_ids: &self.row_ids,
            main_scroll: &self.main_scroll,
            reveal_selection: &self.reveal_selection,
            reveal_confirm: &self.reveal_confirm,
            importing: self.importing,
            updates: &self.updates.status,
            licensing: &self.licensing,
            audit_filter: &audit_filter,
            audit_filter_input: &self.audit_filter,
            settings_form: &self.settings_form,
            preferences: &self.preferences,
            recording: self.recording.as_ref().map(|recording| recording.index),
            db_path: self.db_path.as_deref(),
            save: self.save,
            compact: window.viewport_size().width < px(1180.),
            overlay_open,
            table_limits: &self.table_limits,
        };
        let save = self.save;
        // Settings takes over the whole window, with its own navigation, like a preferences sheet.
        let in_settings = section == Section::Settings;
        let main = if in_settings {
            views::settings_screen(&view, cx)
        } else {
            views::main_content(&view, section, cx).into_any_element()
        };
        let sidebar = (!in_settings).then(|| views::sidebar(&view, &self.state, window, cx));

        self.sync_form_focus(window);
        let mut overlays = Vec::new();
        for form in FORM_STACK {
            if self.form_state(form).open {
                overlays.push(self.render_form(form, theme, save, cx));
            }
        }
        if self.search.open {
            overlays.push(self.render_search(theme, &user, cx));
        }

        shell
            .key_context(actions::KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            // Clicking elsewhere ends a shortcut recording; typing there must work.
            .capture_any_mouse_down(cx.listener(|this, _, _, cx| {
                if this.recording.take().is_some() {
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &OpenSearch, window, cx| {
                this.open_search(window, cx);
            }))
            .on_action(cx.listener(|this, _: &NewRecord, window, cx| {
                this.new_record(window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &ShowDashboard, w, cx| this.show(Section::Home, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowInventory, w, cx| this.show(Section::Inventory, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowPricebook, w, cx| this.show(Section::Pricebook, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowQuotations, w, cx| {
                    this.show(Section::Quotations, w, cx)
                }),
            )
            .on_action(
                cx.listener(|this, _: &ShowProjects, w, cx| this.show(Section::Projects, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowSuppliers, w, cx| this.show(Section::Suppliers, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowAuditLog, w, cx| this.show(Section::AuditLog, w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ShowSettings, w, cx| this.show(Section::Settings, w, cx)),
            )
            .on_action(cx.listener(|this, _: &DismissOverlay, window, cx| {
                this.dismiss_overlay(window, cx);
            }))
            .on_action(cx.listener(|this, _: &SubmitOverlay, window, cx| {
                this.submit_overlay(window, cx);
            }))
            .on_action(cx.listener(|this, _: &ShowAbout, w, cx| {
                this.show_settings_page(settings_pages::SettingsPage::About, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowHelp, w, cx| {
                this.show_settings_page(settings_pages::SettingsPage::Help, w, cx)
            }))
            .on_action(cx.listener(|this, _: &ShowChangelog, w, cx| {
                this.show_settings_page(settings_pages::SettingsPage::WhatsNew, w, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectPreviousRow, window, cx| {
                this.select_adjacent(-1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &SelectNextRow, window, cx| {
                this.select_adjacent(1, window, cx);
            }))
            .on_action(cx.listener(|this, _: &ZoomIn, window, cx| this.zoom(1.0, window, cx)))
            .on_action(cx.listener(|this, _: &ZoomOut, window, cx| this.zoom(-1.0, window, cx)))
            .on_action(cx.listener(|this, _: &CheckForUpdates, window, cx| {
                this.check_for_updates(true, window, cx);
            }))
            .flex_col()
            .children(self.menu_bar.as_ref().map(|menu_bar| {
                div()
                    .flex_none()
                    .px(px(6.))
                    .bg(theme.sidebar_bg)
                    .child(menu_bar.clone())
            }))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .bg(theme.main_bg)
                    .children(sidebar)
                    .child(main)
                    .when(!overlays.is_empty(), |this| {
                        let top = overlays.pop();
                        this.child(div().absolute().inset_0().children(overlays).when_some(
                            top,
                            |layer, top| {
                                layer.child(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .child(top)
                                        .focus_trap("overlay-trap", &self.overlay_trap),
                                )
                            },
                        ))
                    })
                    .when_some(
                        ComponentRoot::render_notification_layer(window, cx),
                        |this, layer| this.child(layer),
                    ),
            )
            .into_any_element()
    }
}

fn startup_error_screen(theme: &Theme, error: &str) -> impl IntoElement {
    let subtitle = if error.contains("restored") || error.contains("before-restore") {
        "Check the details below and verify your data folder before restarting the app."
    } else {
        "Nothing was changed. Check that the disk is not full and that the \
         data folder is writable, then restart the app."
    };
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
                                .text_size(crate::text_size(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("VASSL Tools could not open its database"),
                        ),
                )
                .child(
                    div()
                        .text_size(crate::text_size(13.))
                        .text_color(theme.muted_strong)
                        .child(subtitle),
                )
                .child(
                    div()
                        .p(px(10.))
                        .rounded(px(10.))
                        .bg(theme.main_bg)
                        .text_size(crate::text_size(12.))
                        .text_color(theme.foreground)
                        .child(error.to_owned()),
                ),
        )
}
