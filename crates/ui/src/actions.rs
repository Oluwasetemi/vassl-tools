//! Window-level commands. The desktop shell binds keys and menu items to these; [`RootView`]
//! handles them while someone is signed in.
//!
//! [`RootView`]: crate::RootView

use gpui::{actions, KeyBinding};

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
    ]
);

/// A default shortcut as Settings lists it.
pub struct Shortcut {
    /// Keystroke in `KeyBinding` syntax; `secondary` is Cmd on macOS and Ctrl elsewhere.
    pub keys: &'static str,
    pub label: &'static str,
    pub description: &'static str,
}

/// Every default shortcut, in the order Settings lists them. [`key_bindings`] binds these keys.
pub const SHORTCUTS: [Shortcut; 11] = [
    Shortcut {
        keys: "secondary-k",
        label: "Search",
        description: "Find products, suppliers, projects and quotations.",
    },
    Shortcut {
        keys: "secondary-shift-f",
        label: "Search (alternative)",
        description: "The shortcut the previous app used for search.",
    },
    Shortcut {
        keys: "secondary-n",
        label: "New record",
        description: "Runs the current page's main button, such as New product.",
    },
    Shortcut {
        keys: "secondary-0",
        label: "Dashboard",
        description: "Go to the dashboard.",
    },
    Shortcut {
        keys: "secondary-1",
        label: "Inventory",
        description: "Go to inventory.",
    },
    Shortcut {
        keys: "secondary-2",
        label: "Quotations",
        description: "Go to quotations.",
    },
    Shortcut {
        keys: "secondary-3",
        label: "Pricebook",
        description: "Go to the price book.",
    },
    Shortcut {
        keys: "secondary-4",
        label: "Suppliers",
        description: "Go to suppliers.",
    },
    Shortcut {
        keys: "secondary-5",
        label: "Projects",
        description: "Go to projects.",
    },
    Shortcut {
        keys: "secondary-shift-a",
        label: "Audit log",
        description: "Go to the audit log (administrators).",
    },
    Shortcut {
        keys: "secondary-,",
        label: "Settings",
        description: "Open Settings.",
    },
];

/// The default shortcuts, one per entry of [`SHORTCUTS`].
pub fn key_bindings() -> Vec<KeyBinding> {
    let [search, search_alt, new, dashboard, inventory, quotations, pricebook, suppliers, projects, audit, settings] =
        SHORTCUTS.map(|shortcut| shortcut.keys);
    vec![
        // Bound last so it wins when a menu or hint shows the search shortcut.
        KeyBinding::new(search_alt, OpenSearch, None),
        KeyBinding::new(search, OpenSearch, None),
        KeyBinding::new(new, NewRecord, None),
        KeyBinding::new(dashboard, ShowDashboard, None),
        KeyBinding::new(inventory, ShowInventory, None),
        KeyBinding::new(quotations, ShowQuotations, None),
        KeyBinding::new(pricebook, ShowPricebook, None),
        KeyBinding::new(suppliers, ShowSuppliers, None),
        KeyBinding::new(projects, ShowProjects, None),
        KeyBinding::new(audit, ShowAuditLog, None),
        KeyBinding::new(settings, ShowSettings, None),
    ]
}
