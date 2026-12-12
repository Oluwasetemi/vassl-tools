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
    ]
);

/// The default shortcuts. `secondary` is Cmd on macOS and Ctrl elsewhere.
pub fn key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("secondary-k", OpenSearch, None),
        KeyBinding::new("secondary-shift-f", OpenSearch, None),
        KeyBinding::new("secondary-n", NewRecord, None),
        KeyBinding::new("secondary-0", ShowDashboard, None),
        KeyBinding::new("secondary-1", ShowInventory, None),
        KeyBinding::new("secondary-2", ShowQuotations, None),
        KeyBinding::new("secondary-3", ShowPricebook, None),
        KeyBinding::new("secondary-4", ShowSuppliers, None),
        KeyBinding::new("secondary-5", ShowProjects, None),
        KeyBinding::new("secondary-shift-a", ShowAuditLog, None),
        KeyBinding::new("secondary-,", ShowSettings, None),
    ]
}
