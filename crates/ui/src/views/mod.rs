//! The signed-in workspace: app chrome, per-section tables and the detail panel.

mod audit;
mod dashboard;
mod detail;
mod quotation;
mod settings;
mod tables;

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, SharedString, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle},
    h_flex,
    input::InputState,
    scroll::ScrollableElement as _,
    sidebar::{
        Sidebar, SidebarCollapsible, SidebarFooter, SidebarHeader, SidebarMenu, SidebarMenuItem,
        SidebarToggleButton,
    },
    status_bar::StatusBar,
    tag::Tag,
    v_flex, Disableable as _, Icon, IconName, Sizable as _,
};
use vassl_tools_core::{AuthUser, Permission, ProjectStatus, QuotationStatus, StockLevel};

use crate::{
    app::{AppState, Section},
    components::MetricCard,
    forms::{user_role, SaveState, SettingsForm},
    theme::Theme,
    workspace::{DeleteTarget, Selection, Workspace},
    RootView,
};

/// What every view reads while rendering, borrowed from [`RootView`].
pub(crate) struct ViewCtx<'a> {
    pub theme: Theme,
    pub user: &'a AuthUser,
    pub data: &'a Workspace,
    pub selection: Selection,
    pub pending_delete: Option<DeleteTarget>,
    pub supplier_filter: &'a str,
    pub supplier_filter_input: &'a gpui::Entity<InputState>,
    pub supplier_sort_ascending: bool,
    /// A spreadsheet import is running.
    pub importing: bool,
    pub updates: &'a crate::updates::UpdateStatus,
    pub audit_filter: &'a str,
    pub audit_filter_input: &'a gpui::Entity<InputState>,
    pub settings_form: &'a SettingsForm,
    pub db_path: Option<&'a std::path::Path>,
    pub save: SaveState,
    /// Narrow window: the detail panel goes under the table instead of beside it.
    pub compact: bool,
}

pub(crate) fn section_icon(section: Section) -> IconName {
    match section {
        Section::Home => IconName::LayoutDashboard,
        Section::Inventory => IconName::FolderOpen,
        Section::Pricebook => IconName::BookOpen,
        Section::Quotations => IconName::FileText,
        Section::Projects => IconName::Folder,
        Section::Suppliers => IconName::Building2,
        Section::AuditLog => IconName::GalleryVerticalEnd,
        Section::Settings => IconName::Settings,
    }
}

/// The page's main button, if the user may use it.
pub(crate) fn primary_action(section: Section, user: &AuthUser) -> Option<&'static str> {
    match section {
        Section::Inventory => Some("New product"),
        Section::Pricebook => Some("New price"),
        Section::Quotations => Some("New quotation"),
        Section::Projects => Some("New project"),
        Section::Suppliers => Some("New supplier"),
        Section::Home | Section::AuditLog | Section::Settings => None,
    }
    .filter(|_| section.is_visible_to(user))
}

pub(crate) fn sidebar(
    theme: Theme,
    state: &AppState,
    user: &AuthUser,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let selected = state.selected_section;
    let collapsed = state.sidebar_collapsed;
    Sidebar::new("main-sidebar")
        .w(px(250.))
        .border_r_1()
        .border_color(theme.border)
        .bg(theme.sidebar_bg)
        .collapsible(SidebarCollapsible::Icon)
        .collapsed(collapsed)
        .header(
            SidebarHeader::new().child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(34.))
                            .rounded(px(10.))
                            .bg(theme.surface_raised)
                            .text_size(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(theme.bright_white)
                            .child("V"),
                    )
                    .when(!collapsed, |this| {
                        this.child(
                            v_flex()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.bright_white)
                                        .child("VASSL Tools"),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.muted_strong)
                                        .child("Security systems supply"),
                                ),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        SidebarToggleButton::new()
                            .collapsed(collapsed)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.state.toggle_sidebar();
                                cx.notify();
                            })),
                    ),
            ),
        )
        .child(
            SidebarMenu::new().children(Section::visible_to(user).map(|section| {
                SidebarMenuItem::new(section.label())
                    .icon(section_icon(section))
                    .active(section == selected)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.open_section(section, window, cx);
                    }))
            })),
        )
        .footer(
            SidebarFooter::new().child(
                v_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .gap_2()
                            .items_center()
                            .child(Icon::new(IconName::CircleUser).size(px(15.)))
                            .when(!collapsed, |this| {
                                this.child(
                                    v_flex()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(theme.bright_white)
                                                .child(user.username.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.))
                                                .text_color(theme.muted)
                                                .child(user_role(user)),
                                        ),
                                )
                            }),
                    )
                    .when(!collapsed, |this| {
                        this.child(
                            h_flex()
                                .gap_1()
                                .child(
                                    Button::new("change-password")
                                        .ghost()
                                        .small()
                                        .label("Password")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.open_password_change(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("sign-out")
                                        .ghost()
                                        .small()
                                        .icon(IconName::ArrowLeft)
                                        .label("Sign out")
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.sign_out(window, cx);
                                        })),
                                ),
                        )
                    }),
            ),
        )
}

