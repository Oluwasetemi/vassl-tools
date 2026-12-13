//! The record table of each section, with its loading, error and empty states.

use super::{
    empty_state, project_status_tag, quotation_status_tag, section_icon, stock_level_tag, usd,
    ViewCtx,
};
use crate::{app::Section, forms::quantity_text, forms::StockDirection, theme::Theme, RootView};
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow},
    tag::Tag,
    v_flex, IconName, Sizable as _,
};

/// Buttons shown beside the panel title.
pub(super) fn toolbar(
    v: &ViewCtx<'_>,
    section: Section,
    cx: &mut Context<RootView>,
) -> Option<AnyElement> {
    match section {
        Section::Inventory => Some(
            h_flex()
                .gap_2()
                .when(crate::data_tools::can_import(v.user), |this| {
                    this.child(
                        Button::new("import-spreadsheet")
                            .ghost()
                            .small()
                            .tab_stop(!v.overlay_open)
                            .icon(IconName::FileText)
                            .label("Import spreadsheet")
                            .loading(v.importing)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.import_spreadsheet(window, cx);
                            })),
                    )
                })
                .when(v.selection.product.is_some(), |this| {
                    this.child(
                        Button::new("receive-stock")
                            .secondary()
                            .small()
                            .tab_stop(!v.overlay_open)
                            .label("Receive stock")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_stock_form(StockDirection::Receive, window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("withdraw-stock")
                            .ghost()
                            .small()
                            .tab_stop(!v.overlay_open)
                            .label("Withdraw")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_stock_form(StockDirection::Withdraw, window, cx);
                                cx.notify();
                            })),
                    )
                })
                .into_any_element(),
        ),
        Section::Suppliers => Some(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .w(px(220.))
                        .child(Input::new(v.supplier_filter_input).prefix(IconName::Search)),
                )
                .child(
                    Button::new("sort-suppliers")
                        .ghost()
                        .small()
                        .tab_stop(!v.overlay_open)
                        .label(if v.supplier_sort_ascending {
                            "A to Z"
                        } else {
                            "Z to A"
                        })
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.supplier_sort_ascending = !this.supplier_sort_ascending;
                            cx.notify();
                        })),
                )
                .into_any_element(),
        ),
        Section::AuditLog => Some(
            h_flex()
                .gap_2()
                .child(
                    div()
                        .w(px(220.))
                        .child(Input::new(v.audit_filter_input).prefix(IconName::Search)),
                )
                .child(
                    Button::new("refresh-audit")
                        .ghost()
                        .small()
                        .tab_stop(!v.overlay_open)
                        .icon(IconName::RotateCw)
                        .label("Refresh")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.reload_section(Section::AuditLog, window, cx);
                        })),
                )
                .into_any_element(),
        ),
        _ => None,
    }
}

pub(super) fn section_table(
    v: &ViewCtx<'_>,
    section: Section,
    cx: &mut Context<RootView>,
) -> AnyElement {
    if let Some(error) = v.data.collection_error(section) {
        return empty_state(
            IconName::TriangleAlert,
            format!("Could not load {}", section.label().to_lowercase()),
            error.to_owned(),
        )
        .child(
            Button::new("retry-load")
                .secondary()
                .tab_stop(!v.overlay_open)
                .label("Try again")
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.reload_section(section, window, cx);
                })),
        )
        .into_any_element();
    }
    if v.data.collection_loading(section) {
        return empty_state(
            IconName::LoaderCircle,
            format!("Loading {}", section.label().to_lowercase()),
            "Reading records from the database.",
        )
        .into_any_element();
    }
    let limit = v.row_limit(section);
    let table = match section {
        Section::Inventory => inventory_table(v, limit),
        Section::Pricebook => price_table(v, limit),
        Section::Quotations => quotation_table(v, limit),
        Section::Projects => project_table(v, limit),
        Section::Suppliers => supplier_table(v, limit),
        Section::AuditLog => super::audit::table(v),
        Section::Home | Section::Settings => return div().into_any_element(),
    };
    if table.rows.is_empty() {
        return empty_table(v, section, cx);
    }
    record_table(v.theme, section, table, limit, v.overlay_open, cx)
}

/// Rows a table draws at first, and how many more each "Show more" adds. Drawing every row of a
/// large catalogue on every frame made scrolling and typing slow.
pub(crate) const TABLE_PAGE: usize = 200;

