use gpui::{prelude::*, AnyElement, App, Context, Entity, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{AcquisitionType, NewStockEntry};
use vassl_tools_data::create_stock_entry;

use super::{
    clear, close_handler, form_overlay, input_with, number, optional, quantity_text, save_handler,
    set, text_input, FormFrame, FormState, SaveState,
};
use crate::{theme::Theme, workspace::load_inventory, RootView};

/// Whether a stock form adds or removes stock.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum StockDirection {
    #[default]
    Receive,
    Withdraw,
}

pub(crate) struct StockForm {
    pub state: FormState,
    pub direction: StockDirection,
    product_id: Option<i64>,
    /// What the product is called and how much is on hand, shown above the fields.
    summary: String,
    quantity: Entity<InputState>,
    unit_cost: Entity<InputState>,
    supplier: Entity<InputState>,
    invoice: Entity<InputState>,
    notes: Entity<InputState>,
}

impl StockForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        &self.quantity
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            direction: StockDirection::Receive,
            product_id: None,
            summary: String::new(),
            quantity: text_input("Quantity", window, cx),
            unit_cost: input_with("0", window, cx),
            supplier: text_input("Supplier", window, cx),
            invoice: text_input("Invoice ref", window, cx),
            notes: text_input("Notes", window, cx),
        }
    }

    fn read(&self, cx: &App) -> Result<NewStockEntry, String> {
        let product_id = self.product_id.ok_or("Select a product first.")?;
        let quantity = number(&self.quantity, "Quantity", cx)?;
        if quantity <= 0.0 {
            return Err("Quantity must be greater than 0.".into());
        }
        let unit_cost_usd = number(&self.unit_cost, "Unit cost", cx)?;
        let withdraw = self.direction == StockDirection::Withdraw;
        let entry = NewStockEntry {
            product_id,
            quantity: if withdraw { -quantity } else { quantity },
            unit_cost_usd,
            supplier: optional(&self.supplier, cx),
            acquired_at: chrono::Utc::now().to_rfc3339(),
            acquisition_type: if withdraw {
                AcquisitionType::Adjustment
            } else {
                AcquisitionType::Restock
            },
            project_id: None,
            invoice_ref: optional(&self.invoice, cx),
            notes: optional(&self.notes, cx),
        };
        entry.validate().map_err(|err| err.to_string())?;
        Ok(entry)
    }

    pub fn render(&self, theme: &Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let withdraw = self.direction == StockDirection::Withdraw;
        let fields = v_form()
            .child(
                field().label("Product").child(
                    gpui::div()
                        .text_color(theme.bright_white)
                        .child(self.summary.clone()),
                ),
            )
            .child(
                field()
                    .label("Quantity")
                    .required(true)
                    .child(self.state.reveal(Input::new(&self.quantity))),
            );
        let fields = if withdraw {
            fields.child(
                field()
                    .label("Reason")
                    .description("For example: damaged, used on site, count correction.")
                    .child(self.state.reveal(Input::new(&self.notes))),
            )
        } else {
            fields
                .child(
                    field()
                        .label("Unit cost USD")
                        .child(self.state.reveal(Input::new(&self.unit_cost))),
                )
                .child(
                    field()
                        .label("Supplier")
                        .child(self.state.reveal(Input::new(&self.supplier))),
                )
                .child(
                    field()
                        .label("Invoice ref")
                        .child(self.state.reveal(Input::new(&self.invoice))),
                )
                .child(
                    field()
                        .label("Notes")
                        .child(self.state.reveal(Input::new(&self.notes))),
                )
        };
        form_overlay(
            FormFrame {
                id: "stock-form",
                title: if withdraw {
                    "Withdraw stock"
                } else {
                    "Receive stock"
                },
                subtitle: "Every movement is kept, so stock on hand can always be traced.",
                save_label: if withdraw { "Withdraw" } else { "Add stock" },
                width: 460.,
            },
            theme,
            (&self.state, save),
            fields,
            close_handler(cx, |this| &mut this.stock_form.state),
            save_handler(cx, RootView::submit_stock_form),
        )
    }
}

impl RootView {
    pub(crate) fn open_stock_form(
        &mut self,
        direction: StockDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(product) = self.selection.product.and_then(|id| self.data.product(id)) else {
            return;
        };
        let form = &mut self.stock_form;
        form.product_id = Some(product.id);
        form.summary = format!(
            "{} · {} {} on hand",
            product.name,
            quantity_text(self.data.on_hand(product.id)),
            product.unit
        );
        form.direction = direction;
        clear(
            &[&form.quantity, &form.supplier, &form.invoice, &form.notes],
            window,
            cx,
        );
        set(&form.unit_cost, "0", window, cx);
        form.state.open_new();
    }

    pub(crate) fn submit_stock_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entry = match self.stock_form.read(cx) {
            Ok(entry) => entry,
            Err(message) => {
                self.stock_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        self.run_db(
            window,
            cx,
            move |conn| {
                create_stock_entry(conn, entry)?;
                load_inventory(conn)
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok(inventory) => {
                        this.apply_inventory(Ok(inventory), window, cx);
                        this.stock_form.state.close();
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.stock_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }
}