pub(crate) fn settings_screen(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    settings::render(v, cx)
}

pub(crate) fn main_content(
    v: &ViewCtx<'_>,
    section: Section,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let theme = v.theme;
    let metrics = section_metrics(section, v.data);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .gap_4()
                .p(px(24.))
                .overflow_y_scrollbar()
                .child(page_header(theme, section, v.user, v.save, cx))
                .when(!metrics.is_empty(), |this| {
                    this.child(
                        div()
                            .grid()
                            .grid_cols(4)
                            .gap_3()
                            .children(metrics.into_iter().map(|metric| {
                                MetricCard::new(metric.label, metric.value, metric.detail)
                                    .theme(theme)
                            })),
                    )
                })
                .child(section_body(v, section, cx)),
        )
        .child(status_bar(section, v.data))
}

fn page_header(
    theme: Theme,
    section: Section,
    user: &AuthUser,
    save: SaveState,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let saving = save.is_saving() && section == Section::Settings;
    h_flex()
        .items_end()
        .justify_between()
        .child(
            v_flex()
                .gap_2()
                .child(
                    div()
                        .text_size(px(28.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(section.label()),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(theme.muted_strong)
                        .child(section.description()),
                ),
        )
        .when_some(primary_action(section, user), |this, label| {
            this.child(
                Button::new("primary-action")
                    .info()
                    .icon(if section == Section::Settings {
                        IconName::Check
                    } else {
                        IconName::Plus
                    })
                    .label(label)
                    .loading(saving)
                    .disabled(saving)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.primary_action(section, window, cx);
                        cx.notify();
                    })),
            )
        })
}

fn section_body(v: &ViewCtx<'_>, section: Section, cx: &mut Context<RootView>) -> AnyElement {
    match section {
        Section::Home => dashboard::render(v, cx),
        // Settings has its own screen; see [`settings_screen`].
        Section::Settings => div().into_any_element(),
        _ => {
            let toolbar = tables::toolbar(v, section, cx);
            let table = tables::section_table(v, section, cx);
            let workbench = panel(v.theme, "Records", section, toolbar, table);
            let detail = detail::panel(v, section, cx);
            if v.compact {
                v_flex()
                    .gap_4()
                    .child(workbench)
                    .child(detail)
                    .into_any_element()
            } else {
                h_flex()
                    .items_start()
                    .gap_4()
                    .child(workbench)
                    .child(
                        div()
                            .w(px(if section == Section::Quotations {
                                480.
                            } else {
                                360.
                            }))
                            .flex_none()
                            .child(detail),
                    )
                    .into_any_element()
            }
        }
    }
}

/// A rounded card with an icon, a title, optional toolbar and a body.
fn panel(
    theme: Theme,
    title: &'static str,
    section: Section,
    toolbar: Option<AnyElement>,
    body: impl IntoElement,
) -> AnyElement {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .p(px(18.))
        .rounded(px(20.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface_raised)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(Icon::new(section_icon(section)).size(px(16.)))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(title),
                )
                .child(div().flex_1())
                .children(toolbar),
        )
        .child(body)
        .into_any_element()
}

fn status_bar(section: Section, data: &Workspace) -> impl IntoElement {
    let audit = data.latest_audit.as_ref().map_or_else(
        || "Last change: none yet".to_owned(),
        |audit| {
            format!(
                "Last change: {} {} #{} by {}",
                audit.action, audit.table_name, audit.record_id, audit.changed_by
            )
        },
    );
    StatusBar::new()
        .left(
            h_flex()
                .gap_2()
                .child(Icon::new(IconName::HardDrive).size(px(14.)))
                .child("Saved locally"),
        )
        .child(section.label())
        .right(audit)
}

