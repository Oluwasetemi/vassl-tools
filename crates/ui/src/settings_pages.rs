//! What the Settings screen shows: its pages, grouped in the navigation, and the rows on each.
//! Kept free of GPUI so the search and layout rules can be tested directly.

use vassl_tools_core::{AuthUser, Permission};

use crate::help::Document;

/// A page of Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsPage {
    #[default]
    General,
    Inventory,
    PriceBook,
    Quotations,
    Appearance,
    Shortcuts,
    Help,
    WhatsNew,
    License,
    About,
    Users,
    Data,
}

/// A heading in the navigation and the pages under it.
pub(crate) struct NavGroup {
    /// `None` for the first group, which sits directly under the search field.
    pub heading: Option<&'static str>,
    pub pages: &'static [SettingsPage],
}

pub(crate) const NAV: [NavGroup; 4] = [
    NavGroup {
        heading: None,
        pages: &[SettingsPage::General],
    },
    NavGroup {
        heading: Some("Defaults"),
        pages: &[
            SettingsPage::Inventory,
            SettingsPage::PriceBook,
            SettingsPage::Quotations,
        ],
    },
    NavGroup {
        heading: Some("App"),
        pages: &[
            SettingsPage::Appearance,
            SettingsPage::Shortcuts,
            SettingsPage::Help,
            SettingsPage::WhatsNew,
            SettingsPage::License,
            SettingsPage::About,
        ],
    },
    NavGroup {
        heading: Some("Admin"),
        pages: &[SettingsPage::Users, SettingsPage::Data],
    },
];

/// The control a row shows on its right.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Control {
    Username,
    Role,
    ChangePassword,
    SignOut,
    LowStock,
    DefaultUnit,
    SkuAuto,
    SkuFields,
    SkuSeparator,
    Theme,
    Font,
    TextSize,
    /// A document filling the whole card.
    Document(Document),
    LastBackup,
    Reset,
    Currency,
    ExchangeRate,
    Markup,
    QuotePrefix,
    Gct,
    ValidityDays,
    NotesTemplate,
    /// The shortcut at this index of [`crate::actions::SHORTCUTS`].
    Shortcut(usize),
    ResetShortcuts,
    LicenseEdition,
    LicenseExpiry,
    LicenseKey,
    Version,
    Updates,
    DataFile,
    Logs,
    AddUser,
    /// Expands to one row per account.
    Users,
    RevealDataFile,
    BackUp,
    Restore,
    Import,
}

pub(crate) struct Row {
    pub title: &'static str,
    pub description: &'static str,
    pub control: Control,
}

/// A heading on the page and the card of rows under it.
pub(crate) struct Section {
    pub heading: &'static str,
    pub rows: Vec<Row>,
}

const fn row(title: &'static str, description: &'static str, control: Control) -> Row {
    Row {
        title,
        description,
        control,
    }
}