/// How many of `total` rows to draw under `limit`, and how many are left for "Show more".
pub(crate) fn visible_rows(total: usize, limit: usize) -> (usize, usize) {
    let shown = total.min(limit);
    (shown, total - shown)
}

fn empty_table(v: &ViewCtx<'_>, section: Section, cx: &mut Context<RootView>) -> AnyElement {
    let (title, description) = match section {
        Section::Inventory => (
            "No products yet",
            "Add products to track stock, prices and quotation lines.",
        ),
        Section::Pricebook => (
            "No prices yet",
            "Add a price for a product: cost, duty and markup give the selling price.",
        ),
        Section::Quotations => (
            "No quotations yet",
            "Create a project first, then a quotation for it.",
        ),
        Section::Projects => (
            "No projects yet",
            "A project is a client job. Quotations belong to a project.",
        ),
        Section::AuditLog if !v.audit_filter.trim().is_empty() => (
            "No matching changes",
            "Try a user name, a kind of record, an action or #record number.",
        ),
        Section::AuditLog => (
            "No changes recorded yet",
            "Every create, edit and delete will be listed here.",
        ),
        Section::Suppliers if !v.supplier_filter.trim().is_empty() => (
            "No matching suppliers",
            "Try a different name, contact or email.",
        ),
        _ => (
            "No suppliers yet",
            "Add suppliers to link them to the products they sell.",
        ),
    };
    let state = empty_state(section_icon(section), title, description);
    if section == Section::AuditLog
        || (section == Section::Suppliers && !v.supplier_filter.trim().is_empty())
    {
        return state.into_any_element();
    }
    state
        .child(
            Button::new("empty-create")
                .primary()
                .tab_stop(!v.overlay_open)
                .label(match section {
                    Section::Inventory => "New product",
                    Section::Pricebook => "New price",
                    Section::Quotations => "New quotation",
                    Section::Projects => "New project",
                    _ => "New supplier",
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.primary_action(section, window, cx);
                    cx.notify();
                })),
        )
        .into_any_element()
}

/// Rows ready to draw, plus their column titles.
pub(super) struct RecordTable {
    pub headers: [&'static str; 3],
    pub rows: Vec<RecordRow>,
    /// How many rows exist in all, when the database returned only a page of them.
    pub total: Option<usize>,
}

pub(super) struct RecordRow {
    pub id: i64,
    pub selected: bool,
    pub title: SharedString,
    pub subtitle: SharedString,
    pub value: SharedString,
    pub status: AnyElement,
}

fn record_table(
    theme: &Theme,
    section: Section,
    mut table: RecordTable,
    limit: usize,
    overlay_open: bool,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let (shown, mut hidden) = visible_rows(table.rows.len(), limit);
    table.rows.truncate(shown);
    if let Some(total) = table.total {
        hidden = total.saturating_sub(shown);
    }
    let head = |title: &'static str| {
        TableHead::new()
            .bg(theme.surface)
            .text_color(theme.muted_strong)
            .child(title)
    };
    let [first, second, third] = table.headers;
    let grid = Table::new()
        .accessibility_label(format!("{} table", section.label()))
        .bg(theme.main_bg)
        .text_color(theme.foreground)
        .child(
            TableHeader::new().child(
                TableRow::new()
                    .bg(theme.surface)
                    .child(head(first).col_span(2))
                    .child(head(second))
                    .child(head(third))
                    .child(head("")),
            ),
        )
        .child(TableBody::new().children(table.rows.into_iter().map(|row| {
            let background = if row.selected {
                theme.selected
            } else {
                theme.main_bg
            };
            let id = row.id;
            let button = Button::new(SharedString::from(format!("select-{section:?}-{id}")))
                .small()
                .tab_stop(!overlay_open)
                .label(if row.selected { "Selected" } else { "Open" })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_record(section, id, window, cx);
                    cx.notify();
                }));
            TableRow::new()
                .bg(background)
                .child(
                    TableCell::new()
                        .col_span(2)
                        .bg(background)
                        .overflow_hidden()
                        .child(
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_color(theme.bright_white)
                                        .truncate()
                                        .child(row.title),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(theme.muted_strong)
                                        .truncate()
                                        .child(row.subtitle),
                                ),
                        ),
                )
                .child(
                    TableCell::new()
                        .bg(background)
                        .overflow_hidden()
                        .child(div().w_full().min_w_0().truncate().child(row.value)),
                )
                .child(TableCell::new().bg(background).child(row.status))
                .child(TableCell::new().bg(background).child(if row.selected {
                    button.primary()
                } else {
                    button.secondary()
                }))
        })));
    v_flex()
        .w_full()
        .child(grid)
        .when(hidden > 0, |this| {
            this.child(
                h_flex()
                    .justify_center()
                    .gap_3()
                    .py(px(10.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(theme.muted_strong)
                            .child(format!("Showing {shown} of {}", shown + hidden)),
                    )
                    .child(
                        Button::new(SharedString::from(format!("show-more-{section:?}")))
                            .small()
                            .ghost()
                            .tab_stop(!overlay_open)
                            .label(format!("Show {} more", hidden.min(TABLE_PAGE)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                *this.table_limits.entry(section).or_insert(TABLE_PAGE) +=
                                    TABLE_PAGE;
                                // The audit log loads one page at a time from the database.
                                if section == Section::AuditLog {
                                    this.reload_section(section, window, cx);
                                }
                                cx.notify();
                            })),
                    ),
            )
        })
        .into_any_element()
}

