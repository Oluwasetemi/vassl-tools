//! Drives the real screens in a test window, against a scratch database: Settings, and the
//! features brought over from the previous app.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use gpui::{prelude::*, Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};
use gpui_component::{Root, Theme};
use vassl_tools_data::{
    create_first_admin, load_app_settings, load_preferences, sign_in, AppSettings, DbExecutor,
    LegacyImport, OpenReport,
};

use crate::{actions, settings_pages::SettingsPage, RootView, Section};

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
    /// Settings, open on `page`, signed in as an administrator.
    fn open(name: &str, page: SettingsPage, cx: &'a mut TestAppContext) -> Self {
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
            sign_in(conn, "admin", "secret123")
        }))
        .expect("sign in")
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
        let mut screen = Self { view, db, dir, cx };
        screen.settle();
        screen.cx.update(|window, cx| {
            screen.view.update(cx, |view, cx| {
                view.finish_sign_in(Ok(Some(user)), window, cx);
                view.settings_form.page = page;
                view.open_section(Section::Settings, window, cx);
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

    fn focus_search(&mut self) {
        self.cx.update(|window, cx| {
            let search = self.view.read(cx).settings_form.search.clone();
            search.update(cx, |input, cx| input.focus(window, cx));
        });
        self.settle();
    }

    fn search(&mut self, text: &str) {
        self.focus_search();
        self.cx.simulate_input(text);
        self.settle();
    }

    fn type_into_gct(&mut self, text: &'static str) {
        self.cx.update(|window, cx| {
            let gct = self.view.read(cx).settings_form.tax_rate.clone();
            gct.update(cx, |input, cx| input.set_value(text, window, cx));
        });
        self.settle();
    }

    fn click_save(&mut self) {
        let button = self
            .cx
            .debug_bounds("settings-save")
            .expect("the Save button is on screen");
        self.cx.simulate_click(button.center(), Modifiers::none());
        self.settle();
    }

    fn section(&mut self) -> Section {
        self.cx.read(|cx| self.view.read(cx).state.selected_section)
    }

    fn page(&mut self) -> SettingsPage {
        self.cx.read(|cx| self.view.read(cx).settings_form.page)
    }

    fn error(&mut self) -> Option<String> {
        self.cx
            .read(|cx| self.view.read(cx).settings_form.state.error.clone())
    }

    fn saved(&mut self) -> AppSettings {
        futures_executor::block_on(self.db.submit(|conn| load_app_settings(conn)))
            .expect("settings")
    }
}

#[gpui::test]
fn save_after_searching_from_general_saves_the_page_on_screen(cx: &mut TestAppContext) {
    let mut screen = Screen::open("general", SettingsPage::General, cx);
    screen.search("gct");
    screen.type_into_gct("12");
    screen.click_save();
    assert_eq!(screen.saved().quotations_tax_rate, "12");
}

#[gpui::test]
fn save_after_searching_from_price_book_saves_the_page_on_screen(cx: &mut TestAppContext) {
    let mut screen = Screen::open("pricebook", SettingsPage::PriceBook, cx);
    screen.search("gct");
    screen.type_into_gct("12");
    screen.click_save();
    assert_eq!(screen.saved().quotations_tax_rate, "12");
}

#[gpui::test]
fn an_error_does_not_follow_a_search_to_another_page(cx: &mut TestAppContext) {
    let mut screen = Screen::open("error", SettingsPage::PriceBook, cx);
    screen.cx.update(|window, cx| {
        let rate = screen.view.read(cx).settings_form.rate.clone();
        rate.update(cx, |input, cx| input.set_value("not a number", window, cx));
    });
    screen.settle();
    screen.click_save();
    assert!(screen.error().is_some(), "the bad rate is refused");
    screen.search("gct");
    assert_eq!(screen.error(), None);
}

#[gpui::test]
fn clearing_the_search_stays_on_the_page_that_was_edited(cx: &mut TestAppContext) {
    let mut screen = Screen::open("clear", SettingsPage::General, cx);
    screen.search("gct");
    screen.type_into_gct("12");
    screen.focus_search();
    screen
        .cx
        .simulate_keystrokes("backspace backspace backspace");
    screen.settle();
    assert_eq!(screen.page(), SettingsPage::Quotations);
}

#[gpui::test]
fn enter_opens_the_match_and_clears_the_search(cx: &mut TestAppContext) {
    let mut screen = Screen::open("enter", SettingsPage::General, cx);
    screen.search("gct");
    screen.cx.simulate_keystrokes("enter");
    screen.settle();
    assert_eq!(screen.page(), SettingsPage::Quotations);
    screen.cx.read(|cx| {
        let search = &screen.view.read(cx).settings_form.search;
        assert_eq!(search.read(cx).value(), "");
    });
}

#[gpui::test]
fn a_recorded_shortcut_replaces_the_default_and_the_arrows_move_the_selection(
    cx: &mut TestAppContext,
) {
    let mut screen = Screen::open("shortcuts", SettingsPage::Shortcuts, cx);
    let inventory = actions::SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.label == "Inventory")
        .unwrap();
    screen.cx.update(|_, cx| {
        screen
            .view
            .update(cx, |view, cx| view.record_shortcut(inventory, cx));
    });
    screen.cx.simulate_keystrokes("secondary-9");
    screen.settle();
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            assert!(view.recording.is_none());
            view.open_section(Section::Home, window, cx);
            view.focus_handle.focus(window, cx);
        });
    });
    screen.settle();

    // The old key no longer works; the new one does.
    screen.cx.simulate_keystrokes("secondary-1");
    screen.settle();
    assert_eq!(screen.section(), Section::Home);
    screen.cx.simulate_keystrokes("secondary-9");
    screen.settle();
    assert_eq!(screen.section(), Section::Inventory);

    futures_executor::block_on(screen.db.submit(|conn| {
        for sku in ["A-1", "B-2"] {
            vassl_tools_data::create_product(
                conn,
                vassl_tools_core::NewProduct {
                    sku: sku.into(),
                    name: sku.into(),
                    category: None,
                    unit: "pcs".into(),
                    min_stock_level: 0.0,
                    description: None,
                    notes: None,
                    preferred_supplier_id: None,
                    model_number: None,
                    part_number: None,
                    duty_percent: 0.0,
                    end_of_life: false,
                    replacement: None,
                },
            )?;
        }
        Ok(())
    }))
    .expect("products");
    screen.cx.update(|window, cx| {
        screen
            .view
            .update(cx, |view, cx| view.load_workspace(window, cx));
    });
    screen.settle();
    let selected =
        |screen: &mut Screen<'_>| screen.cx.read(|cx| screen.view.read(cx).selection.product);
    let first = selected(&mut screen);
    screen.cx.simulate_keystrokes("down");
    screen.settle();
    assert_ne!(selected(&mut screen), first);
    screen.cx.simulate_keystrokes("up");
    screen.settle();
    assert_eq!(selected(&mut screen), first);
}

