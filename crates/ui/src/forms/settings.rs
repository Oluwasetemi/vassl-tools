use gpui::{App, Context, Entity, Window};
use gpui_component::{input::InputState, notification::Notification, WindowExt as _};
use vassl_tools_core::AuthUser;
use vassl_tools_data::{load_app_settings, save_app_settings, AppSettings};

use super::{input_with, set, text_input, value, FormState};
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

    fn fill(&self, settings: &AppSettings, window: &mut Window, cx: &mut App) {
        let settings = settings.clone();
        set(&self.currency, settings.pricebook_currency, window, cx);
        set(&self.rate, settings.pricebook_usd_to_jmd_rate, window, cx);
        set(&self.margin, settings.pricebook_default_margin, window, cx);
        set(&self.quote_prefix, settings.quotations_prefix, window, cx);
        set(&self.tax_rate, settings.quotations_tax_rate, window, cx);
        set(
            &self.notes_template,
            settings.quotations_notes_template,
            window,
            cx,
        );
        set(
            &self.validity_days,
            settings.quotations_validity_days,
            window,
            cx,
        );
    }

    /// Puts the built-in defaults of `page` into its inputs. Nothing is saved until Save.
    pub fn restore_defaults(&self, page: SettingsPage, window: &mut Window, cx: &mut App) {
        let defaults = AppSettings::default();
        let current = self.current(cx);
        let restored = match page {
            SettingsPage::PriceBook => AppSettings {
                pricebook_currency: defaults.pricebook_currency,
                pricebook_usd_to_jmd_rate: defaults.pricebook_usd_to_jmd_rate,
                pricebook_default_margin: defaults.pricebook_default_margin,
                ..current
            },
            SettingsPage::Quotations => AppSettings {
                quotations_prefix: defaults.quotations_prefix,
                quotations_tax_rate: defaults.quotations_tax_rate,
                quotations_notes_template: defaults.quotations_notes_template,
                quotations_validity_days: defaults.quotations_validity_days,
                ..current
            },
            _ => return,
        };
        self.fill(&restored, window, cx);
    }

    /// Whether the inputs differ from what is saved.
    pub fn is_dirty(&self, cx: &App) -> bool {
        self.current(cx) != self.saved
    }

    /// Whether the inputs of `page` differ from the built-in defaults.
    pub fn differs_from_defaults(&self, page: SettingsPage, cx: &App) -> bool {
        let current = self.current(cx);
        let defaults = AppSettings::default();
        match page {
            SettingsPage::PriceBook => {
                (
                    &current.pricebook_currency,
                    &current.pricebook_usd_to_jmd_rate,
                    &current.pricebook_default_margin,
                ) != (
                    &defaults.pricebook_currency,
                    &defaults.pricebook_usd_to_jmd_rate,
                    &defaults.pricebook_default_margin,
                )
            }
            SettingsPage::Quotations => {
                (
                    &current.quotations_prefix,
                    &current.quotations_tax_rate,
                    &current.quotations_notes_template,
                    &current.quotations_validity_days,
                ) != (
                    &defaults.quotations_prefix,
                    &defaults.quotations_tax_rate,
                    &defaults.quotations_notes_template,
                    &defaults.quotations_validity_days,
                )
            }
            _ => false,
        }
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
        let parse = |text: &str, fallback: f64| {
            text.parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(fallback)
        };
        QuotationDefaults {
            exchange_rate_jmd: parse(&self.saved.pricebook_usd_to_jmd_rate, 157.5),
            gct_percent: parse(&self.saved.quotations_tax_rate, 15.0),
            validity_days: self.saved.quotations_validity_days.parse().unwrap_or(30),
        }
    }

    /// The inputs as typed, trimmed.
    fn current(&self, cx: &App) -> AppSettings {
        AppSettings {
            pricebook_currency: value(&self.currency, cx),
            pricebook_usd_to_jmd_rate: value(&self.rate, cx),
            pricebook_default_margin: value(&self.margin, cx),
            quotations_prefix: value(&self.quote_prefix, cx),
            quotations_tax_rate: value(&self.tax_rate, cx),
            quotations_notes_template: value(&self.notes_template, cx),
            quotations_validity_days: value(&self.validity_days, cx),
        }
    }

    fn read(&self, cx: &App) -> Result<AppSettings, String> {
        let settings = self.current(cx);
        let positive = |text: &str| text.parse::<f64>().is_ok_and(|v| v > 0.0);
        let non_negative = |text: &str| text.parse::<f64>().is_ok_and(|v| v >= 0.0);
        if settings.pricebook_currency.is_empty() {
            return Err("Enter a currency.".into());
        }
        if !positive(&settings.pricebook_usd_to_jmd_rate) {
            return Err("The exchange rate must be a number greater than 0.".into());
        }
        if !non_negative(&settings.pricebook_default_margin)
            || !non_negative(&settings.quotations_tax_rate)
        {
            return Err("Margin and GCT must be numbers of 0 or more.".into());
        }
        if !settings
            .quotations_validity_days
            .parse::<i64>()
            .is_ok_and(|days| days > 0)
        {
            return Err("Validity must be a whole number of days.".into());
        }
        if settings.quotations_prefix.is_empty() {
            return Err("Enter a quotation number prefix.".into());
        }
        Ok(settings)
    }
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
        let settings = match self.settings_form.read(cx) {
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
            move |conn| {
                save_app_settings(conn, &settings)?;
                load_app_settings(conn)
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok(settings) => {
                        this.settings_form.apply(settings, window, cx);
                        window.push_notification(Notification::success("Settings saved."), cx);
                    }
                    Err(err) => this.settings_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }
}
