//! Drives the real Settings screen in a test window, against a scratch database.

use std::{cell::RefCell, path::PathBuf, rc::Rc};

use gpui::{prelude::*, Entity, Modifiers, TestAppContext, VisualTestContext};
use gpui_component::Root;
use vassl_tools_data::{
    create_first_admin, load_app_settings, sign_in, AppSettings, DbExecutor, LegacyImport,
    OpenReport,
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
            cx.bind_keys(actions::key_bindings());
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
