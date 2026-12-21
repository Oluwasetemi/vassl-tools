//! The workspace sidebar: brand and quick actions on top, sections grouped under folding
//! headings with live counts, the latest quotations, and an account menu with update status at
//! the foot. Collapsed, it becomes an icon rail with tooltips.

use std::sync::{Arc, LazyLock};

use gpui::{
    div, img, prelude::*, px, Action, Anchor, AnyElement, Context, Div, FontWeight, Hsla, Image,
    ImageFormat, SharedString, Stateful, WeakEntity, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    kbd::Kbd,
    menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
    scroll::ScrollableElement as _,
    tooltip::Tooltip,
    v_flex, Disableable as _, Icon, IconName, Sizable as _,
};
use vassl_tools_core::{QuotationStatus, SearchTarget};

use super::{primary_action, section_icon, ViewCtx};
use crate::{
    actions::{
        CheckForUpdates, NewRecord, OpenSearch, ShowAuditLog, ShowDashboard, ShowInventory,
        ShowPricebook, ShowProjects, ShowQuotations, ShowSettings, ShowSuppliers,
    },
    app::{AppState, Section},
    forms::user_role,
    nav::{self, BadgeTone, NavBadge, SidebarGroup},
    settings_pages::SettingsPage,
    theme::Theme,
    updates::{UpdateAction, UpdateStatus},
    RootView,
};

const EXPANDED_WIDTH: f32 = 252.;
const RAIL_WIDTH: f32 = 72.;
/// Room for the window's traffic lights, which sit over the sidebar.
const TITLEBAR_HEIGHT: f32 = 38.;

pub(crate) fn render(
    v: &ViewCtx<'_>,
    state: &AppState,
    window: &mut Window,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let theme = v.theme;
    let collapsed = state.sidebar_collapsed;
    let root = cx.entity().downgrade();

    let body = v_flex()
        .id("sidebar-body")
        .flex_1()
        .min_h_0()
        .gap(px(14.))
        .px(px(10.))
        .pb(px(12.))
        .overflow_y_scrollbar()
        .child(nav_list(v, state, window, cx))
        .when(!collapsed && nav::shows_recent(v.user), |this| {
            this.children(recent_quotations(v, state, cx))
        });

    v_flex()
        .h_full()
        .flex_shrink_0()
        .w(px(if collapsed {
            RAIL_WIDTH
        } else {
            EXPANDED_WIDTH
        }))
        .bg(theme.sidebar_bg)
        .border_r_1()
        .border_color(theme.border)
        .child(header(theme, collapsed, v.overlay_open, cx))
        .child(quick_actions(v, collapsed, &root, window))
        .child(body)
        .child(footer(v, collapsed, &root, cx))
        .into_any_element()
}

// ---- header -------------------------------------------------------------------------------

fn header(
    theme: &Theme,
    collapsed: bool,
    overlay_open: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let toggle = Button::new("sidebar-toggle")
        .ghost()
        .small()
        .tab_stop(!overlay_open)
        .icon(if collapsed {
            IconName::PanelLeftOpen
        } else {
            IconName::PanelLeftClose
        })
        .tooltip(if collapsed {
            "Expand sidebar"
        } else {
            "Collapse sidebar"
        })
        .on_click(cx.listener(|this, _, _, cx| {
            this.state.toggle_sidebar();
            cx.notify();
        }));

    if collapsed {
        return v_flex()
            .items_center()
            .gap_2()
            .pt(px(TITLEBAR_HEIGHT))
            .pb(px(8.))
            .child(logo())
            .child(toggle);
    }

    v_flex()
        .child(
            // The collapse button shares the title bar with the traffic lights.
            h_flex()
                .h(px(TITLEBAR_HEIGHT))
                .px(px(10.))
                .items_center()
                .justify_end()
                .child(toggle),
        )
        .child(
            h_flex()
                .px(px(14.))
                .pb(px(12.))
                .gap(px(10.))
                .items_center()
                .child(logo())
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(crate::text_size(14.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.bright_white)
                                .child("VASSL Tools"),
                        )
                        .child(
                            div()
                                .text_size(crate::text_size(11.))
                                .text_color(theme.muted_strong)
                                .truncate()
                                .child("Security systems supply"),
                        ),
                ),
        )
}

