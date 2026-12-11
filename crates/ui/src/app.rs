use vassl_tools_core::{AuthUser, Permission};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Home,
    Inventory,
    Pricebook,
    Quotations,
    Suppliers,
    Settings,
}

impl Section {
    pub const ALL: [Self; 6] = [
        Self::Home,
        Self::Inventory,
        Self::Pricebook,
        Self::Quotations,
        Self::Suppliers,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Dashboard",
            Self::Inventory => "Inventory",
            Self::Pricebook => "Pricebook",
            Self::Quotations => "Quotations",
            Self::Suppliers => "Suppliers",
            Self::Settings => "Settings",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Home => "A command center for security systems supply operations.",
            Self::Inventory => "Track stock, reorder points, and movement history.",
            Self::Pricebook => "Maintain vendor pricing and landed-cost assumptions.",
            Self::Quotations => "Build fast, traceable customer quotations.",
            Self::Suppliers => "Keep supplier contacts, terms, and reliability notes nearby.",
            Self::Settings => "Configure workspace preferences and data sources.",
        }
    }
}

impl Section {
    /// The grant a user needs to open this section, if any.
    pub fn required_permission(self) -> Option<Permission> {
        match self {
            Self::Inventory => Some(Permission::Inventory),
            Self::Pricebook => Some(Permission::Pricebook),
            Self::Quotations => Some(Permission::Quotations),
            Self::Home | Self::Suppliers | Self::Settings => None,
        }
    }

    pub fn is_visible_to(self, user: &AuthUser) -> bool {
        self.required_permission()
            .is_none_or(|permission| user.can(permission))
    }

    /// The sections `user` may open, in sidebar order.
    pub fn visible_to(user: &AuthUser) -> impl Iterator<Item = Self> + '_ {
        Self::ALL
            .into_iter()
            .filter(move |section| section.is_visible_to(user))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Metric {
    pub label: &'static str,
    pub value: &'static str,
    pub detail: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Activity {
    pub title: &'static str,
    pub body: &'static str,
    pub tone: ActivityTone,
}

#[derive(Clone, Copy, Debug)]
pub enum ActivityTone {
    Good,
    Warning,
    Info,
}

#[derive(Debug)]
pub struct AppState {
    pub selected_section: Section,
    pub launches: u32,
    pub db_status: &'static str,
    pub sidebar_collapsed: bool,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            selected_section: Section::Home,
            launches: 0,
            db_status: "WAL background worker ready",
            sidebar_collapsed: false,
        }
    }

    pub fn select(&mut self, section: Section) {
        self.selected_section = section;
    }

    /// Keeps the current section if `user` may see it, otherwise falls back to the dashboard.
    pub fn restrict_to(&mut self, user: &AuthUser) {
        if !self.selected_section.is_visible_to(user) {
            self.selected_section = Section::Home;
        }
    }

    pub fn record_launch(&mut self) {
        self.launches += 1;
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
    }

    pub fn metrics(&self) -> [Metric; 4] {
        [
            Metric {
                label: "Core modules",
                value: "5",
                detail: "inventory, pricebook, quotations, suppliers, settings",
            },
            Metric {
                label: "Database mode",
                value: "WAL",
                detail: self.db_status,
            },
            Metric {
                label: "Client shell",
                value: "Components",
                detail: "sleek reusable components and app chrome",
            },
            Metric {
                label: "Instance model",
                value: "Per worker",
                detail: "each organization worker can run an isolated database",
            },
        ]
    }

    pub fn activities(&self) -> [Activity; 3] {
        [
            Activity {
                title: "Old app parity mapped",
                body: "Domain structs and schema cover products, stock entries, projects, quotations, price book entries, suppliers, settings, and audit log.",
                tone: ActivityTone::Good,
            },
            Activity {
                title: "Non-blocking persistence",
                body: "The UI will talk to a database worker through command channels so reads and writes never run on the render path.",
                tone: ActivityTone::Info,
            },
            Activity {
                title: "Next implementation slices",
                body: "Move each module into its own store + view package, then replace preview cards with live query-backed tables and forms.",
                tone: ActivityTone::Warning,
            },
        ]
    }
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vassl_tools_core::{AccountStatus, Permissions};

    #[test]
    fn selecting_a_section_updates_state() {
        let mut state = AppState::new();
        state.select(Section::Suppliers);
        assert_eq!(state.selected_section, Section::Suppliers);
    }

    fn clerk(permissions: Permissions) -> AuthUser {
        AuthUser {
            id: 2,
            username: "clerk".into(),
            is_admin: false,
            permissions,
            must_change_password: false,
            status: AccountStatus::Active,
        }
    }

    #[test]
    fn sections_follow_user_permissions() {
        let user = clerk(Permissions {
            quotations: true,
            ..Permissions::default()
        });
        let visible: Vec<_> = Section::visible_to(&user).collect();
        assert_eq!(
            visible,
            vec![
                Section::Home,
                Section::Quotations,
                Section::Suppliers,
                Section::Settings
            ]
        );
    }

    #[test]
    fn hidden_section_falls_back_to_dashboard() {
        let mut state = AppState::new();
        state.select(Section::Inventory);
        state.restrict_to(&clerk(Permissions::default()));
        assert_eq!(state.selected_section, Section::Home);
    }
}