fn add_product(screen: &mut Screen<'_>, sku: &'static str, name: &'static str) {
    futures_executor::block_on(screen.db.submit(move |conn| {
        vassl_tools_data::create_product(
            conn,
            vassl_tools_core::NewProduct {
                sku: sku.into(),
                name: name.into(),
                category: None,
                unit: "pcs".into(),
                min_stock_level: 0.0,
                description: None,
                notes: None,
                preferred_supplier_id: None,
                model_number: None,
                part_number: None,
                duty_percent: 0.0,
                end_of_life: false,
                replacement: None,
            },
        )
    }))
    .expect("product");
}

/// Two products, listed on the Inventory screen.
fn inventory<'a>(name: &str, cx: &'a mut TestAppContext) -> Screen<'a> {
    let mut screen = Screen::open(name, SettingsPage::General, cx);
    add_product(&mut screen, "A-1", "Anchor bolt");
    add_product(&mut screen, "B-2", "Bearing");
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.load_workspace(window, cx);
            view.open_section(Section::Inventory, window, cx);
            view.focus_handle.focus(window, cx);
        });
    });
    screen.settle();
    screen
}

impl Screen<'_> {
    fn click(&mut self, selector: &'static str) {
        let bounds = self.cx.debug_bounds(selector).expect(selector);
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.settle();
    }

    /// Right-clicks `selector` and picks the menu's item at `item`, from the top.
    fn choose_from_menu(&mut self, selector: &'static str, item: usize) {
        let at = self.cx.debug_bounds(selector).expect(selector).center();
        self.cx
            .simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        self.cx
            .simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        self.settle();
        for _ in 0..=item {
            self.cx.simulate_keystrokes("down");
        }
        self.cx.simulate_keystrokes("enter");
        self.settle();
    }

    fn rows(&mut self) -> usize {
        self.cx.read(|cx| self.view.read(cx).row_ids.borrow().len())
    }

    fn preference(&mut self, key: &'static str) -> Option<String> {
        futures_executor::block_on(self.db.submit(|conn| load_preferences(conn)))
            .expect("preferences")
            .remove(key)
    }
}