impl SettingsPage {
    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Inventory => "Inventory",
            Self::PriceBook => "Price book",
            Self::Quotations => "Quotations",
            Self::Appearance => "Appearance",
            Self::Shortcuts => "Keyboard shortcuts",
            Self::Help => "Help",
            Self::WhatsNew => "What's new",
            Self::License => "License",
            Self::About => "About",
            Self::Users => "Users",
            Self::Data => "Data",
        }
    }

    /// Whether the page edits saved workspace defaults, so it offers Save and Restore defaults.
    pub fn edits_defaults(self) -> bool {
        self.group().is_some()
    }

    /// The saved defaults this page edits; Save checks and writes only these.
    pub fn group(self) -> Option<vassl_tools_core::SettingsGroup> {
        match self {
            Self::Inventory => Some(vassl_tools_core::SettingsGroup::Inventory),
            Self::PriceBook => Some(vassl_tools_core::SettingsGroup::PriceBook),
            Self::Quotations => Some(vassl_tools_core::SettingsGroup::Quotations),
            _ => None,
        }
    }

    pub fn sections(self) -> Vec<Section> {
        match self {
            Self::General => vec![
                Section {
                    heading: "Account",
                    rows: vec![
                        row(
                            "Signed in as",
                            "Every change you make is recorded under this name in the audit log.",
                            Control::Username,
                        ),
                        row(
                            "Role",
                            "Administrators can do everything; staff see only what they were granted.",
                            Control::Role,
                        ),
                    ],
                },
                Section {
                    heading: "Security",
                    rows: vec![
                        row(
                            "Password",
                            "Change the password you sign in with.",
                            Control::ChangePassword,
                        ),
                        row(
                            "Sign out",
                            "Return to the sign-in screen. Nothing unsaved is kept.",
                            Control::SignOut,
                        ),
                    ],
                },
            ],
            Self::Inventory => vec![
                Section {
                    heading: "Stock",
                    rows: vec![
                        row(
                            "Low stock level",
                            "The minimum for products that set none of their own. 0 means no minimum.",
                            Control::LowStock,
                        ),
                        row(
                            "Default unit",
                            "What new products are counted in.",
                            Control::DefaultUnit,
                        ),
                    ],
                },
                Section {
                    heading: "SKU format",
                    rows: vec![
                        row(
                            "Use this format",
                            "Make a blank SKU from the fields below. Off, the part or model number is used.",
                            Control::SkuAuto,
                        ),
                        row(
                            "Fields",
                            "In order, separated by commas: name, category, model_number, part_number.",
                            Control::SkuFields,
                        ),
                        row("Separator", "Put between the fields.", Control::SkuSeparator),
                    ],
                },
            ],
            Self::Appearance => vec![Section {
                heading: "Display",
                rows: vec![
                    row("Theme", "Dark or light.", Control::Theme),
                    row("Font", "Used throughout the app.", Control::Font),
                    row(
                        "Text size",
                        "Scales text and spacing.",
                        Control::TextSize,
                    ),
                ],
            }],
            Self::Help => vec![Section {
                heading: "User guide",
                rows: vec![row(
                    "User guide",
                    "How to use VASSL Tools.",
                    Control::Document(Document::UserGuide),
                )],
            }],
            Self::WhatsNew => vec![Section {
                heading: "Release notes",
                rows: vec![row(
                    "Release notes",
                    "What changed in each version.",
                    Control::Document(Document::Changelog),
                )],
            }],
            Self::PriceBook => vec![Section {
                heading: "Pricing",
                rows: vec![
                    row(
                        "Currency",
                        "The currency new price entries are recorded in.",
                        Control::Currency,
                    ),
                    row(
                        "USD to JMD rate",
                        "Used to show Jamaican dollar totals and as the rate on new quotations.",
                        Control::ExchangeRate,
                    ),
                    row(
                        "Default markup",
                        "Percent added to landed cost when a new price is entered.",
                        Control::Markup,
                    ),
                ],
            }],
            Self::Quotations => vec![
                Section {
                    heading: "Numbering",
                    rows: vec![row(
                        "Number prefix",
                        "Starts every new quotation number, as in VASSL-2026-0001.",
                        Control::QuotePrefix,
                    )],
                },
                Section {
                    heading: "New quotations",
                    rows: vec![
                        row(
                            "GCT",
                            "General consumption tax percent applied to the subtotal.",
                            Control::Gct,
                        ),
                        row(
                            "Validity",
                            "How many days a quotation stays valid after its date.",
                            Control::ValidityDays,
                        ),
                        row(
                            "Notes template",
                            "Printed under every new quotation; each one can still be edited.",
                            Control::NotesTemplate,
                        ),
                    ],
                },
            ],
            Self::Shortcuts => vec![Section {
                heading: "Shortcuts",
                rows: crate::actions::SHORTCUTS
                    .iter()
                    .enumerate()
                    .map(|(index, shortcut)| {
                        row(shortcut.label, shortcut.description, Control::Shortcut(index))
                    })
                    .chain([row(
                        "Reset all shortcuts",
                        "Puts every key back to its default.",
                        Control::ResetShortcuts,
                    )])
                    .collect(),
            }],
            Self::License => vec![Section {
                heading: "This computer",
                rows: vec![
                    row(
                        "Edition",
                        "What the license key on this computer covers.",
                        Control::LicenseEdition,
                    ),
                    row(
                        "Expires",
                        "The last day the key works.",
                        Control::LicenseExpiry,
                    ),
                    row(
                        "License key",
                        "Only the last five characters are shown.",
                        Control::LicenseKey,
                    ),
                ],
            }],
            Self::About => vec![Section {
                heading: "VASSL Tools",
                rows: vec![
                    row("Version", "The build you are running.", Control::Version),
                    row(
                        "Updates",
                        "New versions are checked for after launch and installed when you restart.",
                        Control::Updates,
                    ),
                    row(
                        "Data file",
                        "Everything is saved in this SQLite file on this computer.",
                        Control::DataFile,
                    ),
                    row(
                        "Logs",
                        "What the app did and any errors, one file a day for two weeks. Send these when reporting a problem.",
                        Control::Logs,
                    ),
                ],
            }],
            Self::Users => vec![Section {
                heading: "Team",
                rows: vec![
                    row(
                        "Add a user",
                        "Create a staff account with a temporary password and the access it needs.",
                        Control::AddUser,
                    ),
                    row(
                        "Accounts",
                        "Everyone who can sign in, their access and whether they are active.",
                        Control::Users,
                    ),
                ],
            }],
            Self::Data => vec![
                Section {
                    heading: "Storage",
                    rows: vec![row(
                        "Data file",
                        "Everything is saved in this SQLite file on this computer.",
                        Control::RevealDataFile,
                    )],
                },
                Section {
                    heading: "Backups",
                    rows: vec![
                        row(
                            "Last backup",
                            "When a copy was last saved from this computer.",
                            Control::LastBackup,
                        ),
                        row(
                            "Back up now",
                            "Save a complete copy of the data, safe to take while the app is open.",
                            Control::BackUp,
                        ),
                        row(
                            "Restore from backup",
                            "Replace all data with a backup. The current data is kept beside it.",
                            Control::Restore,
                        ),
                    ],
                },
                Section {
                    heading: "Reset",
                    rows: vec![row(
                        "Reset all data",
                        "Start again with an empty database. The current data is kept beside it.",
                        Control::Reset,
                    )],
                },
                Section {
                    heading: "Import",
                    rows: vec![row(
                        "Import spreadsheet",
                        "Add or update products and prices from an Excel or ODS spreadsheet (.xlsx, .xls, .ods). Prices with no Currency column are read as JMD.",
                        Control::Import,
                    )],
                },
            ],
        }
    }

    /// Whether `user` may open this page.
    pub fn is_visible_to(self, user: &AuthUser) -> bool {
        !matches!(self, Self::Users | Self::Data) || user.can(Permission::Admin)
    }

    /// The page's sections, keeping only rows that match `query` (all of them when the page's
    /// own name matches). Sections left without rows are dropped.
    pub fn matching(self, query: &str) -> Vec<Section> {
        let query = query.trim().to_lowercase();
        let page_matches = query.is_empty() || self.label().to_lowercase().contains(&query);
        self.sections()
            .into_iter()
            .filter_map(|mut section| {
                if !page_matches && !section.heading.to_lowercase().contains(&query) {
                    section.rows.retain(|row| {
                        row.title.to_lowercase().contains(&query)
                            || row.description.to_lowercase().contains(&query)
                    });
                }
                (!section.rows.is_empty()).then_some(section)
            })
            .collect()
    }
}

