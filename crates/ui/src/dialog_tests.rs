//! Tabs through every dialog in a window of the smallest size the app allows, and checks that
//! the focused field is always on screen with room for its focus ring.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use gpui::{
    prelude::*, px, size, Context, Entity, FocusHandle, ScrollHandle, TestAppContext,
    VisualTestContext, Window,
};
use gpui_component::Root;
use vassl_tools_core::{
    NewPriceEntry, NewProduct, NewProject, NewQuotation, NewSupplier, QuotationStatus,
};
use vassl_tools_data::{
    create_first_admin, create_price_entry, create_product, create_project, create_quotation,
    create_supplier, sign_in, DbExecutor, LegacyImport, OpenReport,
};

use crate::{
    actions,
    forms::{StockDirection, FOCUSED},
    RootView, Section,
};

/// How far a focus ring reaches outside its control.
const RING: f32 = 3.;

struct Dialog {
    name: &'static str,
    open: fn(&mut RootView, &mut Window, &mut Context<RootView>),
    scroll: fn(&RootView) -> ScrollHandle,
}

const DIALOGS: [Dialog; 10] = [
    Dialog {
        name: "new supplier",
        open: |v, w, cx| {
            v.open_section(Section::Suppliers, w, cx);
            v.open_supplier_form(w, cx);
        },
        scroll: |v| v.supplier_form.state.scroll.clone(),
    },
    Dialog {
        name: "new product",
        open: |v, w, cx| {
            v.open_section(Section::Inventory, w, cx);
            v.open_product_form(w, cx);
        },
        scroll: |v| v.product_form.state.scroll.clone(),
    },
    Dialog {
        name: "receive stock",
        open: |v, w, cx| {
            v.open_section(Section::Inventory, w, cx);
            v.selection.product = v.data.products.items.first().map(|p| p.id);
            v.open_stock_form(StockDirection::Receive, w, cx);
        },
        scroll: |v| v.stock_form.state.scroll.clone(),
    },
    Dialog {
        name: "withdraw stock",
        open: |v, w, cx| {
            v.open_section(Section::Inventory, w, cx);
            v.selection.product = v.data.products.items.first().map(|p| p.id);
            v.open_stock_form(StockDirection::Withdraw, w, cx);
        },
        scroll: |v| v.stock_form.state.scroll.clone(),
    },
    Dialog {
        name: "new price",
        open: |v, w, cx| {
            v.open_section(Section::Pricebook, w, cx);
            v.open_price_form(w, cx);
        },
        scroll: |v| v.price_form.state.scroll.clone(),
    },
    Dialog {
        name: "new quotation",
        open: |v, w, cx| {
            v.open_section(Section::Quotations, w, cx);
            v.open_quotation_form(None, w, cx);
        },
        scroll: |v| v.quotation_form.state.scroll.clone(),
    },
    Dialog {
        name: "add line",
        open: |v, w, cx| {
            v.open_section(Section::Quotations, w, cx);
            v.selection.quotation = v.data.quotations.items.first().map(|q| q.id);
            v.open_line_item_form(w, cx);
        },
        scroll: |v| v.line_item_form.state.scroll.clone(),
    },
    Dialog {
        name: "new project",
        open: |v, w, cx| {
            v.open_section(Section::Projects, w, cx);
            v.open_project_form(w, cx);
        },
        scroll: |v| v.project_form.state.scroll.clone(),
    },
    Dialog {
        name: "new user",
        open: |v, w, cx| {
            v.open_section(Section::Settings, w, cx);
            v.open_user_form(w, cx);
        },
        scroll: |v| v.user_form.state.scroll.clone(),
    },
    Dialog {
        name: "edit user",
        open: |v, w, cx| {
            v.open_section(Section::Settings, w, cx);
            let admin = v.session.as_ref().map(|user| user.id).expect("signed in");
            v.open_user_edit_form(admin, w, cx);
        },
        scroll: |v| v.user_form.state.scroll.clone(),
    },
];

struct Screen<'a> {
    view: Entity<RootView>,
    db: DbExecutor,
    dir: PathBuf,
    cx: &'a mut VisualTestContext,
}