/// The brand mark: the app icon, drawn by `script/make-icons.sh`.
fn logo() -> impl IntoElement {
    static MARK: LazyLock<Arc<Image>> = LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Png,
            include_bytes!("../../assets/logo-mark.png").to_vec(),
        ))
    });
    img(MARK.clone())
        .flex_shrink_0()
        .size(px(30.))
        .debug_selector(|| "sidebar-logo".into())
}

// ---- search and new -----------------------------------------------------------------------

fn quick_actions(
    v: &ViewCtx<'_>,
    collapsed: bool,
    root: &WeakEntity<RootView>,
    window: &mut Window,
) -> impl IntoElement {
    let theme = v.theme;
    let creatable: Vec<(Section, &'static str)> = Section::ALL
        .into_iter()
        .filter(|section| *section != Section::Settings)
        .filter_map(|section| primary_action(section, v.user).map(|label| (section, label)))
        .collect();
    let new_button = new_menu(theme, collapsed, v.overlay_open, creatable, root.clone());

    let search_root = root.clone();
    let open_search = move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
        search_root
            .update(cx, |this, cx| this.open_search(window, cx))
            .ok();
    };

    if collapsed {
        return v_flex()
            .items_center()
            .gap_1()
            .pb(px(10.))
            .child(
                Button::new("sidebar-search")
                    .ghost()
                    .tab_stop(!v.overlay_open)
                    .icon(IconName::Search)
                    .tooltip_with_action("Search", &OpenSearch, None)
                    .on_click(open_search),
            )
            .child(new_button)
            .into_any_element();
    }

    let shortcut = Kbd::binding_for_action(&OpenSearch, None, window);
    h_flex()
        .gap_1p5()
        .px(px(10.))
        .pb(px(12.))
        .child(
            h_flex()
                .id("sidebar-search")
                .flex_1()
                .h(px(32.))
                .px(px(10.))
                .gap_2()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface)
                .text_color(theme.muted)
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover).text_color(theme.muted_strong))
                .on_click(open_search)
                .child(Icon::new(IconName::Search).size(px(14.)))
                .child(
                    div()
                        .flex_1()
                        .text_size(crate::text_size(13.))
                        .child("Search"),
                )
                .children(shortcut.map(|kbd| kbd.appearance(false))),
        )
        .child(new_button)
        .into_any_element()
}

/// "New" opens a menu of every record the user may create, wherever they are.
fn new_menu(
    theme: &Theme,
    collapsed: bool,
    overlay_open: bool,
    creatable: Vec<(Section, &'static str)>,
    root: WeakEntity<RootView>,
) -> impl IntoElement {
    let button = Button::new("sidebar-new")
        .tab_stop(!overlay_open)
        .icon(IconName::Plus)
        .tooltip_with_action("New record", &NewRecord, None);
    let button = if collapsed {
        button.ghost()
    } else {
        button
            .ghost()
            .border_1()
            .border_color(theme.border)
            .bg(theme.surface)
    };
    button
        .disabled(creatable.is_empty())
        .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
            creatable
                .iter()
                .fold(menu.label("Create"), |menu, &(section, label)| {
                    let root = root.clone();
                    menu.item(
                        PopupMenuItem::new(label)
                            .icon(section_icon(section))
                            .on_click(move |_, window, cx| {
                                root.update(cx, |this, cx| {
                                    this.open_section(section, window, cx);
                                    this.primary_action(section, window, cx);
                                    cx.notify();
                                })
                                .ok();
                            }),
                    )
                })
        })
}

// ---- sections -----------------------------------------------------------------------------

