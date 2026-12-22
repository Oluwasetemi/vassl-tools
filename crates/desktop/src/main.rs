use gpui::{
    actions, prelude::*, px, size, App, Bounds, KeyBinding, Menu, MenuItem, OsAction, QuitMode,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use gpui_component::{input, GlobalState, Root};
use gpui_platform::application;
use std::path::PathBuf;
use vassl_tools_data::DbExecutor;
use vassl_tools_ui::{
    actions::{
        self as app_actions, CheckForUpdates, NewRecord, OpenSearch, RefreshMenus, ShowAbout,
        ShowAuditLog, ShowChangelog, ShowDashboard, ShowHelp, ShowInventory, ShowPricebook,
        ShowProjects, ShowQuotations, ShowSettings, ShowSuppliers, ZoomIn, ZoomOut,
    },
    RootView, Startup,
};

actions!(
    vassl_tools,
    [Quit, Hide, HideOthers, ShowAll, Minimize, Zoom]
);

const APP_NAME: &str = "VASSL Tools";
const APP_ID: &str = "dev.oluwasetemi.vassl-tools";

/// Daily log files kept before the oldest is deleted.
const LOG_FILES_KEPT: usize = 14;

fn main() {
    // Held until the app exits so buffered log lines are written out.
    let _log_guard = init_logging();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "VASSL Tools starting");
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
            cx.bind_keys(app_actions::default_key_bindings());
            if cfg!(target_os = "macos") {
                bind_window_commands(cx);
            }
            set_menus(cx);
            // Sent after a shortcut changes.
            cx.on_action(|_: &RefreshMenus, cx| set_menus(cx));

            // Open (and, on first run, import into) the database before the first frame so the
            // window can show sign-in, an import summary, or a clear error straight away.
            let startup = open_database();
            open_main_window(startup, cx);
            cx.activate(true);
        });
}

/// Hiding and the Window menu, which macOS apps are expected to have.
fn bind_window_commands(cx: &mut App) {
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| with_window(cx, Window::minimize_window));
    cx.on_action(|_: &Zoom, cx| with_window(cx, Window::zoom_window));
    cx.bind_keys([
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
    ]);
}

fn with_window(cx: &mut App, run: fn(&Window)) {
    // Deferred: the window is busy while it dispatches the command.
    cx.defer(move |cx| {
        if let Some(window) = cx.active_window() {
            window.update(cx, |_, window, _| run(window)).ok();
        }
    });
}

/// macOS shows these in the system menu bar; elsewhere the window draws them itself.
fn set_menus(cx: &mut App) {
    cx.set_menus(menus());
    if !cfg!(target_os = "macos") {
        let owned = menus().into_iter().map(Menu::owned).collect();
        GlobalState::global_mut(cx).set_app_menus(owned);
    }
}

fn menus() -> Vec<Menu> {
    let mac = cfg!(target_os = "macos");
    let mut app_items = vec![
        MenuItem::action("About VASSL Tools", ShowAbout),
        MenuItem::action("Settings…", ShowSettings),
        MenuItem::action("Check for Updates…", CheckForUpdates),
        MenuItem::separator(),
    ];
    if mac {
        app_items.extend([
            MenuItem::action("Hide VASSL Tools", Hide),
            MenuItem::action("Hide Others", HideOthers),
            MenuItem::action("Show All", ShowAll),
            MenuItem::separator(),
        ]);
    }
    app_items.push(MenuItem::action("Quit VASSL Tools", Quit));

    let mut menus = vec![
        Menu::new(APP_NAME).items(app_items),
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
        Menu::new("View").items([
            MenuItem::action("Larger Text", ZoomIn),
            MenuItem::action("Smaller Text", ZoomOut),
        ]),
    ];
    if mac {
        menus.push(Menu::new("Window").items([
            MenuItem::action("Minimize", Minimize),
            MenuItem::action("Zoom", Zoom),
        ]));
    }
    menus.push(Menu::new("Help").items([
        MenuItem::action("VASSL Tools Help", ShowHelp),
        MenuItem::action("What's New", ShowChangelog),
    ]));
    menus
}

/// Writes logs to `<data_local_dir>/VASSL/logs/vassl-tools.<date>.log` (or a `logs` folder beside
/// `VASSL_DB_PATH` when that is set), one file a day, keeping
/// the last [`LOG_FILES_KEPT`]. `VASSL_LOG` sets the level filter (default `info`). Panics are
/// logged too, so a crash leaves a trace. Logging never stops the app: if the folder cannot be
/// created, logs go to stderr only.
fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    use tracing_subscriber::{fmt, prelude::*, EnvFilter};

    let filter = EnvFilter::try_from_env("VASSL_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    let stderr = fmt::layer().with_writer(std::io::stderr);
    // A run pointed at another database (development, support) logs beside it, not into the
    // real log folder.
    let dir = non_empty_env_path("VASSL_DB_PATH")
        .map(|db| vassl_tools_data::logs_dir_for(&db))
        .unwrap_or_else(vassl_tools_data::logs_dir);
    let file = std::fs::create_dir_all(&dir)
        .map_err(as_text)
        .and_then(|()| {
            tracing_appender::rolling::Builder::new()
                .rotation(tracing_appender::rolling::Rotation::DAILY)
                .filename_prefix("vassl-tools")
                .filename_suffix("log")
                .max_log_files(LOG_FILES_KEPT)
                .build(&dir)
                .map_err(as_text)
        });
    let (file_layer, guard) = match file {
        Ok(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            (
                Some(fmt::layer().with_ansi(false).with_writer(writer)),
                Some(guard),
            )
        }
        Err(err) => {
            eprintln!(
                "VASSL Tools could not write logs to {}: {err}",
                dir.display()
            );
            (None, None)
        }
    };
    tracing_subscriber::registry()
        .with(filter)
        .with(stderr)
        .with(file_layer)
        .init();

    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        tracing::error!(thread = ?std::thread::current().name(), "panic: {info}");
        previous(info);
    }));
    guard
}

fn as_text(err: impl std::fmt::Display) -> String {
    err.to_string()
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
    let opened = match (path, legacy) {
        (None, None) => DbExecutor::open_default(),
        // A custom target database must not auto-import real legacy data unless asked explicitly.
        (Some(path), legacy) => DbExecutor::open_with_import(path, legacy),
        (None, Some(legacy)) => {
            DbExecutor::open_with_import(vassl_tools_data::default_db_path(), Some(legacy))
        }
    };
    if let Err(err) = &opened {
        tracing::error!("startup failed: {err:#}");
    }
    opened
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
                // macOS keeps its traffic lights over the app. Elsewhere the system title bar
                // stays, since it carries the minimise, maximise and close buttons.
                appears_transparent: cfg!(target_os = "macos"),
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
        tracing::error!("VASSL Tools could not open its window: {err:#}");
        cx.quit();
    }
}