impl Drop for Screen<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl<'a> Screen<'a> {
    /// A signed-in administrator with one of each record, in the smallest window.
    fn open(name: &str, cx: &'a mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.bind_keys(actions::default_key_bindings());
        });
        let dir = std::env::temp_dir().join(format!("vassl-ui-{name}-{}", std::process::id()));
        let path = dir.join("vassl.db");
        let db = DbExecutor::open(&path).expect("scratch database");
        let user = futures_executor::block_on(db.submit(|conn| {
            create_first_admin(conn, "admin", "secret123")?;
            let supplier = create_supplier(
                conn,
                NewSupplier {
                    name: "Acme".into(),
                    contact_person: None,
                    email: None,
                    phone: None,
                    address: None,
                    notes: None,
                },
            )?;
            let product = create_product(
                conn,
                NewProduct {
                    sku: "CAM-1".into(),
                    name: "Dome camera".into(),
                    category: None,
                    unit: "pcs".into(),
                    min_stock_level: 1.0,
                    description: None,
                    notes: None,
                    preferred_supplier_id: Some(supplier.id),
                    model_number: None,
                    part_number: None,
                    duty_percent: 0.0,
                    end_of_life: false,
                    replacement: None,
                },
            )?;
            create_price_entry(
                conn,
                NewPriceEntry {
                    product_id: product.id,
                    quantity: 1.0,
                    cost_price_usd: 10.0,
                    markup_percent: 30.0,
                    effective_date: "2026-01-01".into(),
                    notes: None,
                    currency: "USD".into(),
                },
            )?;
            let project = create_project(
                conn,
                NewProject {
                    name: "Warehouse".into(),
                    client_name: "Client".into(),
                    ..Default::default()
                },
            )?;
            create_quotation(
                conn,
                NewQuotation {
                    project_id: project.id,
                    reference_number: "VASSL-2026-0001".into(),
                    status: QuotationStatus::Draft,
                    notes: None,
                    quotation_date: None,
                    exchange_rate_jmd: 160.0,
                    discount_percent: 0.0,
                    gct_percent: 15.0,
                    validity_days: 30,
                },
            )?;
            sign_in(conn, "admin", "secret123")
        }))
        .expect("sample records")
        .expect("the new administrator");

        let report = OpenReport {
            path,
            legacy_import: LegacyImport::NotFound,
            restored_over: None,
        };
        let slot = Rc::new(RefCell::new(None));
        let startup = Ok((db.clone(), report));
        let (_, cx) = cx.add_window_view({
            let slot = slot.clone();
            move |window, cx| {
                let view = cx.new(|cx| RootView::new(startup, window, cx));
                *slot.borrow_mut() = Some(view.clone());
                Root::new(view, window, cx)
            }
        });
        let view = slot.borrow_mut().take().expect("the view");
        cx.simulate_resize(size(px(640.), px(420.)));
        let mut screen = Self { view, db, dir, cx };
        screen.settle();
        screen.cx.update(|window, cx| {
            screen.view.update(cx, |view, cx| {
                view.finish_sign_in(Ok(Some(user)), window, cx);
            });
        });
        screen.settle();
        screen
    }

    /// Waits for queued database jobs and redraws.
    fn settle(&mut self) {
        for _ in 0..3 {
            futures_executor::block_on(self.db.submit(|_| Ok(()))).expect("database worker");
            self.cx.run_until_parked();
        }
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
    }

    fn show(&mut self, dialog: &Dialog) {
        let open = dialog.open;
        self.cx.update(|window, cx| {
            self.view.update(cx, |view, cx| {
                view.close_all_forms();
                open(view, window, cx);
                cx.notify();
            });
        });
        self.settle();
        // The app focuses a newly opened dialog on its next frame, which a test window never
        // draws by itself, so do the same here.
        self.cx.update(|window, cx| {
            let view = self.view.read(cx);
            let form = view.top_form().expect("the dialog is open");
            match view.first_field(form).cloned() {
                Some(field) => field.update(cx, |input, cx| input.focus(window, cx)),
                None => view.overlay_trap.clone().focus(window, cx),
            }
        });
        self.settle();
    }

    /// Presses `key` until focus comes back round, checking each field it lands on. Returns how
    /// many stops of that loop were fields and how many were not.
    fn walk(&mut self, dialog: &Dialog, key: &str) -> (usize, usize) {
        // Each stop, and whether it was a field.
        let mut stops: Vec<(FocusHandle, bool)> = Vec::new();
        for _ in 0..60 {
            // Nothing here waits on the database, so drawing is enough.
            self.cx.simulate_keystrokes(key);
            self.cx.run_until_parked();
            FOCUSED.set(None);
            self.cx.update(|window, _| window.refresh());
            self.cx.run_until_parked();

            let focused = self
                .cx
                .update(|window, cx| window.focused(cx))
                .unwrap_or_else(|| panic!("{}: {key} lost focus", dialog.name));
            if let Some(start) = stops.iter().position(|(stop, _)| *stop == focused) {
                let fields = stops[start..].iter().filter(|(_, field)| *field).count();
                return (fields, stops.len() - start - fields);
            }
            let field = FOCUSED.get();
            stops.push((focused, field.is_some()));
            let Some(field) = field else {
                continue;
            };
            let number = stops.iter().filter(|(_, field)| *field).count();
            let view = self
                .cx
                .read(|cx| (dialog.scroll)(self.view.read(cx)).bounds());
            let room = [
                ("left", field.left() - view.left()),
                ("top", field.top() - view.top()),
                ("right", view.right() - field.right()),
                ("bottom", view.bottom() - field.bottom()),
            ];
            for (side, room) in room {
                assert!(
                    room >= px(RING),
                    "{}: {key} to field {number} leaves {room:?} on its {side}; field {field:?}, \
                     visible area {view:?}",
                    dialog.name
                );
            }
        }
        panic!("{}: {key} never came back round", dialog.name);
    }
}

#[gpui::test]
fn every_field_tabbed_to_in_a_dialog_is_on_screen(cx: &mut TestAppContext) {
    let mut screen = Screen::open("dialogs", cx);
    for dialog in &DIALOGS {
        for key in ["tab", "shift-tab"] {
            screen.show(dialog);
            let (fields, others) = screen.walk(dialog, key);
            assert!(fields >= 2, "{}: only {fields} fields", dialog.name);
            // Close, Cancel and Save. Any other stop is a field that is not wrapped in
            // `FormState::reveal`.
            assert_eq!(others, 3, "{}: stops outside the fields", dialog.name);
        }
    }
}

#[gpui::test]
fn the_sidebar_shows_the_app_icon_open_and_collapsed(cx: &mut TestAppContext) {
    let mut screen = Screen::open("logo", cx);
    for _ in 0..2 {
        let logo = screen
            .cx
            .debug_bounds("sidebar-logo")
            .expect("the icon is on screen");
        assert_eq!(logo.size, size(px(30.), px(30.)));
        screen.cx.update(|_, cx| {
            screen.view.update(cx, |view, cx| {
                view.state.toggle_sidebar();
                cx.notify();
            });
        });
        screen.settle();
    }
}
