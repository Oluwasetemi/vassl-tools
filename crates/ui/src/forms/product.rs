use gpui::{prelude::*, AnyElement, App, Context, Entity, Window};
use gpui_component::{
    checkbox::Checkbox,
    form::{field, v_form},
    input::{Input, InputState},
    select::Select,
};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{derive_sku, AppSettings, NewProduct, Product};
use vassl_tools_data::{
    create_product_with_stock, delete_product, list_price_entries, update_product,
};

use super::{
    close_handler, form_overlay, input_with, number, optional, picked, picker, reset_picker,
    save_handler, set, text_input, value, Choice, FormFrame, FormState, Picker, SaveState,
};
use crate::{theme::Theme, workspace::load_inventory, RootView};

pub(crate) struct ProductForm {
    pub state: FormState,
    sku: Entity<InputState>,
    name: Entity<InputState>,
    category: Entity<InputState>,
    unit: Entity<InputState>,
    min_stock: Entity<InputState>,
    description: Entity<InputState>,
    model: Entity<InputState>,
    part: Entity<InputState>,
    duty: Entity<InputState>,
    replacement: Entity<InputState>,
    /// Only for a new product.
    pub(crate) initial_stock: Entity<InputState>,
    notes: Entity<InputState>,
    supplier: Picker<i64>,
    end_of_life: bool,
}

impl ProductForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        &self.name
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            sku: text_input("Left blank, one is made up", window, cx),
            name: text_input("Product name", window, cx),
            category: text_input("Category", window, cx),
            unit: input_with("pcs", window, cx),
            min_stock: input_with("0", window, cx),
            description: text_input("Description", window, cx),
            model: text_input("Model number", window, cx),
            part: text_input("Part number", window, cx),
            duty: input_with("0", window, cx),
            replacement: text_input("Replacement product", window, cx),
            initial_stock: input_with("0", window, cx),
            notes: text_input("Notes", window, cx),
            supplier: picker(Vec::new(), window, cx),
            end_of_life: false,
        }
    }

    fn fill(
        &mut self,
        product: Option<&Product>,
        suppliers: Vec<Choice<i64>>,
        default_unit: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        let text = |value: Option<&Option<String>>| {
            value.and_then(|value| value.clone()).unwrap_or_default()
        };
        set(
            &self.sku,
            product.map(|p| p.sku.clone()).unwrap_or_default(),
            window,
            cx,
        );
        set(
            &self.name,
            product.map(|p| p.name.clone()).unwrap_or_default(),
            window,
            cx,
        );
        set(
            &self.category,
            text(product.map(|p| &p.category)),
            window,
            cx,
        );
        set(
            &self.unit,
            product.map_or(default_unit, |p| p.unit.clone()),
            window,
            cx,
        );
        set(
            &self.min_stock,
            product.map_or(0.0, |p| p.min_stock_level).to_string(),
            window,
            cx,
        );
        set(
            &self.description,
            text(product.map(|p| &p.description)),
            window,
            cx,
        );
        set(
            &self.model,
            text(product.map(|p| &p.model_number)),
            window,
            cx,
        );
        set(
            &self.part,
            text(product.map(|p| &p.part_number)),
            window,
            cx,
        );
        set(
            &self.duty,
            product.map_or(0.0, |p| p.duty_percent).to_string(),
            window,
            cx,
        );
        set(
            &self.replacement,
            text(product.map(|p| &p.replacement)),
            window,
            cx,
        );
        set(&self.notes, text(product.map(|p| &p.notes)), window, cx);
        set(&self.initial_stock, "0", window, cx);
        let preferred = product.and_then(|p| p.preferred_supplier_id);
        reset_picker(&self.supplier, suppliers, preferred.as_ref(), window, cx);
        self.end_of_life = product.is_some_and(|p| p.end_of_life);
    }

    fn read(&self, settings: &AppSettings, cx: &App) -> Result<NewProduct, String> {
        let name = value(&self.name, cx);
        if name.is_empty() {
            return Err("Enter the product name.".into());
        }
        let min_stock_level = number(&self.min_stock, "Minimum stock", cx)?;
        let duty_percent = number(&self.duty, "Duty percent", cx)?;
        let description = value(&self.description, cx);
        let sku = optional(&self.sku, cx).unwrap_or_else(|| {
            let (model, part) = (value(&self.model, cx), value(&self.part, cx));
            settings
                .sku_for(&name, &value(&self.category, cx), &model, &part)
                .unwrap_or_else(|| derive_sku(&name, &description, &model, &part))
        });
        let product = NewProduct {
            sku,
            name,
            category: optional(&self.category, cx),
            unit: optional(&self.unit, cx).unwrap_or_else(|| settings.default_unit()),
            min_stock_level,
            description: (!description.is_empty()).then_some(description),
            notes: optional(&self.notes, cx),
            preferred_supplier_id: picked(&self.supplier, cx),
            model_number: optional(&self.model, cx),
            part_number: optional(&self.part, cx),
            duty_percent,
            end_of_life: self.end_of_life,
            replacement: optional(&self.replacement, cx),
        };
        product.validate().map_err(|err| err.to_string())?;
        Ok(product)
    }

    pub fn render(&self, theme: &Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let editing = self.state.is_editing();
        form_overlay(
            FormFrame {
                id: "product-form",
                title: if editing {
                    "Edit product"
                } else {
                    "New product"
                },
                subtitle: "Products drive stock, the price book and quotation lines.",
                save_label: if editing {
                    "Save product"
                } else {
                    "Create product"
                },
                width: 620.,
            },
            theme,
            (&self.state, save),
            v_form()
                .columns(2)
                .child(
                    field()
                        .label("Name")
                        .required(true)
                        .col_span(2)
                        .child(self.state.reveal(Input::new(&self.name))),
                )
                .child(
                    field()
                        .label("SKU")
                        .description("Made from part/model number or the name when blank.")
                        .child(self.state.reveal(Input::new(&self.sku))),
                )
                .child(
                    field()
                        .label("Category")
                        .child(self.state.reveal(Input::new(&self.category))),
                )
                .child(
                    field()
                        .label("Model number")
                        .child(self.state.reveal(Input::new(&self.model))),
                )
                .child(
                    field()
                        .label("Part number")
                        .child(self.state.reveal(Input::new(&self.part))),
                )
                .child(
                    field()
                        .label("Unit")
                        .child(self.state.reveal(Input::new(&self.unit))),
                )
                .child(
                    field()
                        .label("Minimum stock")
                        .description("Restock alerts start here. 0 uses the workspace default.")
                        .child(self.state.reveal(Input::new(&self.min_stock))),
                )
                .when(!editing, |form| {
                    form.child(
                        field()
                            .label("Initial stock")
                            .description("Units already on hand.")
                            .child(self.state.reveal(Input::new(&self.initial_stock))),
                    )
                })
                .child(
                    field()
                        .label("Duty percent")
                        .child(self.state.reveal(Input::new(&self.duty))),
                )
                .child(
                    field().label("Preferred supplier").child(
                        self.state.reveal(
                            Select::new(&self.supplier)
                                .placeholder("None")
                                .cleanable(true),
                        ),
                    ),
                )
                .child(
                    field()
                        .label("Description")
                        .col_span(2)
                        .child(self.state.reveal(Input::new(&self.description))),
                )
                .child(
                    field().label("Lifecycle").child(
                        self.state.reveal(
                            Checkbox::new("product-end-of-life")
                                .label("End of life")
                                .checked(self.end_of_life)
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.product_form.end_of_life = *checked;
                                    cx.notify();
                                })),
                        ),
                    ),
                )
                .child(
                    field()
                        .label("Replacement")
                        .child(self.state.reveal(Input::new(&self.replacement))),
                )
                .child(
                    field()
                        .label("Notes")
                        .col_span(2)
                        .child(self.state.reveal(Input::new(&self.notes))),
                ),
            close_handler(cx, |this| &mut this.product_form.state),
            save_handler(cx, RootView::submit_product_form),
        )
    }
}