struct ViewMetric {
    label: SharedString,
    value: SharedString,
    detail: SharedString,
}

fn metric(
    label: &'static str,
    value: impl ToString,
    detail: impl Into<SharedString>,
) -> ViewMetric {
    ViewMetric {
        label: label.into(),
        value: value.to_string().into(),
        detail: detail.into(),
    }
}

fn section_metrics(section: Section, data: &Workspace) -> Vec<ViewMetric> {
    let products = &data.products.items;
    let quotations = &data.quotations.items;
    let projects = &data.projects.items;
    let suppliers = &data.suppliers.items;
    let quotes_in = |status: QuotationStatus| {
        quotations
            .iter()
            .filter(|quotation| quotation.status == status)
            .count()
    };
    let projects_in = |status: ProjectStatus| {
        projects
            .iter()
            .filter(|project| project.status == status)
            .count()
    };
    let restock = data.restock_alerts().len();
    match section {
        Section::Home => vec![
            metric(
                "Restock alerts",
                restock,
                "products at or near their minimum",
            ),
            metric(
                "Open quotations",
                quotes_in(QuotationStatus::Draft) + quotes_in(QuotationStatus::Sent),
                "drafts and quotations sent to clients",
            ),
            metric(
                "Active projects",
                projects_in(ProjectStatus::Active),
                "client jobs in progress",
            ),
            metric("Suppliers", suppliers.len(), "in the directory"),
        ],
        Section::Inventory => {
            let critical = products
                .iter()
                .filter(|product| data.stock_level(product) == StockLevel::Critical)
                .count();
            vec![
                metric("Products", products.len(), "in the catalogue"),
                metric("Restock now", critical, "at or below minimum"),
                metric("Running low", restock - critical, "within 20% of minimum"),
                metric(
                    "End of life",
                    products
                        .iter()
                        .filter(|product| product.end_of_life)
                        .count(),
                    "flagged for replacement",
                ),
            ]
        }
        Section::Pricebook => {
            let priced = products
                .iter()
                .filter(|product| data.current_price(product.id).is_some())
                .count();
            vec![
                metric(
                    "Prices",
                    data.price_entries.items.len(),
                    "entries, including history",
                ),
                metric("Products priced", priced, "have a current price"),
                metric(
                    "Not priced",
                    products.len() - priced,
                    "products with no price yet",
                ),
                metric("Products", products.len(), "in the catalogue"),
            ]
        }
        Section::Quotations => vec![
            metric(
                "Drafts",
                quotes_in(QuotationStatus::Draft),
                "still being written",
            ),
            metric(
                "Sent",
                quotes_in(QuotationStatus::Sent),
                "waiting on the client",
            ),
            metric(
                "Accepted",
                quotes_in(QuotationStatus::Accepted),
                "stock taken for the job",
            ),
            metric("Rejected", quotes_in(QuotationStatus::Rejected), "closed"),
        ],
        Section::Projects => vec![
            metric("Projects", projects.len(), "client jobs"),
            metric("Active", projects_in(ProjectStatus::Active), "in progress"),
            metric(
                "Completed",
                projects_in(ProjectStatus::Completed),
                "finished",
            ),
            metric(
                "Archived",
                projects_in(ProjectStatus::Archived),
                "kept for reference",
            ),
        ],
        Section::Suppliers => vec![
            metric("Suppliers", suppliers.len(), "in the directory"),
            metric(
                "With a contact",
                suppliers
                    .iter()
                    .filter(|supplier| supplier.contact_person.is_some())
                    .count(),
                "named contact person",
            ),
            metric(
                "With email",
                suppliers
                    .iter()
                    .filter(|supplier| supplier.email.is_some())
                    .count(),
                "can be emailed",
            ),
            metric(
                "Linked products",
                products
                    .iter()
                    .filter(|product| product.preferred_supplier_id.is_some())
                    .count(),
                "have a preferred supplier",
            ),
        ],
        Section::AuditLog => audit::metrics(data),
        Section::Settings => Vec::new(),
    }
}

// Shared pieces.

pub(crate) fn detail_line(theme: Theme, label: &'static str, value: &str) -> impl IntoElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_size(px(11.))
                .text_color(theme.muted)
                .child(label),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.bright_white)
                .child(value.to_owned()),
        )
}

