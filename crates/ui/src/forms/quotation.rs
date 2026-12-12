use gpui::{prelude::*, AnyElement, App, Context, Entity, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
    select::Select,
};
use vassl_tools_core::{NewQuotation, Quotation, QuotationStatus};
use vassl_tools_data::{
    create_quotation, delete_quotation, list_quotations, next_quotation_reference,
    set_quotation_status, update_quotation,
};

use super::{
    close_handler, form_overlay, number, optional, picked, picker, reset_picker, save_handler, set,
    settings::QuotationDefaults, text_input, value, Choice, FormFrame, FormState, Picker,
    SaveState,
};
use crate::{theme::Theme, workspace::load_inventory, RootView};

pub(crate) struct QuotationForm {
    pub state: FormState,
    project: Picker<i64>,
    status: Picker<QuotationStatus>,
    reference: Entity<InputState>,
    date: Entity<InputState>,
    rate: Entity<InputState>,
    discount: Entity<InputState>,
    gct: Entity<InputState>,
    validity: Entity<InputState>,
    notes: Entity<InputState>,
}

fn status_choices() -> Vec<Choice<QuotationStatus>> {
    QuotationStatus::ALL
        .into_iter()
        .map(|status| Choice::new(status, status.label()))
        .collect()
}

impl QuotationForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        &self.reference
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            project: picker(Vec::new(), window, cx),
            status: picker(status_choices(), window, cx),
            reference: text_input("VASSL-2026-0001", window, cx),
            date: text_input("YYYY-MM-DD", window, cx),
            rate: text_input("157.50", window, cx),
            discount: text_input("0", window, cx),
            gct: text_input("15", window, cx),
            validity: text_input("30", window, cx),
            notes: text_input("Notes printed on the quotation", window, cx),
        }
    }

    fn fill(&self, quote: QuoteFill<'_>, window: &mut Window, cx: &mut App) {
        reset_picker(
            &self.project,
            quote.projects,
            quote.project_id.as_ref(),
            window,
            cx,
        );
        reset_picker(
            &self.status,
            status_choices(),
            Some(&quote.status),
            window,
            cx,
        );
        set(&self.reference, quote.reference, window, cx);
        set(&self.date, quote.date, window, cx);
        set(&self.rate, quote.rate.to_string(), window, cx);
        set(&self.discount, quote.discount.to_string(), window, cx);
        set(&self.gct, quote.gct.to_string(), window, cx);
        set(&self.validity, quote.validity.to_string(), window, cx);
        set(&self.notes, quote.notes, window, cx);
    }

    fn read(&self, cx: &App) -> Result<NewQuotation, String> {
        let project_id = picked(&self.project, cx).ok_or("Choose the project this is for.")?;
        let reference_number = value(&self.reference, cx);
        if reference_number.is_empty() {
            return Err("Enter a reference number.".into());
        }
        let exchange_rate_jmd = number(&self.rate, "Exchange rate", cx)?;
        let discount_percent = number(&self.discount, "Discount", cx)?;
        let gct_percent = number(&self.gct, "GCT", cx)?;
        if exchange_rate_jmd <= 0.0 {
            return Err("Exchange rate must be greater than 0.".into());
        }
        if !(0.0..=100.0).contains(&discount_percent) {
            return Err("Discount must be from 0 to 100 percent.".into());
        }
        if gct_percent < 0.0 {
            return Err("GCT cannot be negative.".into());
        }
        let validity_days = value(&self.validity, cx)
            .parse::<i64>()
            .ok()
            .filter(|days| *days > 0)
            .ok_or("Validity must be a whole number of days.")?;
        let quotation_date = optional(&self.date, cx);
        if let Some(date) = &quotation_date {
            if chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d").is_err() {
                return Err("Quotation date must look like 2026-12-31.".into());
            }
        }
        Ok(NewQuotation {
            project_id,
            reference_number,
            status: picked(&self.status, cx).unwrap_or(QuotationStatus::Draft),
            notes: optional(&self.notes, cx),
            quotation_date,
            exchange_rate_jmd,
            discount_percent,
            gct_percent,
            validity_days,
        })
    }

    pub fn render(&self, theme: Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let editing = self.state.is_editing();
        form_overlay(
            FormFrame {
                id: "quotation-form",
                title: if editing {
                    "Edit quotation"
                } else {
                    "New quotation"
                },
                subtitle: "Accepting a quotation takes its products out of stock; reopening it \
                           puts them back.",
                save_label: if editing {
                    "Save quotation"
                } else {
                    "Create quotation"
                },
                width: 600.,
            },
            theme,
            (&self.state, save),
            v_form()
                .columns(2)
                .child(
                    field()
                        .label("Project")
                        .required(true)
                        .col_span(2)
                        .child(Select::new(&self.project).placeholder("Choose a project")),
                )
                .child(
                    field()
                        .label("Reference")
                        .required(true)
                        .child(Input::new(&self.reference)),
                )
                .child(field().label("Status").child(Select::new(&self.status)))
                .child(
                    field()
                        .label("Quotation date")
                        .child(Input::new(&self.date)),
                )
                .child(
                    field()
                        .label("Exchange rate (J$ per US$)")
                        .child(Input::new(&self.rate)),
                )
                .child(
                    field()
                        .label("Discount percent")
                        .child(Input::new(&self.discount)),
                )
                .child(field().label("GCT percent").child(Input::new(&self.gct)))
                .child(
                    field()
                        .label("Valid for (days)")
                        .child(Input::new(&self.validity)),
                )
                .child(
                    field()
                        .label("Notes")
                        .col_span(2)
                        .child(Input::new(&self.notes)),
                ),
            close_handler(cx, |this| &mut this.quotation_form.state),
            save_handler(cx, RootView::submit_quotation_form),
        )
    }
}