fn nav_list(
    v: &ViewCtx<'_>,
    state: &AppState,
    window: &Window,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let collapsed = state.sidebar_collapsed;
    let selected = state.selected_section;
    v_flex().gap(px(if collapsed { 2. } else { 10. })).children(
        nav::nav_groups(v.user)
            .into_iter()
            .map(|(group, sections)| {
                let folded = !collapsed && group.is_some_and(|group| state.is_folded(group));
                let rows = (!folded).then(|| {
                    v_flex()
                        .gap(px(1.))
                        .children(sections.into_iter().map(|section| {
                            nav_row(
                                v.theme,
                                section,
                                section == selected,
                                nav::badge(section, v.data),
                                collapsed,
                                Kbd::binding_for_action(show_action(section), None, window),
                                cx,
                            )
                        }))
                });
                v_flex()
                    .gap(px(2.))
                    .when(collapsed && group.is_some(), |this| {
                        // A thin rule stands in for the heading on the rail.
                        this.child(div().mx(px(12.)).my(px(4.)).h(px(1.)).bg(v.theme.border))
                    })
                    .when_some(group.filter(|_| !collapsed), |this, group| {
                        this.child(group_heading(v.theme, group, folded, cx))
                    })
                    .children(rows)
            }),
    )
}

fn group_heading(
    theme: &Theme,
    group: SidebarGroup,
    folded: bool,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    h_flex()
        .id(SharedString::from(format!("sidebar-group-{group:?}")))
        .group("sidebar-heading")
        .h(px(24.))
        .px(px(8.))
        .gap_1()
        .items_center()
        .rounded(px(6.))
        .text_size(crate::text_size(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.muted_strong)
        .cursor_pointer()
        .hover(|style| style.text_color(theme.foreground))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.state.toggle_group(group);
            cx.notify();
        }))
        .child(group.label())
        .child(
            Icon::new(if folded {
                IconName::ChevronRight
            } else {
                IconName::ChevronDown
            })
            .size(px(12.)),
        )
}

fn nav_row(
    theme: &Theme,
    section: Section,
    active: bool,
    badge: Option<NavBadge>,
    collapsed: bool,
    shortcut: Option<Kbd>,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let label = section.label();
    let row = h_flex()
        .id(SharedString::from(format!("nav-{section:?}")))
        .group("nav-row")
        .relative()
        .h(px(32.))
        .rounded(px(8.))
        .items_center()
        .cursor_pointer()
        .text_color(if active {
            theme.bright_white
        } else {
            theme.muted_strong
        })
        .when(active, |this| this.bg(theme.selected))
        .when(!active, |this| {
            this.hover(|style| style.bg(theme.hover).text_color(theme.foreground))
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            this.open_section(section, window, cx);
        }))
        // A short accent bar marks the open section.
        .when(active, |this| {
            this.child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(9.))
                    .w(px(3.))
                    .h(px(14.))
                    .rounded(px(2.))
                    .bg(theme.accent),
            )
        });
    let icon = Icon::new(section_icon(section))
        .size(px(16.))
        .when(active, |icon| icon.text_color(theme.accent));

    if collapsed {
        let tip = badge.map_or_else(
            || SharedString::from(label),
            |badge| format!("{label} · {} {}", badge.count, badge.noun).into(),
        );
        return row
            .justify_center()
            .child(icon)
            .children(badge.map(|badge| {
                div()
                    .absolute()
                    .top(px(6.))
                    .right(px(8.))
                    .size(px(7.))
                    .rounded_full()
                    .bg(badge_color(theme, badge.tone))
            }))
            .tooltip(move |window, cx| {
                Tooltip::new(tip.clone())
                    .key_binding(shortcut.clone())
                    .build(window, cx)
            })
            .into_any_element();
    }

    row.px(px(10.))
        .gap(px(10.))
        .child(icon)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(crate::text_size(13.))
                .child(label),
        )
        .children(badge.map(|badge| badge_pill(theme, badge)))
        // Without a count, the row shows its shortcut faintly while hovered.
        .when(badge.is_none(), |this| {
            this.children(shortcut.map(|kbd| {
                div()
                    .invisible()
                    .group_hover("nav-row", |style| style.visible())
                    .child(kbd.appearance(false))
            }))
        })
        .into_any_element()
}

