use gpui::{div, prelude::*, AnyElement, App, Context, Entity, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
    searchable_list::SearchableVec,
    select::{Select, SelectEvent},
};
use vassl_tools_core::{LineItemInput, NewQuotationItem, QuotationItem};
use vassl_tools_data::{
    add_quotation_item, delete_quotation_item, list_quotation_items, update_quotation_item,
};

use super::{
    close_handler, form_overlay, input_with, picked, picker, reset_picker, save_handler, set,
    text_input, value, Choice, FormFrame, FormState, Picker, SaveState,
};
use crate::{theme::Theme, workspace::load_inventory, RootView};

pub(crate) struct LineItemForm {
    pub state: FormState,
    quotation_id: Option<i64>,
    pub product: Picker<i64>,
    description: Entity<InputState>,
    quantity: Entity<InputState>,
    unit: Entity<InputState>,
    unit_price: Entity<InputState>,
    discount: Entity<InputState>,
}

impl LineItemForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        &self.description
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            quotation_id: None,
            product: picker(Vec::new(), window, cx),
            description: text_input("What is being supplied or done", window, cx),
            quantity: input_with("1", window, cx),
            unit: input_with("pcs", window, cx),
            unit_price: text_input("0.00", window, cx),
            discount: input_with("0", window, cx),
        }
    }

    fn texts(&self, cx: &App) -> LineTexts {
        LineTexts {
            product_id: picked(&self.product, cx),
            description: value(&self.description, cx),
            quantity: value(&self.quantity, cx),
            unit: value(&self.unit, cx),
            unit_price: value(&self.unit_price, cx),
            discount: value(&self.discount, cx),
        }
    }

    fn read(&self, cx: &App) -> Result<NewQuotationItem, String> {
        let quotation_id = self.quotation_id.ok_or("Select a quotation first.")?;
        let texts = self.texts(cx);
        texts
            .as_input()
            .validate(quotation_id)
            .map_err(|err| err.to_string())
    }

    pub fn render(&self, theme: Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let editing = self.state.is_editing();
        let total = self
            .read(cx)
            .map(|item| format!("US$ {:.2}", item.total_usd()))
            .unwrap_or_else(|_| "—".into());
        form_overlay(
            FormFrame {
                id: "line-item-form",
                title: if editing { "Edit line" } else { "Add line" },
                subtitle: "Pick a product to fill in its current price, or type a custom line \
                           such as labour.",
                save_label: if editing { "Save line" } else { "Add line" },
                width: 560.,
            },
            theme,
            (&self.state, save),
            v_form()
                .columns(2)
                .child(
                    field().label("Product").col_span(2).child(
                        Select::new(&self.product)
                            .placeholder("Custom line (no product)")
                            .cleanable(true),
                    ),
                )
                .child(
                    field()
                        .label("Description")
                        .required(true)
                        .col_span(2)
                        .child(Input::new(&self.description)),
                )
                .child(
                    field()
                        .label("Quantity")
                        .required(true)
                        .child(Input::new(&self.quantity)),
                )
                .child(field().label("Unit").child(Input::new(&self.unit)))
                .child(
                    field()
                        .label("Unit price USD")
                        .required(true)
                        .child(Input::new(&self.unit_price)),
                )
                .child(
                    field()
                        .label("Line discount %")
                        .child(Input::new(&self.discount)),
                )
                .child(
                    field()
                        .label("Line total")
                        .col_span(2)
                        .child(div().text_color(theme.bright_white).child(total)),
                ),
            close_handler(cx, |this| &mut this.line_item_form.state),
            save_handler(cx, RootView::submit_line_item_form),
        )
    }
}

struct LineTexts {
    product_id: Option<i64>,
    description: String,
    quantity: String,
    unit: String,
    unit_price: String,
    discount: String,
}

impl LineTexts {
    fn as_input(&self) -> LineItemInput<'_> {
        LineItemInput {
            product_id: self.product_id,
            description: &self.description,
            quantity: &self.quantity,
            unit: &self.unit,
            unit_price_usd: &self.unit_price,
            discount_percent: &self.discount,
        }
    }
}

