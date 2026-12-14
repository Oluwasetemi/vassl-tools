use gpui::{prelude::*, AnyElement, App, Context, Entity, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{NewSupplier, Supplier};
use vassl_tools_data::{create_supplier, delete_supplier, list_suppliers, update_supplier};

use super::{
    clear, close_handler, form_overlay, optional, save_handler, set, text_input, value, FormFrame,
    FormState, SaveState,
};
use crate::{theme::Theme, RootView};

pub(crate) struct SupplierForm {
    pub state: FormState,
    name: Entity<InputState>,
    contact: Entity<InputState>,
    email: Entity<InputState>,
    phone: Entity<InputState>,
    address: Entity<InputState>,
    notes: Entity<InputState>,
}

impl SupplierForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        &self.name
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            name: text_input("Supplier name", window, cx),
            contact: text_input("Contact person", window, cx),
            email: text_input("orders@example.com", window, cx),
            phone: text_input("+1 876 555 0100", window, cx),
            address: text_input("Address", window, cx),
            notes: text_input("Notes", window, cx),
        }
    }

    fn inputs(&self) -> [&Entity<InputState>; 6] {
        [
            &self.name,
            &self.contact,
            &self.email,
            &self.phone,
            &self.address,
            &self.notes,
        ]
    }

    fn fill(&self, supplier: &Supplier, window: &mut Window, cx: &mut App) {
        set(&self.name, supplier.name.clone(), window, cx);
        for (input, text) in [
            (&self.contact, &supplier.contact_person),
            (&self.email, &supplier.email),
            (&self.phone, &supplier.phone),
            (&self.address, &supplier.address),
            (&self.notes, &supplier.notes),
        ] {
            set(input, text.clone().unwrap_or_default(), window, cx);
        }
    }

    fn read(&self, cx: &App) -> Result<NewSupplier, String> {
        let supplier = NewSupplier {
            name: value(&self.name, cx),
            contact_person: optional(&self.contact, cx),
            email: optional(&self.email, cx),
            phone: optional(&self.phone, cx),
            address: optional(&self.address, cx),
            notes: optional(&self.notes, cx),
        };
        supplier.validate().map_err(|err| err.to_string())?;
        Ok(supplier)
    }

    pub fn render(&self, theme: &Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let editing = self.state.is_editing();
        form_overlay(
            FormFrame {
                id: "supplier-form",
                title: if editing {
                    "Edit supplier"
                } else {
                    "New supplier"
                },
                subtitle: "Suppliers can be linked to products as their preferred source.",
                save_label: if editing {
                    "Save supplier"
                } else {
                    "Create supplier"
                },
                width: 480.,
            },
            theme,
            (&self.state, save),
            v_form()
                .child(
                    field()
                        .label("Name")
                        .required(true)
                        .child(self.state.reveal(Input::new(&self.name))),
                )
                .child(
                    field()
                        .label("Contact")
                        .child(self.state.reveal(Input::new(&self.contact))),
                )
                .child(
                    field()
                        .label("Email")
                        .child(self.state.reveal(Input::new(&self.email))),
                )
                .child(
                    field()
                        .label("Phone")
                        .child(self.state.reveal(Input::new(&self.phone))),
                )
                .child(
                    field()
                        .label("Address")
                        .child(self.state.reveal(Input::new(&self.address))),
                )
                .child(
                    field()
                        .label("Notes")
                        .child(self.state.reveal(Input::new(&self.notes))),
                ),
            close_handler(cx, |this| &mut this.supplier_form.state),
            save_handler(cx, RootView::submit_supplier_form),
        )
    }
}

impl RootView {
    pub(crate) fn open_supplier_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        clear(&self.supplier_form.inputs(), window, cx);
        self.supplier_form.state.open_new();
    }

    pub(crate) fn open_supplier_edit_form(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(supplier) = self.data.supplier(id) else {
            return;
        };
        self.supplier_form.fill(supplier, window, cx);
        self.supplier_form.state.open_edit(id);
    }

    pub(crate) fn submit_supplier_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let supplier = match self.supplier_form.read(cx) {
            Ok(supplier) => supplier,
            Err(message) => {
                self.supplier_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        let editing = self.supplier_form.state.editing;
        self.run_db(
            window,
            cx,
            move |conn| {
                match editing {
                    Some(id) => update_supplier(conn, id, supplier)?,
                    None => create_supplier(conn, supplier)?,
                };
                list_suppliers(conn)
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok(suppliers) => {
                        this.apply_suppliers(Ok(suppliers));
                        this.supplier_form.state.close();
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.supplier_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    pub(crate) fn delete_selected_supplier(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selection.supplier else {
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
                this.pending_delete = None;
                match result {
                    Ok(suppliers) => {
                        this.apply_suppliers(Ok(suppliers));
                        // Products that pointed at it were unlinked.
                        this.reload_inventory(window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete supplier", &err, cx),
                }
            },
        );
    }
}