fn badge_pill(theme: &Theme, badge: NavBadge) -> Stateful<Div> {
    let color = badge_color(theme, badge.tone);
    div()
        .id("nav-badge")
        .min_w(px(20.))
        .h(px(18.))
        .px(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(crate::text_size(11.))
        .font_weight(FontWeight::MEDIUM)
        .bg(color.opacity(0.14))
        .text_color(color)
        .child(nav::badge_text(badge.count))
}

fn badge_color(theme: &Theme, tone: BadgeTone) -> Hsla {
    match tone {
        BadgeTone::Neutral => theme.muted_strong,
        BadgeTone::Warning => theme.bright_yellow,
    }
}

fn show_action(section: Section) -> &'static dyn Action {
    match section {
        Section::Home => &ShowDashboard,
        Section::Inventory => &ShowInventory,
        Section::Pricebook => &ShowPricebook,
        Section::Quotations => &ShowQuotations,
        Section::Projects => &ShowProjects,
        Section::Suppliers => &ShowSuppliers,
        Section::AuditLog => &ShowAuditLog,
        Section::Settings => &ShowSettings,
    }
}

// ---- recent quotations --------------------------------------------------------------------

fn recent_quotations(
    v: &ViewCtx<'_>,
    state: &AppState,
    cx: &mut Context<RootView>,
) -> Option<impl IntoElement> {
    let theme = v.theme;
    let quotations = &v.data.quotations.items;
    if quotations.is_empty() {
        return None;
    }
    let folded = state.is_folded(SidebarGroup::Recent);
    let open = (state.selected_section == Section::Quotations)
        .then_some(v.selection.quotation)
        .flatten();
    let now = chrono::Utc::now();
    // The list is loaded newest first.
    let rows = quotations
        .iter()
        .take(nav::RECENT_LIMIT)
        .map(|quotation| {
            let project = v.data.project(quotation.project_id);
            let context = project.map_or_else(
                || "No project".to_owned(),
                |project| {
                    if project.client_name.trim().is_empty() {
                        project.name.clone()
                    } else {
                        project.client_name.clone()
                    }
                },
            );
            RecentRow {
                id: quotation.id,
                reference: quotation.reference_number.clone(),
                context,
                status: quotation.status,
                age: nav::relative_time(&quotation.updated_at, now),
                active: open == Some(quotation.id),
            }
        })
        .collect::<Vec<_>>();

    Some(
        v_flex()
            .gap(px(2.))
            .child(group_heading(theme, SidebarGroup::Recent, folded, cx))
            .when(!folded, |this| {
                this.children(rows.into_iter().map(|row| recent_row(theme, row, cx)))
            }),
    )
}

struct RecentRow {
    id: i64,
    reference: String,
    context: String,
    status: QuotationStatus,
    age: Option<String>,
    active: bool,
}