fn inventory_table(v: &ViewCtx<'_>, limit: usize) -> RecordTable {
    let items = &v.data.products.items;
    let total = items.len();
    let rows = items
        .iter()
        .take(limit)
        .map(|product| {
            let on_hand = v.data.on_hand(product.id);
            let mut subtitle = product.sku.clone();
            if let Some(category) = &product.category {
                subtitle.push_str(" · ");
                subtitle.push_str(category);
            }
            RecordRow {
                id: product.id,
                selected: v.selection.product == Some(product.id),
                title: product.name.clone().into(),
                subtitle: subtitle.into(),
                value: format!("{} {}", quantity_text(on_hand), product.unit).into(),
                status: if product.end_of_life {
                    Tag::secondary()
                        .outline()
                        .rounded_full()
                        .child("End of life")
                        .into_any_element()
                } else {
                    stock_level_tag(v.data.stock_level(product)).into_any_element()
                },
            }
        })
        .collect();
    RecordTable {
        headers: ["Product", "On hand", "Stock"],
        rows,
        total: Some(total),
    }
}

fn price_table(v: &ViewCtx<'_>, limit: usize) -> RecordTable {
    let items = &v.data.price_entries.items;
    let total = items.len();
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    let rows = items
        .iter()
        .take(limit)
        .map(|entry| {
            let product = v
                .data
                .product(entry.product_id)
                .map_or("Unknown product", |product| product.name.as_str());
            let current = v
                .data
                .current_price_as_of(entry.product_id, &today)
                .is_some_and(|current| current.id == entry.id);
            RecordRow {
                id: entry.id,
                selected: v.selection.price_entry == Some(entry.id),
                title: product.to_owned().into(),
                subtitle: format!(
                    "from {} · cost {} + duty {} · {:.0}% markup",
                    entry.effective_date,
                    usd(entry.cost_price_usd),
                    usd(entry.duty_cost_usd),
                    entry.markup_percent
                )
                .into(),
                value: format!("{} {:.2}", entry.currency, entry.selling_price_usd).into(),
                status: if current {
                    Tag::success().outline().rounded_full().child("Current")
                } else {
                    Tag::secondary().outline().rounded_full().child("Earlier")
                }
                .into_any_element(),
            }
        })
        .collect();
    RecordTable {
        headers: ["Product", "Selling price", "Price"],
        rows,
        total: Some(total),
    }
}

fn quotation_table(v: &ViewCtx<'_>, limit: usize) -> RecordTable {
    let items = &v.data.quotations.items;
    let total = items.len();
    let rows = items
        .iter()
        .take(limit)
        .map(|quotation| {
            let project = v.data.project(quotation.project_id).map_or_else(
                || "Unknown project".to_owned(),
                |project| format!("{} · {}", project.name, project.client_name),
            );
            RecordRow {
                id: quotation.id,
                selected: v.selection.quotation == Some(quotation.id),
                title: quotation.reference_number.clone().into(),
                subtitle: project.into(),
                value: quotation
                    .quotation_date
                    .clone()
                    .unwrap_or_else(|| "No date".into())
                    .into(),
                status: quotation_status_tag(quotation.status).into_any_element(),
            }
        })
        .collect();
    RecordTable {
        headers: ["Quotation", "Date", "Status"],
        rows,
        total: Some(total),
    }
}