#[gpui::test]
fn typing_in_a_filter_narrows_the_table_and_the_arrows_follow_it(cx: &mut TestAppContext) {
    let mut screen = inventory("filter", cx);
    assert_eq!(screen.rows(), 2);
    screen.cx.update(|window, cx| {
        let filter = screen.view.read(cx).inventory_filter.clone();
        filter.update(cx, |input, cx| input.focus(window, cx));
    });
    screen.settle();
    screen.cx.simulate_input("bear");
    screen.settle();
    assert_eq!(screen.rows(), 1);
    screen.cx.simulate_keystrokes("down");
    screen.settle();
    screen
        .cx
        .read(|cx| assert_eq!(screen.view.read(cx).selection.product, Some(2)));
    screen.cx.simulate_input("zzz");
    screen.settle();
    assert_eq!(screen.rows(), 0, "no hidden row can be moved to");
}

#[gpui::test]
fn the_row_menu_copies_edits_and_asks_before_deleting(cx: &mut TestAppContext) {
    let mut screen = inventory("menu", cx);

    screen.choose_from_menu("row-menu-Inventory-2-0", 4);
    let copied = screen.cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("B-2"));

    screen.choose_from_menu("row-menu-Inventory-1-0", 5);
    screen.cx.read(|cx| {
        let view = screen.view.read(cx);
        assert_eq!(view.selection.product, Some(1));
        assert!(view.pending_delete.is_some());
    });

    screen.choose_from_menu("row-menu-Inventory-2-0", 1);
    screen.cx.read(|cx| {
        let view = screen.view.read(cx);
        assert_eq!(view.product_form.state.editing, Some(2));
    });
}

#[gpui::test]
fn a_new_product_takes_the_default_unit_sku_format_and_initial_stock(cx: &mut TestAppContext) {
    let mut screen = Screen::open("new-product", SettingsPage::Inventory, cx);
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.settings_form.sku_auto = true;
            let unit = view.settings_form.default_unit.clone();
            unit.update(cx, |input, cx| input.set_value("box", window, cx));
            let fields = view.settings_form.sku_fields.clone();
            fields.update(cx, |input, cx| input.set_value("name", window, cx));
        });
    });
    screen.settle();
    screen.click_save();
    assert_eq!(screen.error(), None);
    assert!(screen.saved().sku_auto());

    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.open_section(Section::Inventory, window, cx);
            view.focus_handle.focus(window, cx);
        });
    });
    screen.settle();
    screen.cx.simulate_keystrokes("secondary-n");
    screen.settle();
    // A test window draws no next frame, which is when the form focuses its first field.
    screen.cx.update(|window, cx| {
        let name = screen.view.read(cx).product_form.first_field().clone();
        name.update(cx, |input, cx| input.focus(window, cx));
    });
    screen.settle();
    screen.cx.simulate_input("Widget");
    screen.cx.update(|window, cx| {
        let stock = screen.view.read(cx).product_form.initial_stock.clone();
        stock.update(cx, |input, cx| input.set_value("7", window, cx));
    });
    screen.settle();
    screen.cx.simulate_keystrokes("enter");
    screen.settle();
    screen.cx.read(|cx| {
        let form = &screen.view.read(cx).product_form.state;
        assert_eq!(form.error, None);
        assert!(!form.open, "the form closes once saved");
    });

    let (product, entries) = futures_executor::block_on(screen.db.submit(|conn| {
        let product = vassl_tools_data::list_products(conn)?
            .pop()
            .expect("the new product");
        let entries = vassl_tools_data::list_stock_entries_for_product(conn, product.id)?;
        Ok((product, entries))
    }))
    .expect("the new product");
    assert_eq!(product.unit, "box");
    let received: Vec<f64> = entries.iter().map(|entry| entry.quantity).collect();
    assert_eq!(received, [7.0]);
    // Without the saved format the SKU would be a short form of the name.
    let expected = screen.saved().sku_for("Widget", "", "", "");
    assert_eq!(Some(product.sku), expected.clone());
    assert_ne!(expected.as_deref(), Some("WIDG"));
}

