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
}

impl AppState {
    pub fn new() -> Self {
        Self {
            selected_section: Section::Home,
            launches: 0,
        }
    }

    pub fn select(&mut self, section: Section) {
        self.selected_section = section;
    }

    pub fn record_launch(&mut self) {
        self.launches += 1;
    }

    pub fn metrics(&self) -> [Metric; 4] {
        [
            Metric {
                label: "Open RFQs",
                value: "18",
                detail: "6 need price validation",
            },
            Metric {
                label: "Inventory health",
                value: "92%",
                detail: "ready for next supply run",
            },
            Metric {
                label: "Supplier coverage",
                value: "41",
                detail: "active vendors on file",
            },
            Metric {
                label: "Launch actions",
                value: if self.launches == 0 { "0" } else { "1+" },
                detail: "tracked in local UI state",
            },
        ]
    }

    pub fn activities(&self) -> [Activity; 3] {
        [
            Activity {
                title: "Quotation workspace",
                body: "Draft a responsive GPUI flow for line items, margin checks, and approvals.",
                tone: ActivityTone::Info,
            },
            Activity {
                title: "Inventory foundation",
                body: "Model stock views as focused UI modules before reconnecting persistence.",
                tone: ActivityTone::Good,
            },
            Activity {
                title: "Database integration",
                body: "Keep data adapters outside views so desktop, UI, and domain logic stay testable.",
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