impl RootView {
    fn supplier_choices(&self) -> Vec<Choice<i64>> {
        self.data
            .suppliers
            .items
            .iter()
            .map(|supplier| Choice::new(supplier.id, supplier.name.clone()))
            .collect()
    }

    pub(crate) fn open_product_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let suppliers = self.supplier_choices();
        let unit = self.settings_form.saved().default_unit();
        self.product_form.fill(None, suppliers, unit, window, cx);
        self.product_form.state.open_new();
    }

    pub(crate) fn open_product_edit_form(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(product) = self.data.product(id).cloned() else {
            return;
        };
        let suppliers = self.supplier_choices();
        let unit = self.settings_form.saved().default_unit();
        self.product_form
            .fill(Some(&product), suppliers, unit, window, cx);
        self.product_form.state.open_edit(id);
    }

    pub(crate) fn submit_product_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editing = self.product_form.state.editing;
        let initial = match editing {
            Some(_) => Ok(0.0),
            None => number(&self.product_form.initial_stock, "Initial stock", cx),
        };
        let product = self.product_form.read(self.settings_form.saved(), cx);
        let (product, initial) = match product.and_then(|p| Ok((p, initial?))) {
            Ok(read) => read,
            Err(message) => {
                self.product_form.state.error = Some(message);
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
                match editing {
                    Some(id) => update_product(conn, id, product)?,
                    None => create_product_with_stock(conn, product, initial)?,
                };
                load_inventory(conn)
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok(inventory) => {
                        this.apply_inventory(Ok(inventory), window, cx);
                        this.product_form.state.close();
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.product_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    pub(crate) fn delete_selected_product(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selection.product else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_product(conn, id)?;
                Ok((load_inventory(conn)?, list_price_entries(conn)?))
            },
            |this, result, window, cx| {
                this.pending_delete = None;
                match result {
                    Ok((inventory, prices)) => {
                        this.apply_inventory(Ok(inventory), window, cx);
                        // The product's price history went with it.
                        this.apply_price_entries(Ok(prices));
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete product", &err, cx),
                }
            },
        );
    }
}