#[gpui::test]
fn the_appearance_controls_change_the_window_and_are_saved(cx: &mut TestAppContext) {
    let mut screen = Screen::open("appearance", SettingsPage::Appearance, cx);
    let size = |screen: &mut Screen<'_>| screen.cx.read(|cx| Theme::global(cx).font_size);
    let before = size(&mut screen);

    screen.click("theme-Light");
    assert_eq!(
        screen.preference("appearance.theme").as_deref(),
        Some("light")
    );
    assert!(screen.cx.read(|cx| !Theme::global(cx).mode.is_dark()));

    screen.click("settings-larger");
    assert!(size(&mut screen) > before);
    assert_eq!(
        screen.preference("appearance.font_size").as_deref(),
        Some("14.0")
    );
    screen.cx.simulate_keystrokes("secondary--");
    screen.settle();
    assert_eq!(size(&mut screen), before);
}

#[gpui::test]
fn the_menu_commands_open_about_and_help(cx: &mut TestAppContext) {
    let mut screen = inventory("help", cx);
    screen.cx.dispatch_action(actions::ShowAbout);
    screen.settle();
    assert_eq!(screen.section(), Section::Settings);
    assert_eq!(screen.page(), SettingsPage::About);
    screen.cx.dispatch_action(actions::ShowHelp);
    screen.settle();
    assert_eq!(screen.page(), SettingsPage::Help);
}

#[gpui::test]
fn resetting_stages_an_empty_database_for_the_next_start(cx: &mut TestAppContext) {
    let mut screen = inventory("reset", cx);
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.open_section(Section::Settings, window, cx);
            view.choose_reset(cx);
        });
    });
    screen.settle();
    let staged = vassl_tools_data::staged_restore_path(&screen.dir.join("vassl.db"));
    screen.cx.simulate_keystrokes("enter");
    screen.settle();
    assert!(!staged.exists(), "Enter alone must not reset");

    screen.click("form-save");
    assert!(staged.exists());
}

#[gpui::test]
fn find_opens_search_and_shortcuts_reset_together(cx: &mut TestAppContext) {
    let mut screen = Screen::open("find", SettingsPage::Shortcuts, cx);
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.set_preference(
                "keymap.vassl::OpenInventory".into(),
                Some("secondary-9".into()),
                window,
                cx,
            );
            view.open_section(Section::Home, window, cx);
            view.focus_handle.focus(window, cx);
        });
    });
    screen.settle();
    screen.cx.simulate_keystrokes("secondary-f");
    screen.settle();
    assert!(screen.cx.read(|cx| screen.view.read(cx).search.open));
    screen.cx.simulate_keystrokes("escape");
    screen.settle();

    screen.cx.update(|window, cx| {
        screen
            .view
            .update(cx, |view, cx| view.reset_all_shortcuts(window, cx));
    });
    screen.settle();
    assert_eq!(screen.preference("keymap.vassl::OpenInventory"), None);
    screen.cx.update(|window, cx| {
        screen.view.read(cx).focus_handle.clone().focus(window, cx);
    });
    screen.settle();
    screen.cx.simulate_keystrokes("secondary-1");
    screen.settle();
    assert_eq!(screen.section(), Section::Inventory);
}

#[gpui::test]
fn the_arrows_scroll_to_the_selected_row(cx: &mut TestAppContext) {
    let mut screen = inventory("scroll", cx);
    for number in 0..30 {
        let sku: &'static str = Box::leak(format!("Z-{number:02}").into_boxed_str());
        add_product(&mut screen, sku, sku);
    }
    screen.cx.update(|window, cx| {
        screen
            .view
            .update(cx, |view, cx| view.load_workspace(window, cx));
    });
    screen.settle();
    let offset = |screen: &mut Screen<'_>| {
        screen
            .cx
            .read(|cx| screen.view.read(cx).main_scroll.offset().y)
    };
    let top = offset(&mut screen);
    for _ in 0..30 {
        screen.cx.simulate_keystrokes("down");
        screen.settle();
    }
    assert!(offset(&mut screen) < top, "the page followed the selection");
    for _ in 0..30 {
        screen.cx.simulate_keystrokes("up");
        screen.settle();
    }
    let page = screen
        .cx
        .read(|cx| screen.view.read(cx).main_scroll.bounds());
    let first = screen
        .cx
        .debug_bounds("row-menu-Inventory-1-0")
        .expect("the first row");
    assert!(first.top() >= page.top() && first.bottom() <= page.bottom());
}