impl RootView {
    /// Fills description, unit and price from the product just picked.
    pub(crate) fn on_line_product_picked(
        &mut self,
        _picker: &Picker<i64>,
        event: &SelectEvent<SearchableVec<Choice<i64>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let SelectEvent::Confirm(Some(product_id)) = event else {
            return;
        };
        let Some(product) = self.data.product(*product_id) else {
            return;
        };
        let description = product
            .description
            .clone()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| product.name.clone());
        let unit = product.unit.clone();
        let (unit_price, error) = match self.data.current_price(*product_id) {
            Some(price) if price.currency.eq_ignore_ascii_case("USD") => {
                (format!("{:.2}", price.selling_price_usd), None)
            }
            Some(price) if price.currency.eq_ignore_ascii_case("JMD") => {
                let rate = self
                    .line_item_form
                    .quotation_id
                    .and_then(|qid| self.data.quotation(qid))
                    .map(|quote| quote.exchange_rate_jmd)
                    .filter(|rate| rate.is_finite() && *rate > 0.0)
                    .unwrap_or_else(|| {
                        let default_rate =
                            self.settings_form.quotation_defaults().exchange_rate_jmd;
                        if default_rate.is_finite() && default_rate > 0.0 {
                            default_rate
                        } else {
                            157.5
                        }
                    });
                (format!("{:.2}", price.selling_price_usd / rate), None)
            }
            Some(price) => (
                String::new(),
                Some(format!(
                    "{}'s price is in {} and must be converted to USD manually.",
                    product.name, price.currency
                )),
            ),
            None => (String::new(), None),
        };

        let form = &mut self.line_item_form;
        set(&form.description, description, window, cx);
        set(&form.unit, unit, window, cx);
        set(&form.unit_price, unit_price, window, cx);
        form.state.error = error;
        cx.notify();
    }

    pub(crate) fn open_line_item_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(quotation_id) = self.selection.quotation else {
            return;
        };
        let products = self.product_choices();
        let form = &mut self.line_item_form;
        form.quotation_id = Some(quotation_id);
        reset_picker(&form.product, products, None, window, cx);
        set(&form.description, "", window, cx);
        set(&form.quantity, "1", window, cx);
        set(&form.unit, "pcs", window, cx);
        set(&form.unit_price, "", window, cx);
        set(&form.discount, "0", window, cx);
        form.state.open_new();
    }

    pub(crate) fn open_line_item_edit_form(
        &mut self,
        item_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self
            .data
            .quotation_items
            .find(|item| item.id == item_id)
            .cloned()
        else {
            return;
        };
        let QuotationItem {
            quotation_id,
            product_id,
            description,
            quantity,
            unit,
            unit_price_usd,
            discount_percent,
            ..
        } = item;
        let products = self.product_choices();
        let form = &mut self.line_item_form;
        form.quotation_id = Some(quotation_id);
        reset_picker(&form.product, products, product_id.as_ref(), window, cx);
        set(&form.description, description, window, cx);
        set(&form.quantity, quantity.to_string(), window, cx);
        set(&form.unit, unit.unwrap_or_default(), window, cx);
        set(&form.unit_price, format!("{unit_price_usd:.2}"), window, cx);
        set(&form.discount, discount_percent.to_string(), window, cx);
        form.state.open_edit(item_id);
    }

    pub(crate) fn submit_line_item_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let item = match self.line_item_form.read(cx) {
            Ok(item) => item,
            Err(message) => {
                self.line_item_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        let editing = self.line_item_form.state.editing;
        let quotation_id = item.quotation_id;
        self.run_db(
            window,
            cx,
            move |conn| {
                match editing {
                    Some(id) => update_quotation_item(conn, id, item)?,
                    None => add_quotation_item(conn, item)?,
                };
                Ok((
                    list_quotation_items(conn, quotation_id)?,
                    load_inventory(conn)?,
                ))
            },
            move |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok((items, inventory)) => {
                        if this.selection.quotation == Some(quotation_id) {
                            this.data.quotation_items.replace(items);
                        }
                        // Lines on an accepted quotation move stock.
                        this.apply_inventory(Ok(inventory), window, cx);
                        this.line_item_form.state.close();
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.line_item_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    pub(crate) fn delete_line_item(
        &mut self,
        item_id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(quotation_id) = self.selection.quotation else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_quotation_item(conn, item_id)?;
                Ok((
                    list_quotation_items(conn, quotation_id)?,
                    load_inventory(conn)?,
                ))
            },
            move |this, result, window, cx| {
                this.pending_delete = None;
                match result {
                    Ok((items, inventory)) => {
                        if this.selection.quotation == Some(quotation_id) {
                            this.data.quotation_items.replace(items);
                        }
                        this.apply_inventory(Ok(inventory), window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not remove the line", &err, cx),
                }
            },
        );
    }
}
