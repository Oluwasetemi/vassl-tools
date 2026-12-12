use std::collections::HashSet;

use vassl_tools_core::{AuthUser, Permission};

use crate::nav::SidebarGroup;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    Home,
    Inventory,
    Pricebook,
    Quotations,
    Projects,
    Suppliers,
    AuditLog,
    Settings,
}

impl Section {
    pub const ALL: [Self; 8] = [
        Self::Home,
        Self::Inventory,
        Self::Pricebook,
        Self::Quotations,
        Self::Projects,
        Self::Suppliers,
        Self::AuditLog,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "Dashboard",
            Self::Inventory => "Inventory",
            Self::Pricebook => "Pricebook",
            Self::Quotations => "Quotations",
            Self::Projects => "Projects",
            Self::Suppliers => "Suppliers",
            Self::AuditLog => "Audit log",
            Self::Settings => "Settings",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::Home => "A command center for security systems supply operations.",
            Self::Inventory => "Track stock, reorder points, and movement history.",
            Self::Pricebook => "Maintain vendor pricing and landed-cost assumptions.",
            Self::Quotations => "Build fast, traceable customer quotations.",
            Self::Projects => "Client jobs that group quotations and the stock they use.",
            Self::Suppliers => "Keep supplier contacts, terms, and reliability notes nearby.",
            Self::AuditLog => "Who changed what, and when. Visible to administrators only.",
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
            Self::Quotations | Self::Projects => Some(Permission::Quotations),
            Self::AuditLog => Some(Permission::Admin),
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

/// Navigation state that outlives a sign-in.
#[derive(Debug, Default)]
pub struct AppState {
    pub selected_section: Section,
    /// Where closing Settings returns to.
    pub before_settings: Section,
    pub sidebar_collapsed: bool,
    /// Sidebar headings whose rows are folded away.
    pub folded_groups: HashSet<SidebarGroup>,
}

impl AppState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn select(&mut self, section: Section) {
        if section == Section::Settings && self.selected_section != Section::Settings {
            self.before_settings = self.selected_section;
        }
        self.selected_section = section;
    }

    /// Keeps the current section if `user` may see it, otherwise falls back to the dashboard.
    pub fn restrict_to(&mut self, user: &AuthUser) {
        if !self.selected_section.is_visible_to(user) {
            self.selected_section = Section::Home;
        }
        if !self.before_settings.is_visible_to(user) {
            self.before_settings = Section::Home;
        }
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
    }

    /// Folds `group` away, or opens it again.
    pub fn toggle_group(&mut self, group: SidebarGroup) {
        if !self.folded_groups.remove(&group) {
            self.folded_groups.insert(group);
        }
    }

    pub fn is_folded(&self, group: SidebarGroup) -> bool {
        self.folded_groups.contains(&group)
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
                Section::Projects,
                Section::Suppliers,
                Section::Settings
            ]
        );
    }

    #[test]
    fn closing_settings_returns_where_it_was_opened() {
        let mut state = AppState::new();
        state.select(Section::Projects);
        state.select(Section::Settings);
        state.select(Section::Settings);
        assert_eq!(state.before_settings, Section::Projects);
    }

    #[test]
    fn sidebar_groups_fold_and_unfold() {
        let mut state = AppState::new();
        assert!(!state.is_folded(SidebarGroup::Catalog));
        state.toggle_group(SidebarGroup::Catalog);
        assert!(state.is_folded(SidebarGroup::Catalog));
        assert!(!state.is_folded(SidebarGroup::Sales));
        state.toggle_group(SidebarGroup::Catalog);
        assert!(!state.is_folded(SidebarGroup::Catalog));
    }

    #[test]
    fn hidden_section_falls_back_to_dashboard() {
        let mut state = AppState::new();
        state.select(Section::Inventory);
        state.restrict_to(&clerk(Permissions::default()));
        assert_eq!(state.selected_section, Section::Home);
    }
}