fn shortcut(label: &str) -> usize {
    actions::SHORTCUTS
        .iter()
        .position(|shortcut| shortcut.label == label)
        .unwrap()
}

impl Screen<'_> {
    fn record(&mut self, label: &str) {
        let index = shortcut(label);
        self.cx.update(|_, cx| {
            self.view
                .update(cx, |view, cx| view.record_shortcut(index, cx));
        });
        self.settle();
    }

    fn reset_shortcuts(&mut self) {
        self.cx.update(|window, cx| {
            self.view
                .update(cx, |view, cx| view.reset_all_shortcuts(window, cx));
        });
        self.settle();
    }

    fn focus_inventory_filter(&mut self) {
        self.cx.update(|window, cx| {
            let filter = self.view.read(cx).inventory_filter.clone();
            filter.update(cx, |input, cx| input.focus(window, cx));
        });
        self.settle();
    }

    fn inventory_filter(&mut self) -> String {
        self.cx.read(|cx| {
            let filter = &self.view.read(cx).inventory_filter;
            filter.read(cx).value().to_string()
        })
    }

    /// The first and last keys bound to search: what the Mac menu bar and the window show.
    fn search_keys(&mut self) -> (String, String) {
        self.cx.read(|cx| {
            let keymap = cx.key_bindings();
            let keymap = keymap.borrow();
            let keys: Vec<String> = keymap
                .bindings_for_action(&actions::OpenSearch)
                .map(|binding| binding.keystrokes()[0].inner().unparse())
                .collect();
            (keys[0].clone(), keys[keys.len() - 1].clone())
        })
    }
}

#[gpui::test]
fn leaving_the_shortcuts_page_ends_the_recording(cx: &mut TestAppContext) {
    let mut screen = inventory("recording", cx);
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.settings_form.page = SettingsPage::Shortcuts;
            view.open_section(Section::Settings, window, cx);
        });
    });
    screen.settle();
    screen.record("Inventory");
    screen
        .cx
        .read(|cx| assert!(screen.view.read(cx).recording.is_some()));

    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.open_section(Section::Inventory, window, cx)
        });
    });
    screen.settle();
    screen
        .cx
        .read(|cx| assert!(screen.view.read(cx).recording.is_none()));
    screen.focus_inventory_filter();
    screen.cx.simulate_input("bear");
    screen.settle();
    assert_eq!(screen.inventory_filter(), "bear");
}

#[gpui::test]
fn a_click_elsewhere_ends_the_recording(cx: &mut TestAppContext) {
    let mut screen = Screen::open("click-away", SettingsPage::Shortcuts, cx);
    screen.record("Inventory");
    let search = screen.cx.update(|window, _| window.viewport_size());
    screen.cx.simulate_click(
        gpui::point(search.width - gpui::px(4.), search.height - gpui::px(4.)),
        Modifiers::none(),
    );
    screen.settle();
    screen
        .cx
        .read(|cx| assert!(screen.view.read(cx).recording.is_none()));
    screen.search("gct");
    assert_eq!(screen.page(), SettingsPage::Quotations);
}

#[gpui::test]
fn going_back_to_the_system_font_takes_effect_at_once(cx: &mut TestAppContext) {
    let mut screen = Screen::open("font", SettingsPage::Appearance, cx);
    let font = |screen: &mut Screen<'_>| screen.cx.read(|cx| Theme::global(cx).font_family.clone());
    let system = font(&mut screen);
    for choice in [Some("Menlo".to_owned()), None] {
        screen.cx.update(|window, cx| {
            screen.view.update(cx, |view, cx| {
                view.set_preference("appearance.font_family".into(), choice, window, cx);
            });
        });
        screen.settle();
    }
    assert_eq!(font(&mut screen), system);
}

#[gpui::test]
fn releasing_a_shortcut_leaves_text_editing_alone(cx: &mut TestAppContext) {
    let mut screen = inventory("editing-keys", cx);
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.settings_form.page = SettingsPage::Shortcuts;
            view.open_section(Section::Settings, window, cx);
        });
    });
    screen.settle();
    screen.record("Dashboard");
    screen.cx.simulate_keystrokes("secondary-left");
    screen.settle();
    assert_eq!(
        screen.preference("keymap.vassl::OpenDashboard").as_deref(),
        Some("secondary-left")
    );
    screen.reset_shortcuts();
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.open_section(Section::Inventory, window, cx)
        });
    });
    screen.settle();
    screen.focus_inventory_filter();
    screen.cx.simulate_input("ab");
    // Line start on the Mac, a word back elsewhere; either way before the last letter typed.
    screen.cx.simulate_keystrokes("secondary-left");
    screen.cx.simulate_input("c");
    screen.settle();
    assert_eq!(screen.inventory_filter(), "cab");
}

