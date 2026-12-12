//! The audit log: every change, newest first, with what each one changed.

use gpui::{div, prelude::*, px, AnyElement, FontWeight};
use gpui_component::{h_flex, tag::Tag, v_flex};
use vassl_tools_core::AuditEntry;

use super::{
    detail::heading,
    detail_line, metric,
    tables::{RecordRow, RecordTable},
    ViewCtx, ViewMetric,
};
use crate::workspace::Workspace;

/// `2026-12-11T10:04:05.123+00:00` as `2026-12-11 10:04`, in local time when it parses.
pub(super) fn when(changed_at: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(changed_at).map_or_else(
        |_| changed_at.to_owned(),
        |time| {
            time.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

fn action_tag(entry: &AuditEntry) -> AnyElement {
    let tag = match entry.action.as_str() {
        "create" => Tag::success(),
        "delete" => Tag::danger(),
        "update" => Tag::info(),
        _ => Tag::warning(),
    };
    tag.outline()
        .rounded_full()
        .child(entry.action_label())
        .into_any_element()
}

/// The entries the filter lets through.
fn visible<'a>(v: &'a ViewCtx<'_>) -> impl Iterator<Item = &'a AuditEntry> {
    let filter = v.audit_filter;
    v.data
        .audit
        .items
        .iter()
        .filter(move |entry| entry.matches(filter))
}

pub(super) fn table(v: &ViewCtx<'_>) -> RecordTable {
    let rows = visible(v)
        .map(|entry| RecordRow {
            id: entry.id,
            selected: v.selection.audit == Some(entry.id),
            title: format!("{} #{}", entry.record_kind(), entry.record_id).into(),
            subtitle: format!("by {} · {}", entry.changed_by, when(&entry.changed_at)).into(),
            value: match entry.changes().len() {
                0 => "—".to_owned(),
                1 => "1 field".to_owned(),
                count => format!("{count} fields"),
            }
            .into(),
            status: action_tag(entry),
        })
        .collect();
    RecordTable {
        headers: ["Record", "Changed", "Action"],
        rows,
    }
}

pub(super) fn detail(v: &ViewCtx<'_>, entry: &AuditEntry) -> AnyElement {
    let theme = v.theme;
    let changes = entry.changes();
    v_flex()
        .gap_4()
        .child(heading(
            theme,
            format!(
                "{} {} #{}",
                entry.action_label(),
                entry.record_kind().to_lowercase(),
                entry.record_id
            ),
            format!("by {} on {}", entry.changed_by, when(&entry.changed_at)),
        ))
        .child(
            h_flex()
                .gap_4()
                .child(detail_line(theme, "Table", &entry.table_name))
                .child(detail_line(theme, "Entry", &format!("#{}", entry.id))),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.bright_white)
                .child("What changed"),
        )
        .child(if changes.is_empty() {
            div()
                .text_size(px(13.))
                .text_color(theme.muted_strong)
                .child("No field values were recorded for this change.")
                .into_any_element()
        } else {
            v_flex()
                .gap_2()
                .children(changes.into_iter().map(|change| {
                    v_flex()
                        .gap_1()
                        .p(px(10.))
                        .rounded(px(10.))
                        .bg(theme.main_bg)
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.muted)
                                .child(change.field.replace('_', " ")),
                        )
                        .when_some(change.before, |this, before| {
                            this.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.bright_red)
                                    .child(format!("− {before}")),
                            )
                        })
                        .when_some(change.after, |this, after| {
                            this.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(theme.bright_green)
                                    .child(format!("+ {after}")),
                            )
                        })
                }))
                .into_any_element()
        })
        .into_any_element()
}

pub(super) fn metrics(data: &Workspace) -> Vec<ViewMetric> {
    let entries = &data.audit.items;
    let count = |action: &str| entries.iter().filter(|e| e.action == action).count();
    let mut people: Vec<&str> = entries.iter().map(|e| e.changed_by.as_str()).collect();
    people.sort_unstable();
    people.dedup();
    vec![
        metric("Changes", entries.len(), "most recent, newest first"),
        metric("Created", count("create"), "new records"),
        metric("Deleted", count("delete"), "records removed"),
        metric("People", people.len(), "made these changes"),
    ]
}
