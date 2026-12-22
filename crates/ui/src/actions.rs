//! Window-level commands. The desktop shell binds keys and menu items to these; [`RootView`]
//! handles them while someone is signed in.
//!
//! [`RootView`]: crate::RootView

use gpui::{actions, KeyBinding, Unbind};

actions!(
    vassl_tools,
    [
        /// Opens global search over products, suppliers, projects and quotations.
        OpenSearch,
        /// Runs the current page's main button, such as "New product".
        NewRecord,
        ShowDashboard,
        ShowInventory,
        ShowPricebook,
        ShowQuotations,
        ShowProjects,
        ShowSuppliers,
        ShowAuditLog,
        ShowSettings,
        /// Asks GitHub for a newer release and says what it found.
        CheckForUpdates,
        /// Closes the open form or search without saving.
        DismissOverlay,
        /// Saves the open form, like pressing its main button.
        SubmitOverlay,
        /// Makes the text larger.
        ZoomIn,
        /// Makes the text smaller.
        ZoomOut,
        /// Picks the row above the selected one.
        SelectPreviousRow,
        /// Picks the row below the selected one.
        SelectNextRow,
        /// Opens Settings on the About page.
        ShowAbout,
        /// Opens Settings on the Help page.
        ShowHelp,
        /// Opens Settings on the What's new page.
        ShowChangelog,
        /// Rebuilds the menus, so they show the current shortcuts.
        RefreshMenus,
    ]
);

/// The key context of the signed-in workspace.
pub(crate) const KEY_CONTEXT: &str = "Workspace";

