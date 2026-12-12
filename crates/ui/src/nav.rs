//! What the sidebar shows, worked out apart from how it is drawn: which sections sit under which
//! heading, the counts beside them, and the short labels of its rows.

use chrono::{DateTime, NaiveDateTime, Utc};
use vassl_tools_core::{AuthUser, Permission, ProjectStatus, QuotationStatus};

use crate::{app::Section, workspace::Workspace};

/// A heading in the sidebar whose rows fold away when it is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SidebarGroup {
    Sales,
    Catalog,
    Admin,
    Recent,
}

impl SidebarGroup {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sales => "Sales",
            Self::Catalog => "Catalog",
            Self::Admin => "Workspace",
            Self::Recent => "Recent quotations",
        }
    }
}

/// The heading `section` is listed under; the dashboard sits above every heading.
pub fn group_of(section: Section) -> Option<SidebarGroup> {
    match section {
        Section::Home => None,
        Section::Quotations | Section::Projects => Some(SidebarGroup::Sales),
        Section::Inventory | Section::Pricebook | Section::Suppliers => Some(SidebarGroup::Catalog),
        Section::AuditLog | Section::Settings => Some(SidebarGroup::Admin),
    }
}

/// The order sections are listed in, inside their groups.
const ORDER: [Section; 8] = [
    Section::Home,
    Section::Quotations,
    Section::Projects,
    Section::Inventory,
    Section::Pricebook,
    Section::Suppliers,
    Section::AuditLog,
    Section::Settings,
];

/// The sections `user` may open, gathered under their headings in sidebar order. Headings with
/// nothing visible under them are left out.
pub fn nav_groups(user: &AuthUser) -> Vec<(Option<SidebarGroup>, Vec<Section>)> {
    let mut groups: Vec<(Option<SidebarGroup>, Vec<Section>)> = Vec::new();
    for section in ORDER.into_iter().filter(|s| s.is_visible_to(user)) {
        let group = group_of(section);
        match groups.last_mut() {
            Some((last, sections)) if *last == group => sections.push(section),
            _ => groups.push((group, vec![section])),
        }
    }
    groups
}

/// How a count beside a section reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    /// Work waiting, such as draft quotations.
    Neutral,
    /// Something to act on, such as products below their restock level.
    Warning,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavBadge {
    pub count: usize,
    pub tone: BadgeTone,
    /// What the number counts, for the tooltip.
    pub noun: &'static str,
}

/// The count shown beside `section`, if there is something worth counting.
pub fn badge(section: Section, data: &Workspace) -> Option<NavBadge> {
    let (count, tone, noun) = match section {
        Section::Quotations => (
            data.quotations
                .items
                .iter()
                .filter(|q| q.status == QuotationStatus::Draft)
                .count(),
            BadgeTone::Neutral,
            "drafts",
        ),
        Section::Projects => (
            data.projects
                .items
                .iter()
                .filter(|p| p.status == ProjectStatus::Active)
                .count(),
            BadgeTone::Neutral,
            "active projects",
        ),
        Section::Inventory => (
            data.restock_alerts().len(),
            BadgeTone::Warning,
            "products to restock",
        ),
        _ => return None,
    };
    (count > 0).then_some(NavBadge { count, tone, noun })
}

/// A count as the sidebar prints it: large numbers are capped so the badge stays small.
pub fn badge_text(count: usize) -> String {
    if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    }
}

/// How many recent quotations the sidebar lists.
pub const RECENT_LIMIT: usize = 5;

/// Whether `user` gets the recent quotations list.
pub fn shows_recent(user: &AuthUser) -> bool {
    user.can(Permission::Quotations)
}

/// A stored timestamp as a short age, such as `5m`, `3h`, `2d` or `Dec 4`.
///
/// Accepts RFC 3339, which this app writes, and the `YYYY-MM-DD HH:MM:SS` form older databases
/// used. Returns `None` for anything else.
pub fn relative_time(stamp: &str, now: DateTime<Utc>) -> Option<String> {
    let when = DateTime::parse_from_rfc3339(stamp)
        .map(|time| time.with_timezone(&Utc))
        .or_else(|_| {
            NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S").map(|time| time.and_utc())
        })
        .ok()?;
    let elapsed = now.signed_duration_since(when);
    let minutes = elapsed.num_minutes().max(0);
    Some(match minutes {
        0 => "now".into(),
        1..=59 => format!("{minutes}m"),
        60..=1439 => format!("{}h", minutes / 60),
        1440..=10079 => format!("{}d", minutes / 1440),
        10080..=40319 => format!("{}w", minutes / 10080),
        _ => when.format("%b %-d").to_string(),
    })
}

