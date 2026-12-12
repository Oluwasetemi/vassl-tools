use gpui::{
    actions, prelude::*, px, size, App, Bounds, KeyBinding, Menu, MenuItem, QuitMode,
    TitlebarOptions, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use gpui_component::Root;
use gpui_platform::application;
use std::path::PathBuf;
use vassl_tools_data::DbExecutor;
use vassl_tools_ui::{RootView, Startup};

actions!(vassl_tools, [Quit]);

const APP_NAME: &str = "VASSL Tools";
const APP_ID: &str = "dev.oluwasetemi.vassl-tools";

fn main() {
    application()
        .with_assets(gpui_kit_assets::Assets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            gpui_component::init(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("ctrl-q", Quit, None),
            ]);
            cx.set_menus([Menu::new(APP_NAME).items([MenuItem::action("Quit VASSL Tools", Quit)])]);

            // Open (and, on first run, import into) the database before the first frame so the
            // window can show sign-in, an import summary, or a clear error straight away.
            let startup = open_database();
            open_main_window(startup, cx);
            cx.activate(true);
        });
}

/// Opens the per-user database. `VASSL_DB_PATH` and `VASSL_LEGACY_DB_PATH` point the app at other
/// files, which keeps development and support sessions away from real data.
fn open_database() -> Startup {
    let path = std::env::var_os("VASSL_DB_PATH").map(PathBuf::from);
    let legacy = std::env::var_os("VASSL_LEGACY_DB_PATH").map(PathBuf::from);
    match (path, legacy) {
        (None, None) => DbExecutor::open_default(),
        (path, legacy) => DbExecutor::open_with_import(
            path.unwrap_or_else(vassl_tools_data::default_db_path),
            legacy.or_else(vassl_tools_data::find_legacy_database),
        ),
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
