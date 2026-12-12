use gpui::{
    actions, prelude::*, px, size, App, Bounds, KeyBinding, Menu, MenuItem, OsAction, QuitMode,
    TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use gpui_component::{input, Root};
use gpui_platform::application;
use std::path::PathBuf;
use vassl_tools_data::DbExecutor;
use vassl_tools_ui::{
    actions::{
        self as app_actions, CheckForUpdates, NewRecord, OpenSearch, ShowAuditLog, ShowDashboard,
        ShowInventory, ShowPricebook, ShowProjects, ShowQuotations, ShowSettings, ShowSuppliers,
    },
    RootView, Startup,
};

actions!(vassl_tools, [Quit]);

const APP_NAME: &str = "VASSL Tools";
const APP_ID: &str = "dev.oluwasetemi.vassl-tools";

fn main() {
    application()
        .with_assets(gpui_kit_assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            // The app is drawn dark whatever the system appearance, so menus, inputs and
            // tooltips from gpui-component must be dark too.
            gpui_component::Theme::change(gpui_component::ThemeMode::Dark, None, cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("ctrl-q", Quit, None),
            ]);
            cx.bind_keys(app_actions::key_bindings());
            cx.set_menus(menus());

            // Open (and, on first run, import into) the database before the first frame so the
            // window can show sign-in, an import summary, or a clear error straight away.
            let startup = open_database();
            open_main_window(startup, cx);
            cx.activate(true);
        });
}

fn menus() -> Vec<Menu> {
    vec![
        Menu::new(APP_NAME).items([
            MenuItem::action("Settings…", ShowSettings),
            MenuItem::action("Check for Updates…", CheckForUpdates),
            MenuItem::separator(),
            MenuItem::action("Quit VASSL Tools", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New Record", NewRecord),
            MenuItem::action("Search…", OpenSearch),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", input::Undo, OsAction::Undo),
            MenuItem::os_action("Redo", input::Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("Go").items([
            MenuItem::action("Dashboard", ShowDashboard),
            MenuItem::action("Inventory", ShowInventory),
            MenuItem::action("Quotations", ShowQuotations),
            MenuItem::action("Pricebook", ShowPricebook),
            MenuItem::action("Suppliers", ShowSuppliers),
            MenuItem::action("Projects", ShowProjects),
            MenuItem::separator(),
            MenuItem::action("Audit Log", ShowAuditLog),
        ]),
    ]
}

fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Opens the per-user database. `VASSL_DB_PATH` and `VASSL_LEGACY_DB_PATH` point the app at other
/// files, which keeps development and support sessions away from real data.
fn open_database() -> Startup {
    let path = non_empty_env_path("VASSL_DB_PATH");
    let legacy = non_empty_env_path("VASSL_LEGACY_DB_PATH");
    match (path, legacy) {
        (None, None) => DbExecutor::open_default(),
        // A custom target database must not auto-import real legacy data unless asked explicitly.
        (Some(path), legacy) => DbExecutor::open_with_import(path, legacy),
        (None, Some(legacy)) => {
            DbExecutor::open_with_import(vassl_tools_data::default_db_path(), Some(legacy))
        }
    }
}

fn open_main_window(startup: Startup, cx: &mut App) {
    let bounds = Bounds::centered(None, size(px(960.), px(640.)), cx);

    let opened = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(640.), px(420.))),
            window_background: WindowBackgroundAppearance::Blurred,
            app_id: Some(APP_ID.into()),
            titlebar: Some(TitlebarOptions {
                title: Some(APP_NAME.into()),
                appears_transparent: true,
                ..Default::default()
            }),
            ..Default::default()
        },
        |window, cx| {
            window.set_background_appearance(WindowBackgroundAppearance::Blurred);
            let view = cx.new(|cx| RootView::new(startup, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    );
    if let Err(err) = opened {
        eprintln!("VASSL Tools could not open its window: {err:#}");
        cx.quit();
    }
}