fn project_table(v: &ViewCtx<'_>, limit: usize) -> RecordTable {
    let items = &v.data.projects.items;
    let total = items.len();
    let rows = items
        .iter()
        .take(limit)
        .map(|project| {
            let quotes = v.data.quotation_count(project.id);
            RecordRow {
                id: project.id,
                selected: v.selection.project == Some(project.id),
                title: project.name.clone().into(),
                subtitle: project.client_name.clone().into(),
                value: match quotes {
                    1 => "1 quotation".to_owned(),
                    count => format!("{count} quotations"),
                }
                .into(),
                status: project_status_tag(project.status).into_any_element(),
            }
        })
        .collect();
    RecordTable {
        headers: ["Project", "Quotations", "Status"],
        rows,
        total: Some(total),
    }
}

fn supplier_table(v: &ViewCtx<'_>, limit: usize) -> RecordTable {
    let filter = v.supplier_filter.trim().to_lowercase();
    let matches =
        |text: Option<&String>| text.is_some_and(|text| text.to_lowercase().contains(&filter));
    let mut suppliers = v
        .data
        .suppliers
        .items
        .iter()
        .filter(|supplier| {
            filter.is_empty()
                || matches(Some(&supplier.name))
                || matches(supplier.contact_person.as_ref())
                || matches(supplier.email.as_ref())
        })
        .collect::<Vec<_>>();
    suppliers.sort_by_cached_key(|supplier| supplier.name.to_lowercase());
    if !v.supplier_sort_ascending {
        suppliers.reverse();
    }
    let total = suppliers.len();
    let rows = suppliers
        .into_iter()
        .take(limit)
        .map(|supplier| {
            let linked = v
                .data
                .products
                .items
                .iter()
                .filter(|product| product.preferred_supplier_id == Some(supplier.id))
                .count();
            RecordRow {
                id: supplier.id,
                selected: v.selection.supplier == Some(supplier.id),
                title: supplier.name.clone().into(),
                subtitle: supplier
                    .email
                    .clone()
                    .or_else(|| supplier.contact_person.clone())
                    .unwrap_or_else(|| "No contact details".into())
                    .into(),
                value: supplier.phone.clone().unwrap_or_else(|| "—".into()).into(),
                status: Tag::secondary()
                    .outline()
                    .rounded_full()
                    .child(format!("{linked} products"))
                    .into_any_element(),
            }
        })
        .collect();
    RecordTable {
        headers: ["Supplier", "Phone", "Linked"],
        rows,
        total: Some(total),
    }
}

impl RootView {
    /// The page's main button.
    pub(crate) fn primary_action(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match section {
            Section::Inventory => self.open_product_form(window, cx),
            Section::Pricebook => self.open_price_form(window, cx),
            Section::Quotations => self.open_quotation_form(None, window, cx),
            Section::Projects => self.open_project_form(window, cx),
            Section::Suppliers => self.open_supplier_form(window, cx),
            Section::Settings => self.submit_settings_form(window, cx),
            Section::Home | Section::AuditLog => {}
        }
    }

    pub(crate) fn select_record(
        &mut self,
        section: Section,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_delete = None;
        match section {
            Section::Inventory => self.select_product(id, window, cx),
            Section::Pricebook => self.selection.price_entry = Some(id),
            Section::Quotations => self.select_quotation(id, window, cx),
            Section::Projects => self.selection.project = Some(id),
            Section::Suppliers => self.selection.supplier = Some(id),
            Section::AuditLog => self.selection.audit = Some(id),
            Section::Home | Section::Settings => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_show_a_page_of_rows_and_count_the_rest() {
        assert_eq!(visible_rows(50, TABLE_PAGE), (50, 0));
        assert_eq!(visible_rows(TABLE_PAGE, TABLE_PAGE), (TABLE_PAGE, 0));
        assert_eq!(visible_rows(1_250, TABLE_PAGE), (TABLE_PAGE, 1_050));
        assert_eq!(visible_rows(1_250, 3 * TABLE_PAGE), (600, 650));
    }
}