#[gpui::test]
fn swapped_shortcuts_reset_together_and_search_keeps_its_main_key(cx: &mut TestAppContext) {
    let mut screen = Screen::open("swap", SettingsPage::Shortcuts, cx);
    let main = gpui::Keystroke::parse("secondary-k").unwrap().unparse();
    assert_eq!(screen.search_keys(), (main.clone(), main.clone()));

    for (label, keys) in [("Dashboard", "secondary-1"), ("Inventory", "secondary-0")] {
        let key = format!("keymap.{}", actions::SHORTCUTS[shortcut(label)].id);
        screen.cx.update(|window, cx| {
            screen.view.update(cx, |view, cx| {
                view.preferences.insert(key, keys.into());
                view.apply_preferences(window, cx);
            });
        });
    }
    screen.settle();
    assert_eq!(screen.search_keys(), (main.clone(), main.clone()));
    let press = |screen: &mut Screen<'_>, keys: &str| {
        screen.cx.update(|window, cx| {
            screen.view.read(cx).focus_handle.clone().focus(window, cx);
        });
        screen.settle();
        screen.cx.simulate_keystrokes(keys);
        screen.settle();
        screen.section()
    };
    assert_eq!(press(&mut screen, "secondary-0"), Section::Inventory);
    assert_eq!(press(&mut screen, "secondary-1"), Section::Home);

    screen.reset_shortcuts();
    assert_eq!(screen.search_keys(), (main.clone(), main));
    assert_eq!(press(&mut screen, "secondary-1"), Section::Inventory);
    assert_eq!(press(&mut screen, "secondary-0"), Section::Home);
}

#[gpui::test]
fn an_imported_plain_key_shortcut_does_not_eat_typing(cx: &mut TestAppContext) {
    let mut screen = inventory("plain-key", cx);
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.preferences
                .insert("keymap.vassl::OpenInventory".into(), "a".into());
            view.apply_preferences(window, cx);
        });
    });
    screen.settle();
    screen.focus_inventory_filter();
    screen.cx.simulate_input("bear");
    screen.settle();
    assert_eq!(screen.inventory_filter(), "bear");
}

#[gpui::test]
fn the_help_menu_is_not_diverted_by_an_old_settings_search(cx: &mut TestAppContext) {
    let mut screen = Screen::open("old-search", SettingsPage::General, cx);
    screen.search("gct");
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.close_settings(window, cx);
            view.focus_handle.focus(window, cx);
        });
    });
    screen.settle();
    screen.cx.dispatch_action(actions::ShowHelp);
    screen.settle();
    assert_eq!(screen.page(), SettingsPage::Help);
    screen.cx.read(|cx| {
        let search = &screen.view.read(cx).settings_form.search;
        assert_eq!(search.read(cx).value(), "");
    });
}

#[gpui::test]
fn jumping_to_a_product_clears_a_filter_that_would_hide_it(cx: &mut TestAppContext) {
    let mut screen = inventory("jump", cx);
    screen.focus_inventory_filter();
    screen.cx.simulate_input("bear");
    screen.settle();
    screen.cx.update(|window, cx| {
        screen.view.update(cx, |view, cx| {
            view.go_to(vassl_tools_core::SearchTarget::Product(1), window, cx);
        });
    });
    screen.settle();
    assert_eq!(screen.inventory_filter(), "");
    assert_eq!(screen.rows(), 2);
}

#[gpui::test]
fn deleting_from_a_row_in_a_small_window_shows_the_confirmation(cx: &mut TestAppContext) {
    let mut screen = inventory("small-delete", cx);
    screen
        .cx
        .simulate_resize(gpui::size(gpui::px(960.), gpui::px(640.)));
    screen.settle();
    screen.choose_from_menu("row-menu-Inventory-1-0", 5);
    screen.settle();
    let page = screen
        .cx
        .read(|cx| screen.view.read(cx).main_scroll.bounds());
    let confirm = screen
        .cx
        .debug_bounds("confirm-delete-box")
        .expect("the confirmation");
    assert!(
        confirm.top() >= page.top() && confirm.bottom() <= page.bottom(),
        "{confirm:?} is outside {page:?}"
    );
}
