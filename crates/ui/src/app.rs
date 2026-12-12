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
            Self::Home => "A command center for vessel supply operations.",
            Self::Inventory => "Track stock, reorder points, and movement history.",
            Self::Pricebook => "Maintain vendor pricing and landed-cost assumptions.",
            Self::Quotations => "Build fast, traceable customer quotations.",
            Self::Suppliers => "Keep supplier contacts, terms, and reliability notes nearby.",
            Self::Settings => "Configure workspace preferences and data sources.",
        }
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

    #[test]
    fn selecting_a_section_updates_state() {
        let mut state = AppState::new();
        state.select(Section::Suppliers);
        assert_eq!(state.selected_section, Section::Suppliers);
    }
}