pub(crate) fn optional_text(value: Option<&String>) -> &str {
    value.map_or("—", String::as_str)
}

type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static>;

/// The red "are you sure" box under a Delete button.
pub(crate) fn confirm_delete(
    theme: Theme,
    message: &'static str,
    on_confirm: Handler,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    v_flex()
        .gap_2()
        .p(px(12.))
        .rounded(px(12.))
        .border_1()
        .border_color(theme.bright_red)
        .child(div().text_color(theme.bright_red).child(message))
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("confirm-delete")
                        .danger()
                        .label("Delete")
                        .on_click(on_confirm),
                )
                .child(
                    Button::new("cancel-delete")
                        .secondary()
                        .label("Keep it")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.pending_delete = None;
                            cx.notify();
                        })),
                ),
        )
}

/// A Delete button that asks first, shown only to users allowed to delete.
pub(crate) fn delete_button(
    v: &ViewCtx<'_>,
    target: DeleteTarget,
    cx: &mut Context<RootView>,
) -> Option<impl IntoElement> {
    v.user.can(Permission::Delete).then(|| {
        Button::new(SharedString::from(format!("delete-{target:?}")))
            .danger()
            .ghost()
            .label("Delete")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.pending_delete = Some(target);
                cx.notify();
            }))
    })
}

pub(crate) fn empty_state(
    icon: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
) -> Empty {
    Empty::new().m(px(14.)).header(
        EmptyHeader::new()
            .media(
                EmptyMedia::new()
                    .with_variant(EmptyMediaVariant::Icon)
                    .child(Icon::new(icon)),
            )
            .title(EmptyTitle::new().child(title.into()))
            .description(EmptyDescription::new().child(description.into())),
    )
}

pub(crate) fn quotation_status_tag(status: QuotationStatus) -> impl IntoElement {
    let tag = match status {
        QuotationStatus::Draft => Tag::warning(),
        QuotationStatus::Sent => Tag::info(),
        QuotationStatus::Accepted => Tag::success(),
        QuotationStatus::Rejected => Tag::secondary(),
    };
    tag.outline().rounded_full().child(status.label())
}

pub(crate) fn project_status_tag(status: ProjectStatus) -> impl IntoElement {
    let tag = match status {
        ProjectStatus::Active => Tag::success(),
        ProjectStatus::Completed => Tag::info(),
        ProjectStatus::Archived => Tag::secondary(),
    };
    tag.outline().rounded_full().child(status.label())
}

pub(crate) fn stock_level_tag(level: StockLevel) -> impl IntoElement {
    let tag = match level {
        StockLevel::Healthy => Tag::success(),
        StockLevel::Low => Tag::warning(),
        StockLevel::Critical => Tag::danger(),
        StockLevel::Untracked => Tag::secondary(),
    };
    tag.outline().rounded_full().child(level.label())
}

/// Money in US dollars.
pub(crate) fn usd(amount: f64) -> String {
    format!("US$ {}", grouped(amount))
}

/// Money in Jamaican dollars.
pub(crate) fn jmd(amount: f64) -> String {
    format!("J$ {}", grouped(amount))
}

/// `1234567.8` as `1,234,567.80`.
fn grouped(amount: f64) -> String {
    let text = format!("{:.2}", amount.abs());
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut out = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    let sign = if amount < 0.0 && text != "0.00" {
        "-"
    } else {
        ""
    };
    format!("{sign}{out}.{cents}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_is_grouped_by_thousands() {
        assert_eq!(grouped(0.0), "0.00");
        assert_eq!(grouped(999.5), "999.50");
        assert_eq!(grouped(1234567.891), "1,234,567.89");
        assert_eq!(grouped(-1500.0), "-1,500.00");
        assert_eq!(jmd(23287.5), "J$ 23,287.50");
    }

    #[test]
    fn primary_action_is_hidden_where_the_user_has_no_access() {
        let user = AuthUser {
            id: 1,
            username: "clerk".into(),
            is_admin: false,
            permissions: vassl_tools_core::Permissions::default(),
            must_change_password: false,
            status: vassl_tools_core::AccountStatus::Active,
        };
        assert_eq!(primary_action(Section::Inventory, &user), None);
        assert_eq!(
            primary_action(Section::Suppliers, &user),
            Some("New supplier")
        );
        assert_eq!(primary_action(Section::Home, &user), None);
    }
}
