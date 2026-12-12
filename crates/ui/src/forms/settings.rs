use gpui::{div, prelude::*, px, AnyElement, App, Context, Entity, FontWeight, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
    notification::Notification,
    v_flex, WindowExt as _,
};
use vassl_tools_core::AuthUser;
use vassl_tools_data::{load_app_settings, save_app_settings, AppSettings};

use super::{error_tag, input_with, set, text_input, value, FormState};
use crate::{theme::Theme, views::detail_line, RootView};

/// Workspace defaults, edited in place on the Settings page.
pub(crate) struct SettingsForm {
    pub state: FormState,
    currency: Entity<InputState>,
    rate: Entity<InputState>,
    margin: Entity<InputState>,
    quote_prefix: Entity<InputState>,
    tax_rate: Entity<InputState>,
    notes_template: Entity<InputState>,
    validity_days: Entity<InputState>,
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
            currency: input_with(defaults.pricebook_currency, window, cx),
            rate: input_with(defaults.pricebook_usd_to_jmd_rate, window, cx),
            margin: input_with(defaults.pricebook_default_margin, window, cx),
            quote_prefix: input_with(defaults.quotations_prefix, window, cx),
            tax_rate: input_with(defaults.quotations_tax_rate, window, cx),
            notes_template: text_input("Printed under every quotation", window, cx),
            validity_days: input_with(defaults.quotations_validity_days, window, cx),
        }
    }

    pub fn apply(&mut self, settings: AppSettings, window: &mut Window, cx: &mut App) {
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

    pub fn default_markup(&self, cx: &App) -> String {
        non_empty(value(&self.margin, cx), "30")
    }

    pub fn default_currency(&self, cx: &App) -> String {
        non_empty(value(&self.currency, cx), "USD")
    }

    pub fn notes_template(&self, cx: &App) -> String {
        value(&self.notes_template, cx)
    }

    /// Saved quotation defaults; anything unreadable falls back to the built-in default.
    pub fn quotation_defaults(&self, cx: &App) -> QuotationDefaults {
        let parse = |input: &Entity<InputState>, fallback: f64| {
            value(input, cx)
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.0)
                .unwrap_or(fallback)
        };
        QuotationDefaults {
            exchange_rate_jmd: parse(&self.rate, 157.5),
            gct_percent: parse(&self.tax_rate, 15.0),
            validity_days: value(&self.validity_days, cx).parse().unwrap_or(30),
        }
    }

    fn read(&self, cx: &App) -> Result<AppSettings, String> {
        let settings = AppSettings {
            pricebook_currency: value(&self.currency, cx),
            pricebook_usd_to_jmd_rate: value(&self.rate, cx),
            pricebook_default_margin: value(&self.margin, cx),
            quotations_prefix: value(&self.quote_prefix, cx),
            quotations_tax_rate: value(&self.tax_rate, cx),
            quotations_notes_template: value(&self.notes_template, cx),
            quotations_validity_days: value(&self.validity_days, cx),
        };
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

    pub fn render(&self, theme: Theme, user: &AuthUser) -> AnyElement {
        let card = |title: &'static str| {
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
                        .child(title),
                )
        };
        v_flex()
            .gap_4()
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap_4()
                    .child(
                        card("Account")
                            .child(detail_line(theme, "Signed in as", &user.username))
                            .child(detail_line(theme, "Role", role(user)))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.muted_strong)
                                    .child(
                                        "Every change you make is recorded under this account \
                                         in the audit log.",
                                    ),
                            ),
                    )
                    .child(
                        card("Price book defaults").child(
                            v_form()
                                .child(
                                    field()
                                        .label("Currency")
                                        .required(true)
                                        .child(Input::new(&self.currency)),
                                )
                                .child(
                                    field()
                                        .label("USD to JMD rate")
                                        .required(true)
                                        .child(Input::new(&self.rate)),
                                )
                                .child(
                                    field()
                                        .label("Default markup percent")
                                        .child(Input::new(&self.margin)),
                                ),
                        ),
                    ),
            )
            .child(
                card("Quotation defaults").child(
                    v_form()
                        .columns(2)
                        .child(
                            field()
                                .label("Quotation number prefix")
                                .child(Input::new(&self.quote_prefix)),
                        )
                        .child(
                            field()
                                .label("GCT percent")
                                .child(Input::new(&self.tax_rate)),
                        )
                        .child(
                            field()
                                .label("Validity days")
                                .child(Input::new(&self.validity_days)),
                        )
                        .child(
                            field()
                                .label("Notes template")
                                .child(Input::new(&self.notes_template)),
                        ),
                ),
            )
            .when_some(self.state.error.clone(), |this, error| {
                this.child(error_tag(error))
            })
            .into_any_element()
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