/// What to put in the form when it opens.
struct QuoteFill<'a> {
    projects: Vec<Choice<i64>>,
    project_id: Option<i64>,
    status: QuotationStatus,
    reference: String,
    date: String,
    rate: f64,
    discount: f64,
    gct: f64,
    validity: i64,
    notes: &'a str,
}

impl RootView {
    fn project_choices(&self) -> Vec<Choice<i64>> {
        self.data
            .projects
            .items
            .iter()
            .map(|project| {
                Choice::new(
                    project.id,
                    format!("{} · {}", project.name, project.client_name),
                )
            })
            .collect()
    }

    /// Opens a blank quotation, for `project_id` when given.
    pub(crate) fn open_quotation_form(
        &mut self,
        project_id: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let QuotationDefaults {
            exchange_rate_jmd,
            gct_percent,
            validity_days,
        } = self.settings_form.quotation_defaults();
        let notes = self.settings_form.notes_template();
        let fill = QuoteFill {
            projects: self.project_choices(),
            project_id: project_id.or(self.selection.project),
            status: QuotationStatus::Draft,
            reference: String::new(),
            date: chrono::Local::now().date_naive().to_string(),
            rate: exchange_rate_jmd,
            discount: 0.0,
            gct: gct_percent,
            validity: validity_days,
            notes: &notes,
        };
        self.quotation_form.fill(fill, window, cx);
        self.quotation_form.state.open_new();
        // Proposed in the background; filled in only if nothing was typed meanwhile.
        self.run_db(
            window,
            cx,
            |conn| next_quotation_reference(conn),
            |this, result, window, cx| {
                let form = &mut this.quotation_form;
                let still_creating = form.state.open && !form.state.is_editing();
                match result {
                    Ok(reference) if still_creating && value(&form.reference, cx).is_empty() => {
                        set(&form.reference, reference, window, cx);
                    }
                    Err(err) if still_creating => {
                        form.state.error =
                            Some(format!("Could not propose a reference number: {err:#}"));
                    }
                    _ => {}
                }
            },
        );
    }

    pub(crate) fn open_quotation_edit_form(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(quote) = self.data.quotation(id).cloned() else {
            return;
        };
        let Quotation {
            project_id,
            reference_number,
            status,
            notes,
            quotation_date,
            exchange_rate_jmd,
            discount_percent,
            gct_percent,
            validity_days,
            ..
        } = quote;
        let fill = QuoteFill {
            projects: self.project_choices(),
            project_id: Some(project_id),
            status,
            reference: reference_number,
            date: quotation_date.unwrap_or_default(),
            rate: exchange_rate_jmd,
            discount: discount_percent,
            gct: gct_percent,
            validity: validity_days,
            notes: notes.as_deref().unwrap_or_default(),
        };
        self.quotation_form.fill(fill, window, cx);
        self.quotation_form.state.open_edit(id);
    }

    pub(crate) fn submit_quotation_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let quote = match self.quotation_form.read(cx) {
            Ok(quote) => quote,
            Err(message) => {
                self.quotation_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        let editing = self.quotation_form.state.editing;
        self.run_db(
            window,
            cx,
            move |conn| {
                let saved = match editing {
                    Some(id) => update_quotation(conn, id, quote)?,
                    None => create_quotation(conn, quote)?,
                };
                Ok((saved.id, list_quotations(conn)?, load_inventory(conn)?))
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok((id, quotations, inventory)) => {
                        this.selection.quotation = Some(id);
                        this.apply_quotations(Ok(quotations), window, cx);
                        // A status change may have moved stock.
                        this.apply_inventory(Ok(inventory), window, cx);
                        this.quotation_form.state.close();
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.quotation_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    /// Moves the selected quotation to `status` straight from its detail panel.
    pub(crate) fn change_quotation_status(
        &mut self,
        status: QuotationStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.selection.quotation else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                set_quotation_status(conn, id, status)?;
                Ok((list_quotations(conn)?, load_inventory(conn)?))
            },
            |this, result, window, cx| match result {
                Ok((quotations, inventory)) => {
                    this.apply_quotations(Ok(quotations), window, cx);
                    this.apply_inventory(Ok(inventory), window, cx);
                    this.refresh_latest_audit(window, cx);
                }
                Err(err) => Self::notify_error(window, "Could not change the status", &err, cx),
            },
        );
    }

    pub(crate) fn delete_selected_quotation(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.selection.quotation else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_quotation(conn, id)?;
                Ok((list_quotations(conn)?, load_inventory(conn)?))
            },
            |this, result, window, cx| {
                this.pending_delete = None;
                match result {
                    Ok((quotations, inventory)) => {
                        this.apply_quotations(Ok(quotations), window, cx);
                        this.apply_inventory(Ok(inventory), window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete quotation", &err, cx),
                }
            },
        );
    }
}
