use gpui::{App, Context, Entity, Window};
use gpui_component::{input::InputState, notification::Notification, WindowExt as _};
use vassl_tools_core::AuthUser;
use vassl_tools_data::{save_settings_group, AppSettings, SettingsGroup};

use super::{input_with, picker, set, text_input, value, Choice, FormState, Picker};
use crate::{settings_pages::SettingsPage, RootView};

/// The Settings screen: which page is open, its search, and the workspace defaults being edited.
///
/// Edits stay in the inputs until saved; the rest of the app reads the last saved values, so a
/// half-typed rate never reaches a new quotation.
pub(crate) struct SettingsForm {
    pub state: FormState,
    pub page: SettingsPage,
    pub search: Entity<InputState>,
    saved: AppSettings,
    pub low_stock: Entity<InputState>,
    pub default_unit: Entity<InputState>,
    pub sku_auto: bool,
    pub sku_fields: Entity<InputState>,
    pub sku_separator: Entity<InputState>,
    /// Appearance, saved as chosen rather than with the Save button.
    pub font: Picker<String>,
    pub currency: Entity<InputState>,
    pub rate: Entity<InputState>,
    pub margin: Entity<InputState>,
    pub quote_prefix: Entity<InputState>,
    pub tax_rate: Entity<InputState>,
    pub notes_template: Entity<InputState>,
    pub validity_days: Entity<InputState>,
}

/// Quotation defaults read from Settings, already parsed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct QuotationDefaults {
    pub exchange_rate_jmd: f64,
    pub gct_percent: f64,
    pub validity_days: i64,
}

impl SettingsForm {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let defaults = AppSettings::default();
        Self {
            state: FormState::default(),
            page: SettingsPage::default(),
            search: text_input("Search settings", window, cx),
            low_stock: input_with(defaults.inventory_low_stock_threshold.clone(), window, cx),
            default_unit: input_with(defaults.inventory_default_unit.clone(), window, cx),
            sku_auto: defaults.sku_auto(),
            sku_fields: input_with(defaults.inventory_sku_fields.clone(), window, cx),
            sku_separator: input_with(defaults.inventory_sku_separator.clone(), window, cx),
            font: picker(font_choices(cx), window, cx),
            currency: input_with(defaults.pricebook_currency.clone(), window, cx),
            rate: input_with(defaults.pricebook_usd_to_jmd_rate.clone(), window, cx),
            margin: input_with(defaults.pricebook_default_margin.clone(), window, cx),
            quote_prefix: input_with(defaults.quotations_prefix.clone(), window, cx),
            tax_rate: input_with(defaults.quotations_tax_rate.clone(), window, cx),
            notes_template: text_input("Printed under every quotation", window, cx),
            validity_days: input_with(defaults.quotations_validity_days.clone(), window, cx),
            saved: defaults,
        }
    }

    /// Shows `settings` as saved, replacing any unsaved edits.
    pub fn apply(&mut self, settings: AppSettings, window: &mut Window, cx: &mut App) {
        self.fill(&settings, window, cx);
        self.saved = settings;
    }

    fn fill(&mut self, settings: &AppSettings, window: &mut Window, cx: &mut App) {
        self.fill_group(SettingsGroup::Inventory, settings, window, cx);
        self.fill_group(SettingsGroup::PriceBook, settings, window, cx);
        self.fill_group(SettingsGroup::Quotations, settings, window, cx);
    }

    fn fill_group(
        &mut self,
        group: SettingsGroup,
        settings: &AppSettings,
        window: &mut Window,
        cx: &mut App,
    ) {
        match group {
            SettingsGroup::Inventory => {
                self.sku_auto = settings.sku_auto();
                for (input, text) in [
                    (&self.low_stock, &settings.inventory_low_stock_threshold),
                    (&self.default_unit, &settings.inventory_default_unit),
                    (&self.sku_fields, &settings.inventory_sku_fields),
                    (&self.sku_separator, &settings.inventory_sku_separator),
                ] {
                    set(input, text.clone(), window, cx);
                }
            }
            SettingsGroup::PriceBook => {
                set(
                    &self.currency,
                    settings.pricebook_currency.clone(),
                    window,
                    cx,
                );
                set(
                    &self.rate,
                    settings.pricebook_usd_to_jmd_rate.clone(),
                    window,
                    cx,
                );
                set(
                    &self.margin,
                    settings.pricebook_default_margin.clone(),
                    window,
                    cx,
                );
            }
            SettingsGroup::Quotations => {
                set(
                    &self.quote_prefix,
                    settings.quotations_prefix.clone(),
                    window,
                    cx,
                );
                set(
                    &self.tax_rate,
                    settings.quotations_tax_rate.clone(),
                    window,
                    cx,
                );
                set(
                    &self.notes_template,
                    settings.quotations_notes_template.clone(),
                    window,
                    cx,
                );
                set(
                    &self.validity_days,
                    settings.quotations_validity_days.clone(),
                    window,
                    cx,
                );
            }
        }
    }

    /// Puts the built-in defaults of `page` into its inputs. Nothing is saved until Save.
    pub fn restore_defaults(&mut self, page: SettingsPage, window: &mut Window, cx: &mut App) {
        let Some(group) = page.group() else {
            return;
        };
        self.fill_group(group, &AppSettings::default(), window, cx);
    }

    /// Shows `saved` for `page`'s fields only; unsaved edits on other pages stay as typed.
    pub fn apply_page(
        &mut self,
        page: SettingsPage,
        saved: AppSettings,
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(group) = page.group() {
            self.fill_group(group, &saved, window, cx);
        }
        self.saved = saved;
    }

    /// Whether `page`'s inputs differ from what is saved.
    pub fn is_dirty(&self, page: SettingsPage, cx: &App) -> bool {
        page.group()
            .is_some_and(|group| !self.current(cx).group_eq(group, &self.saved))
    }

    /// Whether the inputs of `page` differ from the built-in defaults.
    pub fn differs_from_defaults(&self, page: SettingsPage, cx: &App) -> bool {
        page.group()
            .is_some_and(|group| !self.current(cx).group_eq(group, &AppSettings::default()))
    }

    /// The defaults as last saved.
    pub fn saved(&self) -> &AppSettings {
        &self.saved
    }

    pub fn default_markup(&self) -> String {
        non_empty(self.saved.pricebook_default_margin.clone(), "30")
    }

    pub fn default_currency(&self) -> String {
        non_empty(self.saved.pricebook_currency.clone(), "USD")
    }

    pub fn notes_template(&self) -> String {
        self.saved.quotations_notes_template.clone()
    }

    /// Saved quotation defaults; anything unreadable falls back to the built-in default.
    pub fn quotation_defaults(&self) -> QuotationDefaults {
        QuotationDefaults {
            exchange_rate_jmd: self.saved.exchange_rate_jmd(),
            gct_percent: self.saved.gct_percent(),
            validity_days: self.saved.validity_days(),
        }
    }

    /// The inputs as typed, trimmed.
    fn current(&self, cx: &App) -> AppSettings {
        AppSettings {
            inventory_low_stock_threshold: value(&self.low_stock, cx),
            inventory_default_unit: value(&self.default_unit, cx),
            inventory_sku_auto: self.sku_auto.to_string(),
            inventory_sku_fields: value(&self.sku_fields, cx),
            inventory_sku_separator: value(&self.sku_separator, cx),
            pricebook_currency: value(&self.currency, cx),
            pricebook_usd_to_jmd_rate: value(&self.rate, cx),
            pricebook_default_margin: value(&self.margin, cx),
            quotations_prefix: value(&self.quote_prefix, cx),
            quotations_tax_rate: value(&self.tax_rate, cx),
            quotations_notes_template: value(&self.notes_template, cx),
            quotations_validity_days: value(&self.validity_days, cx),
        }
    }

    /// The inputs as typed, with only `group`'s fields checked.
    fn read(&self, group: SettingsGroup, cx: &App) -> Result<AppSettings, String> {
        let settings = self.current(cx);
        settings
            .validate_group(group)
            .map_err(|err| err.to_string())?;
        Ok(settings)
    }
}