/// The navigation as it should look for `query`: groups with the pages that still match.
pub(crate) fn visible_nav(
    query: &str,
    user: &AuthUser,
) -> Vec<(Option<&'static str>, Vec<SettingsPage>)> {
    NAV.iter()
        .filter_map(|group| {
            let pages: Vec<_> = group
                .pages
                .iter()
                .copied()
                .filter(|page| page.is_visible_to(user) && !page.matching(query).is_empty())
                .collect();
            (!pages.is_empty()).then_some((group.heading, pages))
        })
        .collect()
}

/// The page Settings should show for `query`: the selected page while it still matches,
/// otherwise the first page left in the navigation. `None` when nothing matches.
pub(crate) fn shown_page(
    selected: SettingsPage,
    query: &str,
    user: &AuthUser,
) -> Option<SettingsPage> {
    let pages: Vec<_> = visible_nav(query, user)
        .into_iter()
        .flat_map(|(_, pages)| pages)
        .collect();
    pages
        .contains(&selected)
        .then_some(selected)
        .or_else(|| pages.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use vassl_tools_core::{AccountStatus, Permissions};

    fn user(is_admin: bool) -> AuthUser {
        AuthUser {
            id: 1,
            username: "someone".into(),
            is_admin,
            permissions: Permissions::ALL,
            must_change_password: false,
            status: AccountStatus::Active,
        }
    }

    #[test]
    fn admin_pages_are_for_administrators_only() {
        for page in [SettingsPage::Users, SettingsPage::Data] {
            assert!(visible_nav("", &user(true))
                .iter()
                .any(|(_, pages)| pages.contains(&page)));
            assert!(!visible_nav("", &user(false))
                .iter()
                .any(|(_, pages)| pages.contains(&page)));
        }
    }

    #[test]
    fn search_shows_the_selected_page_while_it_matches_else_the_first_match() {
        let admin = user(true);
        assert_eq!(
            shown_page(SettingsPage::General, "", &admin),
            Some(SettingsPage::General)
        );
        // "logs" only matches the About page's Show logs row.
        assert_eq!(
            shown_page(SettingsPage::General, "logs", &admin),
            Some(SettingsPage::About)
        );
        assert_eq!(
            shown_page(SettingsPage::About, "logs", &admin),
            Some(SettingsPage::About)
        );
        assert_eq!(
            shown_page(SettingsPage::General, "zzzz-nothing", &admin),
            None
        );
        // A staff member is never sent to an admin page, even by a search that names it.
        assert_ne!(
            shown_page(SettingsPage::General, "backup", &user(false)),
            Some(SettingsPage::Data)
        );
    }

    #[test]
    fn every_page_is_in_the_navigation_once() {
        let listed: Vec<_> = NAV.iter().flat_map(|group| group.pages.iter()).collect();
        for page in [
            SettingsPage::General,
            SettingsPage::Inventory,
            SettingsPage::PriceBook,
            SettingsPage::Quotations,
            SettingsPage::Appearance,
            SettingsPage::Shortcuts,
            SettingsPage::Help,
            SettingsPage::WhatsNew,
            SettingsPage::License,
            SettingsPage::About,
            SettingsPage::Users,
            SettingsPage::Data,
        ] {
            assert_eq!(listed.iter().filter(|p| ***p == page).count(), 1);
        }
    }

    #[test]
    fn search_keeps_matching_rows_only() {
        let sections = SettingsPage::Quotations.matching("gct");
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].rows.len(), 1);
        assert_eq!(sections[0].rows[0].control, Control::Gct);
    }

    #[test]
    fn page_name_match_keeps_the_whole_page() {
        let rows: usize = SettingsPage::PriceBook
            .matching("price")
            .iter()
            .map(|section| section.rows.len())
            .sum();
        assert_eq!(rows, 3);
    }

    #[test]
    fn navigation_hides_pages_and_groups_without_matches() {
        let nav = visible_nav("markup", &user(true));
        assert_eq!(nav, vec![(Some("Defaults"), vec![SettingsPage::PriceBook])]);
        assert_eq!(visible_nav("", &user(true)).len(), NAV.len());
        assert!(visible_nav("zzz", &user(true)).is_empty());
    }

    #[test]
    fn only_default_pages_save() {
        assert!(SettingsPage::PriceBook.edits_defaults());
        assert!(!SettingsPage::General.edits_defaults());
    }
}
