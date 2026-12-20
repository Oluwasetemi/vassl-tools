use gpui::{prelude::*, AnyElement, App, Context, Entity, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
    select::Select,
};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{NewPriceEntry, PriceEntry};
use vassl_tools_data::{
    delete_price_entry, list_price_entries, record_purchase_price, update_price_entry,
};

use super::{
    close_handler, form_overlay, input_with, number, optional, picked, picker, reset_picker,
    save_handler, set, text_input, value, Choice, FormFrame, FormState, Picker, SaveState,
};
use crate::{theme::Theme, RootView};

pub(crate) struct PriceForm {
    pub state: FormState,
    product: Picker<i64>,
    quantity: Entity<InputState>,
    cost: Entity<InputState>,
    markup: Entity<InputState>,
    effective_date: Entity<InputState>,
    currency: Entity<InputState>,
    notes: Entity<InputState>,
}

/// Defaults that come from Settings.
pub(crate) struct PriceDefaults {
    pub markup: String,
    pub currency: String,
}

impl PriceForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        &self.quantity
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            product: picker(Vec::new(), window, cx),
            quantity: text_input("e.g. 10", window, cx),
            cost: text_input("e.g. 120.00", window, cx),
            markup: input_with("30", window, cx),
            effective_date: input_with(today(), window, cx),
            currency: input_with("USD", window, cx),
            notes: text_input("Notes", window, cx),
        }
    }

    fn fill(
        &self,
        entry: Option<&PriceEntry>,
        defaults: PriceDefaults,
        products: Vec<Choice<i64>>,
        window: &mut Window,
        cx: &mut App,
    ) {
        reset_picker(
            &self.product,
            products,
            entry.map(|entry| &entry.product_id),
            window,
            cx,
        );
        // Left empty on a new price: what is typed here goes into stock.
        let quantity = entry.map_or_else(String::new, |e| e.quantity.to_string());
        let cost = entry.map_or_else(String::new, |e| e.cost_price_usd.to_string());
        let markup = entry.map_or(defaults.markup, |e| e.markup_percent.to_string());
        let date = entry.map_or_else(today, |e| e.effective_date.clone());
        let currency = entry.map_or(defaults.currency, |e| e.currency.clone());
        let notes = entry.and_then(|e| e.notes.clone()).unwrap_or_default();
        set(&self.quantity, quantity, window, cx);
        set(&self.cost, cost, window, cx);
        set(&self.markup, markup, window, cx);
        set(&self.effective_date, date, window, cx);
        set(&self.currency, currency, window, cx);
        set(&self.notes, notes, window, cx);
    }

    fn read(&self, cx: &App) -> Result<NewPriceEntry, String> {
        let product_id = picked(&self.product, cx).ok_or("Choose a product.")?;
        let quantity = number(&self.quantity, "Quantity", cx)?;
        let cost_price_usd = number(&self.cost, "Cost price", cx)?;
        let markup_percent = number(&self.markup, "Markup", cx)?;
        let effective_date = value(&self.effective_date, cx);
        let entry = NewPriceEntry {
            product_id,
            quantity,
            cost_price_usd,
            markup_percent,
            effective_date,
            notes: optional(&self.notes, cx),
            currency: optional(&self.currency, cx).unwrap_or_else(|| "USD".into()),
        };
        entry.validate().map_err(|err| err.to_string())?;
        Ok(entry)
    }

    pub fn render(&self, theme: &Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let editing = self.state.is_editing();
        form_overlay(
            FormFrame {
                id: "price-form",
                title: if editing { "Edit price" } else { "New price" },
                subtitle:
                    "Duty comes from the product's duty rate; the selling price is cost plus \
                           duty plus markup.",
                save_label: if editing { "Save price" } else { "Add price" },
                width: 520.,
            },
            theme,
            (&self.state, save),
            v_form()
                .columns(2)
                .child(
                    field().label("Product").required(true).col_span(2).child(
                        self.state
                            .reveal(Select::new(&self.product).placeholder("Choose a product")),
                    ),
                )
                .child(
                    field()
                        .label("Quantity")
                        .required(true)
                        .description(if editing {
                            "Changing it leaves stock as it is."
                        } else {
                            "Added to stock on hand."
                        })
                        .child(self.state.reveal(Input::new(&self.quantity))),
                )
                .child(
                    field()
                        .label("Cost price")
                        .required(true)
                        .child(self.state.reveal(Input::new(&self.cost))),
                )
                .child(
                    field()
                        .label("Markup percent")
                        .child(self.state.reveal(Input::new(&self.markup))),
                )
                .child(
                    field()
                        .label("Effective date")
                        .description("YYYY-MM-DD")
                        .child(self.state.reveal(Input::new(&self.effective_date))),
                )
                .child(
                    field()
                        .label("Currency")
                        .child(self.state.reveal(Input::new(&self.currency))),
                )
                .child(
                    field()
                        .label("Notes")
                        .child(self.state.reveal(Input::new(&self.notes))),
                ),
            close_handler(cx, |this| &mut this.price_form.state),
            save_handler(cx, RootView::submit_price_form),
        )
    }
}

fn today() -> String {
    chrono::Local::now().date_naive().to_string()
}

impl RootView {
    pub(crate) fn product_choices(&self) -> Vec<Choice<i64>> {
        self.data
            .products
            .items
            .iter()
            .map(|product| Choice::new(product.id, format!("{} · {}", product.name, product.sku)))
            .collect()
    }

    fn price_defaults(&self) -> PriceDefaults {
        PriceDefaults {
            markup: self.settings_form.default_markup(),
            currency: self.settings_form.default_currency(),
        }
    }

    pub(crate) fn open_price_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let defaults = self.price_defaults();
        let products = self.product_choices();
        self.price_form.fill(None, defaults, products, window, cx);
        self.price_form.state.open_new();
    }

    pub(crate) fn open_price_edit_form(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entry) = self.data.price_entries.get(id).cloned() else {
            return;
        };
        let defaults = self.price_defaults();
        let products = self.product_choices();
        self.price_form
            .fill(Some(&entry), defaults, products, window, cx);
        self.price_form.state.open_edit(id);
    }

    pub(crate) fn submit_price_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = match self.price_form.read(cx) {
            Ok(entry) => entry,
            Err(message) => {
                self.price_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        let editing = self.price_form.state.editing;
        self.run_db(
            window,
            cx,
            move |conn| {
                match editing {
                    Some(id) => update_price_entry(conn, id, entry)?,
                    None => record_purchase_price(conn, entry)?,
                };
                list_price_entries(conn)
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok(entries) => {
                        this.apply_price_entries(Ok(entries));
                        this.price_form.state.close();
                        // A new price also put stock in.
                        this.reload_inventory(window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.price_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    pub(crate) fn delete_selected_price_entry(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.selection.price_entry else {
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
                this.pending_delete = None;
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
}