fn recent_row(theme: &Theme, row: RecentRow, cx: &mut Context<RootView>) -> impl IntoElement {
    let id = row.id;
    v_flex()
        .id(SharedString::from(format!("recent-quotation-{id}")))
        .px(px(10.))
        .py(px(7.))
        .gap(px(2.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(row.active, |this| this.bg(theme.selected))
        .when(!row.active, |this| {
            this.hover(|style| style.bg(theme.hover))
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            this.go_to(SearchTarget::Quotation(id), window, cx);
        }))
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(
                    div()
                        .flex_shrink_0()
                        .size(px(7.))
                        .rounded_full()
                        .bg(status_color(theme, row.status)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(crate::text_size(13.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.foreground)
                        .child(row.reference),
                )
                .children(row.age.map(|age| {
                    div()
                        .text_size(crate::text_size(11.))
                        .text_color(theme.muted_strong)
                        .child(age)
                })),
        )
        .child(
            div()
                .pl(px(15.))
                .truncate()
                .text_size(crate::text_size(11.))
                .text_color(theme.muted_strong)
                .child(format!("{} · {}", row.status.label(), row.context)),
        )
}

fn status_color(theme: &Theme, status: QuotationStatus) -> Hsla {
    match status {
        QuotationStatus::Draft => theme.bright_yellow,
        QuotationStatus::Sent => theme.bright_blue,
        QuotationStatus::Accepted => theme.bright_green,
        QuotationStatus::Rejected => theme.muted,
    }
}

// ---- footer -------------------------------------------------------------------------------

fn footer(
    v: &ViewCtx<'_>,
    collapsed: bool,
    root: &WeakEntity<RootView>,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let theme = v.theme;
    v_flex()
        .gap_2()
        .p(px(10.))
        .border_t_1()
        .border_color(theme.border)
        .map(|this| {
            if collapsed {
                this.children(update_dot(theme, v.updates, v.overlay_open, cx))
            } else {
                this.children(update_card(theme, v.updates, v.overlay_open, cx))
            }
        })
        .child(account_menu(v, collapsed, root.clone()))
        .when(!collapsed, |this| this.child(version_line(v, cx)))
}

/// A card that appears only while an update needs the user: one to download, or one to restart
/// into.
fn update_card(
    theme: &Theme,
    status: &UpdateStatus,
    overlay_open: bool,
    cx: &mut Context<RootView>,
) -> Option<impl IntoElement> {
    let (title, detail) = match status {
        UpdateStatus::Available(update) => {
            ("Update available", format!("Version {}", update.version))
        }
        UpdateStatus::Downloading { update, percent } => (
            "Downloading update",
            format!("Version {} · {percent}%", update.version),
        ),
        UpdateStatus::Ready(download) => (
            "Ready to install",
            format!("Restart to use {}", download.version),
        ),
        _ => return None,
    };
    let action = status.action();
    Some(
        v_flex()
            .gap_2()
            .p(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.accent.opacity(0.35))
            .bg(theme.accent.opacity(0.08))
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Icon::new(IconName::ArrowDown)
                            .size(px(14.))
                            .text_color(theme.accent),
                    )
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(crate::text_size(12.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(theme.bright_white)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .text_size(crate::text_size(11.))
                                    .text_color(theme.muted_strong)
                                    .child(detail),
                            ),
                    ),
            )
            .children(action.map(|(label, action)| {
                Button::new("sidebar-update")
                    .info()
                    .xsmall()
                    .tab_stop(!overlay_open)
                    .w_full()
                    .label(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_update_action(action, window, cx);
                    }))
            })),
    )
}

/// The collapsed rail's stand-in for [`update_card`]: an icon button that runs the same action
/// (download, or restart into the update), with the details in its tooltip.
fn update_dot(
    theme: &Theme,
    status: &UpdateStatus,
    overlay_open: bool,
    cx: &mut Context<RootView>,
) -> Option<impl IntoElement> {
    let tooltip = match status {
        UpdateStatus::Available(update) => format!("Update available: version {}", update.version),
        UpdateStatus::Downloading { update, percent } => {
            format!("Downloading version {} · {percent}%", update.version)
        }
        UpdateStatus::Ready(download) => format!("Restart to use version {}", download.version),
        _ => return None,
    };
    let action = status.action();
    Some(
        h_flex().justify_center().child(
            Button::new("sidebar-update-dot")
                .ghost()
                .small()
                .tab_stop(!overlay_open)
                .icon(
                    Icon::new(IconName::ArrowDown)
                        .size(px(14.))
                        .text_color(theme.accent),
                )
                .tooltip(tooltip)
                .on_click(cx.listener(move |this, _, window, cx| match action {
                    Some((_, action)) => this.run_update_action(action, window, cx),
                    // Mid-download there is nothing to press; show the progress in Settings.
                    None => {
                        // A search left in the box would show its own match instead.
                        let search = this.settings_form.search.clone();
                        search.update(cx, |input, cx| input.set_value("", window, cx));
                        this.settings_form.page = SettingsPage::About;
                        this.show(Section::Settings, window, cx);
                    }
                })),
        ),
    )
}