/// Up to two letters for an avatar: the first letters of the first two words of `name`, or its
/// first two letters when it is one word.
pub fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(|c: char| c.is_whitespace() || c == '.' || c == '_' || c == '-')
        .filter(|word| !word.is_empty())
        .collect();
    let letters: String = match words.as_slice() {
        [] => "?".into(),
        [only] => only.chars().take(2).collect(),
        [first, second, ..] => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
    };
    letters.to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use vassl_tools_core::{AccountStatus, Permissions};

    fn user(is_admin: bool, permissions: Permissions) -> AuthUser {
        AuthUser {
            id: 1,
            username: "ojo".into(),
            is_admin,
            permissions,
            must_change_password: false,
            status: AccountStatus::Active,
        }
    }

    #[test]
    fn clerk_sees_sales_and_workspace_headings_only() {
        let clerk = user(
            false,
            Permissions {
                quotations: true,
                ..Permissions::default()
            },
        );
        let groups = nav_groups(&clerk);
        assert_eq!(
            groups,
            vec![
                (None, vec![Section::Home]),
                (
                    Some(SidebarGroup::Sales),
                    vec![Section::Quotations, Section::Projects]
                ),
                (Some(SidebarGroup::Catalog), vec![Section::Suppliers]),
                (Some(SidebarGroup::Admin), vec![Section::Settings]),
            ]
        );
    }

    #[test]
    fn every_section_is_listed_once_for_an_administrator() {
        let admin = user(true, Permissions::default());
        let listed: Vec<Section> = nav_groups(&admin)
            .into_iter()
            .flat_map(|(_, sections)| sections)
            .collect();
        assert_eq!(listed.len(), Section::ALL.len());
        for section in Section::ALL {
            assert!(listed.contains(&section), "{section:?} missing");
        }
    }

    #[test]
    fn empty_workspace_has_no_badges() {
        let data = Workspace::default();
        for section in Section::ALL {
            assert_eq!(badge(section, &data), None);
        }
    }

    #[test]
    fn badge_text_caps_large_counts() {
        assert_eq!(badge_text(7), "7");
        assert_eq!(badge_text(99), "99");
        assert_eq!(badge_text(140), "99+");
    }

    #[test]
    fn relative_time_reads_like_a_list_age() {
        let now = Utc.with_ymd_and_hms(2026, 12, 11, 14, 0, 0).unwrap();
        let age = |stamp: &str| relative_time(stamp, now);
        assert_eq!(age("2026-12-11T13:59:40+00:00").as_deref(), Some("now"));
        assert_eq!(age("2026-12-11T13:35:00Z").as_deref(), Some("25m"));
        assert_eq!(age("2026-12-11 09:00:00").as_deref(), Some("5h"));
        assert_eq!(age("2026-12-09T14:00:00Z").as_deref(), Some("2d"));
        assert_eq!(age("2026-11-27T14:00:00Z").as_deref(), Some("2w"));
        assert_eq!(age("2026-09-04T14:00:00Z").as_deref(), Some("Sep 4"));
        assert_eq!(age("yesterday"), None);
    }

    #[test]
    fn future_stamps_read_as_now() {
        let now = Utc.with_ymd_and_hms(2026, 12, 11, 14, 0, 0).unwrap();
        assert_eq!(
            relative_time("2026-12-11T15:00:00Z", now).as_deref(),
            Some("now")
        );
    }

    #[test]
    fn initials_take_two_letters() {
        assert_eq!(initials("ojo"), "OJ");
        assert_eq!(initials("Oluwasetemi Ojo"), "OO");
        assert_eq!(initials("jane.doe"), "JD");
        assert_eq!(initials("  "), "?");
    }
}