/// A shortcut as Settings lists it.
pub struct Shortcut {
    /// Names the command in saved overrides.
    pub id: &'static str,
    /// Default keystroke in `KeyBinding` syntax; `secondary` is Cmd on macOS and Ctrl elsewhere.
    pub keys: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

impl Shortcut {
    /// Escape, Enter and the arrows stay as they are: text fields and lists depend on them.
    pub fn can_change(&self) -> bool {
        self.keys.starts_with("secondary-")
    }
}

/// Every shortcut, in the order Settings lists them.
pub const SHORTCUTS: [Shortcut; 18] = [
    Shortcut {
        id: "vassl::FocusSearch",
        keys: "secondary-k",
        label: "Search",
        description: "Find products, suppliers, projects and quotations.",
    },
    Shortcut {
        id: "vassl::OpenGlobalSearch",
        keys: "secondary-shift-f",
        label: "Search (alternative)",
        description: "The shortcut the previous app used for search.",
    },
    Shortcut {
        id: "vassl::Find",
        keys: "secondary-f",
        label: "Find",
        description: "Opens search, as in the previous app.",
    },
    Shortcut {
        id: "vassl::NewRecord",
        keys: "secondary-n",
        label: "New record",
        description: "Runs the current page's main button, such as New product.",
    },
    Shortcut {
        id: "vassl::OpenDashboard",
        keys: "secondary-0",
        label: "Dashboard",
        description: "Go to the dashboard.",
    },
    Shortcut {
        id: "vassl::OpenInventory",
        keys: "secondary-1",
        label: "Inventory",
        description: "Go to inventory.",
    },
    Shortcut {
        id: "vassl::OpenQuotations",
        keys: "secondary-2",
        label: "Quotations",
        description: "Go to quotations.",
    },
    Shortcut {
        id: "vassl::OpenPriceBook",
        keys: "secondary-3",
        label: "Pricebook",
        description: "Go to the price book.",
    },
    Shortcut {
        id: "vassl::OpenSuppliers",
        keys: "secondary-4",
        label: "Suppliers",
        description: "Go to suppliers.",
    },
    Shortcut {
        id: "vassl::OpenProjects",
        keys: "secondary-5",
        label: "Projects",
        description: "Go to projects.",
    },
    Shortcut {
        id: "vassl::OpenAuditLog",
        keys: "secondary-shift-a",
        label: "Audit log",
        description: "Go to the audit log (administrators).",
    },
    Shortcut {
        id: "vassl::OpenSettings",
        keys: "secondary-,",
        label: "Settings",
        description: "Open Settings.",
    },
    Shortcut {
        id: "vassl::IncreaseFontSize",
        keys: "secondary-=",
        label: "Larger text",
        description: "Make the text one step larger.",
    },
    Shortcut {
        id: "vassl::DecreaseFontSize",
        keys: "secondary--",
        label: "Smaller text",
        description: "Make the text one step smaller.",
    },
    Shortcut {
        id: "escape",
        keys: "escape",
        label: "Close form",
        description: "Closes the open form or search without saving.",
    },
    Shortcut {
        id: "enter",
        keys: "enter",
        label: "Save form",
        description:
            "Saves the open form. Multi-line notes and open lists keep Enter for themselves.",
    },
    Shortcut {
        id: "up",
        keys: "up",
        label: "Previous row",
        description: "Selects the row above in a list.",
    },
    Shortcut {
        id: "down",
        keys: "down",
        label: "Next row",
        description: "Selects the row below in a list.",
    },
];

/// The binding of `shortcut` to `keys`.
fn binding(shortcut: &Shortcut, keys: &str) -> KeyBinding {
    // No context: text inputs, lists and menus bind their keys in their own contexts, which
    // take precedence, and pass them on when they have nothing to do with them.
    match shortcut.id {
        "vassl::FocusSearch" => KeyBinding::new(keys, OpenSearch, None),
        "vassl::OpenGlobalSearch" => KeyBinding::new(keys, OpenSearch, None),
        "vassl::Find" => KeyBinding::new(keys, OpenSearch, None),
        "vassl::NewRecord" => KeyBinding::new(keys, NewRecord, None),
        "vassl::OpenDashboard" => KeyBinding::new(keys, ShowDashboard, None),
        "vassl::OpenInventory" => KeyBinding::new(keys, ShowInventory, None),
        "vassl::OpenQuotations" => KeyBinding::new(keys, ShowQuotations, None),
        "vassl::OpenPriceBook" => KeyBinding::new(keys, ShowPricebook, None),
        "vassl::OpenSuppliers" => KeyBinding::new(keys, ShowSuppliers, None),
        "vassl::OpenProjects" => KeyBinding::new(keys, ShowProjects, None),
        "vassl::OpenAuditLog" => KeyBinding::new(keys, ShowAuditLog, None),
        "vassl::OpenSettings" => KeyBinding::new(keys, ShowSettings, None),
        "vassl::IncreaseFontSize" => KeyBinding::new(keys, ZoomIn, None),
        "vassl::DecreaseFontSize" => KeyBinding::new(keys, ZoomOut, None),
        "escape" => KeyBinding::new(keys, DismissOverlay, None),
        "enter" => KeyBinding::new(keys, SubmitOverlay, None),
        // Scoped to the workspace, so an open menu or a text field keeps its own arrows.
        "up" => KeyBinding::new(keys, SelectPreviousRow, Some(KEY_CONTEXT)),
        "down" => KeyBinding::new(keys, SelectNextRow, Some(KEY_CONTEXT)),
        other => unreachable!("no action for the shortcut {other}"),
    }
}

/// Bindings for `keys`, which holds one keystroke per entry of [`SHORTCUTS`].
pub fn key_bindings(keys: &[String]) -> Vec<KeyBinding> {
    let mut bindings: Vec<_> = SHORTCUTS
        .iter()
        .zip(keys)
        .map(|(shortcut, keys)| binding(shortcut, keys))
        .collect();
    // Three keys open search. The Mac menu bar shows a command's first binding and the menus
    // drawn in the window its last, so the main key is bound at both ends.
    bindings.push(binding(&SHORTCUTS[0], &keys[0]));
    bindings
}

/// Takes back what [`key_bindings`] bound for `keys`. Each command is unbound by name, so a
/// text field or list using the same keys for something else keeps them.
pub(crate) fn release_bindings(keys: &[String]) -> Vec<KeyBinding> {
    SHORTCUTS
        .iter()
        .zip(keys)
        .map(|(shortcut, keys)| {
            let command = binding(shortcut, keys).action().name();
            KeyBinding::new(keys, Unbind(command.into()), None)
        })
        .collect()
}

/// The bindings before any override.
pub fn default_key_bindings() -> Vec<KeyBinding> {
    key_bindings(&SHORTCUTS.map(|shortcut| shortcut.keys.to_owned()))
}