/// The signed-in account; clicking it opens a menu of account actions.
fn account_menu(v: &ViewCtx<'_>, collapsed: bool, root: WeakEntity<RootView>) -> impl IntoElement {
    let theme = v.theme;
    let name = v.user.username.clone();
    let avatar = div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .size(px(28.))
        .rounded_full()
        .bg(theme.accent.opacity(0.18))
        .border_1()
        .border_color(theme.accent.opacity(0.4))
        .text_size(crate::text_size(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.accent)
        .child(nav::initials(&name));

    let trigger = Button::new("account-menu")
        .ghost()
        .tab_stop(!v.overlay_open)
        .w_full();
    let trigger = if collapsed {
        trigger.h(px(40.)).child(avatar).tooltip(name.clone())
    } else {
        trigger.h(px(44.)).child(
            h_flex()
                .w_full()
                .gap(px(10.))
                .items_center()
                .child(avatar)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .items_start()
                        .child(
                            div()
                                .w_full()
                                .truncate()
                                .text_size(crate::text_size(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.bright_white)
                                .child(name.clone()),
                        )
                        .child(
                            div()
                                .text_size(crate::text_size(11.))
                                .text_color(theme.muted_strong)
                                .child(user_role(v.user)),
                        ),
                )
                .child(
                    Icon::new(IconName::ChevronsUpDown)
                        .size(px(14.))
                        .text_color(theme.muted),
                ),
        )
    };

    trigger.dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
        account_items(menu, &name, root.clone())
    })
}

fn account_items(menu: PopupMenu, name: &str, root: WeakEntity<RootView>) -> PopupMenu {
    let item = |label: &'static str,
                icon: IconName,
                run: fn(&mut RootView, &mut Window, &mut Context<RootView>)| {
        let root = root.clone();
        PopupMenuItem::new(label)
            .icon(icon)
            .on_click(move |_, window, cx| {
                root.update(cx, |this, cx| {
                    run(this, window, cx);
                    cx.notify();
                })
                .ok();
            })
    };
    menu.min_w(px(220.))
        .label(format!("Signed in as {name}"))
        .item(item("Settings", IconName::Settings, |this, window, cx| {
            this.open_section(Section::Settings, window, cx);
        }))
        .item(item(
            "Change password",
            IconName::Asterisk,
            |this, window, cx| {
                this.open_password_change(window, cx);
            },
        ))
        .item(item(
            "Check for updates",
            IconName::RotateCw,
            |this, window, cx| {
                this.check_for_updates(true, window, cx);
            },
        ))
        .separator()
        .item(item("Sign out", IconName::ArrowLeft, |this, window, cx| {
            this.sign_out(window, cx);
        }))
}

/// The build's version, with a quiet way to check for a newer one.
fn version_line(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> impl IntoElement {
    let theme = v.theme;
    let checking = matches!(v.updates, UpdateStatus::Checking);
    let up_to_date = matches!(v.updates, UpdateStatus::UpToDate);
    h_flex()
        .px(px(6.))
        .items_center()
        .gap_1()
        .text_size(crate::text_size(11.))
        .text_color(theme.muted_strong)
        .child(format!("v{}", env!("CARGO_PKG_VERSION")))
        .when(up_to_date, |this| {
            this.child("·").child(
                div()
                    .text_color(theme.bright_green.opacity(0.8))
                    .child("Up to date"),
            )
        })
        .child(div().flex_1())
        .when(!matches!(v.updates, UpdateStatus::Unavailable), |this| {
            this.child(
                Button::new("sidebar-check-updates")
                    .ghost()
                    .xsmall()
                    .tab_stop(!v.overlay_open)
                    .icon(IconName::RotateCw)
                    .loading(checking)
                    .tooltip_with_action("Check for updates", &CheckForUpdates, None)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.run_update_action(UpdateAction::Check, window, cx);
                    })),
            )
        })
}