/// Every installed font, after the system's own.
fn font_choices(cx: &App) -> Vec<Choice<String>> {
    std::iter::once(Choice::new(String::new(), "System default"))
        .chain(
            cx.text_system()
                .all_font_names()
                .into_iter()
                .filter(|name| !name.starts_with('.'))
                .map(|name| Choice::new(name.clone(), name)),
        )
        .collect()
}

fn non_empty(text: String, fallback: &str) -> String {
    if text.is_empty() {
        fallback.into()
    } else {
        text
    }
}

pub(crate) fn role(user: &AuthUser) -> &'static str {
    if user.is_admin {
        "Administrator"
    } else {
        "Staff"
    }
}

impl RootView {
    pub(crate) fn submit_settings_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.session.as_ref().is_some_and(|user| user.is_admin) {
            self.settings_form.state.error =
                Some("Only administrators can change workspace defaults.".into());
            return;
        }
        let page = self.settings_form.page;
        let Some(group) = page.group() else {
            return;
        };
        let settings = match self.settings_form.read(group, cx) {
            Ok(settings) => settings,
            Err(message) => {
                self.settings_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        self.settings_form.state.error = None;
        self.run_db(
            window,
            cx,
            move |conn| save_settings_group(conn, group, &settings),
            move |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok(settings) => {
                        this.data.low_stock_threshold = settings.low_stock_threshold();
                        this.settings_form.apply_page(page, settings, window, cx);
                        this.refresh_latest_audit(window, cx);
                        window.push_notification(Notification::success("Settings saved."), cx);
                    }
                    Err(err) => this.settings_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }
}
