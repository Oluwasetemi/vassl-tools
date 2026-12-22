//! The Settings screen: its own navigation with search, a breadcrumb header, and pages of
//! headed card groups whose rows put a title and description on the left and a control on the
//! right.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, Keystroke, SharedString};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    input::Input,
    kbd::Kbd,
    scroll::ScrollableElement as _,
    select::Select,
    switch::Switch,
    v_flex, Disableable as _, Icon, IconName, Sizable as _,
};

use vassl_tools_core::{license::mask_key, AccountStatus};

use super::ViewCtx;
use crate::{
    actions::SHORTCUTS,
    appearance::{self, Appearance},
    forms::{error_tag, grants_summary, user_role},
    license_view::LicenseStatus,
    settings_pages::{shown_page, visible_nav, Control, SettingsPage},
    shortcuts,
    theme::Theme,
    updates::{UpdateAction, UpdateStatus},
    RootView,
};

fn page_icon(page: SettingsPage) -> IconName {
    match page {
        SettingsPage::General => IconName::Settings2,
        SettingsPage::Inventory => IconName::Inbox,
        SettingsPage::PriceBook => IconName::BookOpen,
        SettingsPage::Quotations => IconName::FileText,
        SettingsPage::Appearance => IconName::Sun,
        SettingsPage::Shortcuts => IconName::SquareTerminal,
        SettingsPage::Help => IconName::BookOpen,
        SettingsPage::WhatsNew => IconName::Star,
        SettingsPage::License => IconName::CircleCheck,
        SettingsPage::About => IconName::Info,
        SettingsPage::Users => IconName::User,
        SettingsPage::Data => IconName::HardDrive,
    }
}

pub(super) fn render(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    let form = v.settings_form;
    let query = form.search.read(cx).value().to_string();
    let shown = shown_page(form.page, &query, v.user);
    let page = shown
        .or(Some(form.page).filter(|page| page.is_visible_to(v.user)))
        .unwrap_or_default();
    h_flex()
        .size_full()
        .items_start()
        .child(nav(v, &query, page, cx))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(header(v, page, cx))
                .child(
                    div().flex_1().min_h_0().overflow_y_scrollbar().child(
                        v_flex()
                            .w_full()
                            .max_w(px(820.))
                            .mx_auto()
                            .px(px(40.))
                            .py(px(32.))
                            .gap(px(28.))
                            .when(shown.is_none(), |this| {
                                this.child(
                                    div()
                                        .text_size(crate::text_size(14.))
                                        .text_color(v.theme.muted)
                                        .child("No settings match your search."),
                                )
                            })
                            .children(page_body(v, page, &query, cx))
                            .when_some(form.state.error.clone(), |this, error| {
                                this.child(error_tag(error))
                            }),
                    ),
                ),
        )
        .into_any_element()
}

fn nav(
    v: &ViewCtx<'_>,
    query: &str,
    selected: SettingsPage,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let theme = v.theme;
    let form = v.settings_form;
    let groups = visible_nav(query, v.user);
    v_flex()
        .w(px(260.))
        .flex_none()
        .h_full()
        .gap_1()
        .px(px(14.))
        .pt(px(42.))
        .pb(px(14.))
        .border_r_1()
        .border_color(theme.border)
        .bg(theme.sidebar_bg)
        .child(
            div().pb(px(10.)).child(
                Input::new(&form.search)
                    .prefix(IconName::Search)
                    .cleanable(true),
            ),
        )
        .when(groups.is_empty(), |this| {
            this.child(
                div()
                    .px(px(10.))
                    .text_size(crate::text_size(13.))
                    .text_color(theme.muted)
                    .child("No settings match."),
            )
        })
        .children(groups.into_iter().map(|(heading, pages)| {
            v_flex()
                .gap_1()
                .when_some(heading, |this, heading| {
                    this.child(
                        div()
                            .pt(px(14.))
                            .pb(px(4.))
                            .px(px(10.))
                            .text_size(crate::text_size(12.))
                            .text_color(theme.muted)
                            .child(heading),
                    )
                })
                .children(pages.into_iter().map(|page| {
                    let active = page == selected;
                    h_flex()
                        .id(SharedString::from(format!("settings-nav-{page:?}")))
                        .gap_3()
                        .items_center()
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(10.))
                        .cursor_pointer()
                        .text_size(crate::text_size(14.))
                        .when(active, |this| {
                            this.bg(theme.selected).text_color(theme.bright_white)
                        })
                        .when(!active, |this| {
                            this.text_color(theme.muted_strong)
                                .hover(|style| style.bg(theme.hover))
                        })
                        .child(Icon::new(page_icon(page)).size(px(16.)))
                        .child(page.label())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.settings_form.page = page;
                            this.settings_form.state.error = None;
                            cx.notify();
                        }))
                }))
        }))
}

fn header(v: &ViewCtx<'_>, page: SettingsPage, cx: &mut Context<RootView>) -> impl IntoElement {
    let theme = v.theme;
    let form = v.settings_form;
    let saving = v.save.is_saving();
    let dirty = form.is_dirty(page, cx);
    let restorable = form.differs_from_defaults(page, cx);
    h_flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px(px(28.))
        .h(px(60.))
        .border_b_1()
        .border_color(theme.border)
        .child(
            div()
                .text_size(crate::text_size(16.))
                .text_color(theme.muted_strong)
                .child("Settings"),
        )
        .child(
            div()
                .text_size(crate::text_size(16.))
                .text_color(theme.muted)
                .child("/"),
        )
        .child(
            div()
                .text_size(crate::text_size(16.))
                .text_color(theme.bright_white)
                .child(page.label()),
        )
        .child(div().flex_1())
        .when(page.edits_defaults() && !v.user.is_admin, |this| {
            this.child(
                div()
                    .text_size(crate::text_size(12.))
                    .text_color(theme.muted_strong)
                    .child("Only administrators can change these defaults."),
            )
        })
        .when(page.edits_defaults() && v.user.is_admin, |this| {
            this.child(
                Button::new("settings-restore")
                    .ghost()
                    .small()
                    .tab_stop(!v.overlay_open)
                    .icon(IconName::RotateCw)
                    .label("Restore defaults")
                    .disabled(!restorable || saving)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.settings_form.restore_defaults(page, window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("settings-save")
                    .debug_selector(|| "settings-save".into())
                    .primary()
                    .small()
                    .tab_stop(!v.overlay_open)
                    .label(if dirty { "Save changes" } else { "Saved" })
                    .loading(saving)
                    .disabled(!dirty || saving)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.submit_settings_form(window, cx);
                        cx.notify();
                    })),
            )
        })
        .child(
            Button::new("settings-close")
                .ghost()
                .small()
                .tab_stop(!v.overlay_open)
                .icon(IconName::Close)
                .tooltip("Close settings")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.close_settings(window, cx);
                })),
        )
}

fn page_body(
    v: &ViewCtx<'_>,
    page: SettingsPage,
    query: &str,
    cx: &mut Context<RootView>,
) -> Vec<AnyElement> {
    let theme = v.theme;
    page.matching(query)
        .into_iter()
        .map(|section| {
            v_flex()
                .gap_3()
                .child(
                    div()
                        .text_size(crate::text_size(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(section.heading),
                )
                .child(
                    v_flex()
                        .rounded(px(14.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(theme.surface)
                        .overflow_hidden()
                        .when_some(document(&section.rows), |this, document| {
                            this.p(px(20.)).child(crate::help::render(theme, document))
                        })
                        .children(
                            expand_rows(v, section.rows)
                                .into_iter()
                                .filter(|row| {
                                    !matches!(row.action, RowAction::Control(Control::Document(_)))
                                })
                                .enumerate()
                                .map(|(index, row)| {
                                    h_flex()
                                        .gap_6()
                                        .items_center()
                                        .justify_between()
                                        .px(px(20.))
                                        .py(px(16.))
                                        .when(index > 0, |this| {
                                            this.border_t_1().border_color(theme.border)
                                        })
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .min_w_0()
                                                .gap_1()
                                                .child(
                                                    div()
                                                        .text_size(crate::text_size(14.))
                                                        .text_color(theme.bright_white)
                                                        .child(row.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(crate::text_size(13.))
                                                        .text_color(theme.muted_strong)
                                                        .child(row.description.clone()),
                                                ),
                                        )
                                        .child(div().flex_none().child(match row.action {
                                            RowAction::Control(kind) => control(v, kind, cx),
                                            RowAction::EditUser(id) => {
                                                edit_user_button(id, v.overlay_open, cx)
                                            }
                                            RowAction::Nothing => div().into_any_element(),
                                        }))
                                }),
                        ),
                )
                .into_any_element()
        })
        .collect()
}

/// The document a section holds, if it is one.
fn document(rows: &[crate::settings_pages::Row]) -> Option<crate::help::Document> {
    rows.iter().find_map(|row| match row.control {
        Control::Document(document) => Some(document),
        _ => None,
    })
}

/// A row ready to draw: the static rows, with [`Control::Users`] expanded to one per account.
struct ShownRow {
    title: SharedString,
    description: SharedString,
    action: RowAction,
}

/// What a shown row puts on its right.
enum RowAction {
    Control(Control),
    EditUser(i64),
    Nothing,
}

fn expand_rows(v: &ViewCtx<'_>, rows: Vec<crate::settings_pages::Row>) -> Vec<ShownRow> {
    let mut shown = Vec::new();
    for row in rows {
        if row.control != Control::Users {
            shown.push(ShownRow {
                title: row.title.into(),
                description: row.description.into(),
                action: RowAction::Control(row.control),
            });
            continue;
        }
        if let Some(error) = &v.data.users.error {
            shown.push(ShownRow {
                title: "Could not load accounts".into(),
                description: error.clone().into(),
                action: RowAction::Nothing,
            });
        }
        shown.extend(v.data.users.items.iter().map(|user| {
            let mut description = vec![user_role(user).to_owned(), grants_summary(user)];
            if user.status != AccountStatus::Active {
                description.push("Deactivated".into());
            } else if user.must_change_password {
                description.push("Must set a new password".into());
            }
            ShownRow {
                title: if user.id == v.user.id {
                    format!("{} (you)", user.username).into()
                } else {
                    user.username.clone().into()
                },
                description: description.join(" · ").into(),
                // Administrator accounts are not edited here.
                action: if user.is_admin {
                    RowAction::Nothing
                } else {
                    RowAction::EditUser(user.id)
                },
            }
        }));
    }
    shown
}

fn edit_user_button(id: i64, overlay_open: bool, cx: &mut Context<RootView>) -> AnyElement {
    Button::new(SharedString::from(format!("edit-user-{id}")))
        .secondary()
        .small()
        .tab_stop(!overlay_open)
        .label("Edit")
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_user_edit_form(id, window, cx);
        }))
        .into_any_element()
}

fn value_text(theme: &Theme, text: impl Into<SharedString>) -> AnyElement {
    div()
        .max_w(px(320.))
        .truncate()
        .text_size(crate::text_size(13.))
        .text_color(theme.foreground)
        .child(text.into())
        .into_any_element()
}

fn field(
    input: &gpui::Entity<gpui_component::input::InputState>,
    width: f32,
    disabled: bool,
) -> AnyElement {
    div()
        .w(px(width))
        .child(Input::new(input).disabled(disabled))
        .into_any_element()
}

fn control(v: &ViewCtx<'_>, control: Control, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let form = v.settings_form;
    let read_only = !v.user.is_admin;
    match control {
        Control::Username => value_text(theme, v.user.username.clone()),
        Control::Role => value_text(theme, user_role(v.user)),
        Control::ChangePassword => Button::new("settings-change-password")
            .secondary()
            .small()
            .tab_stop(!v.overlay_open)
            .label("Change password")
            .on_click(cx.listener(|this, _, window, cx| this.open_password_change(window, cx)))
            .into_any_element(),
        Control::SignOut => Button::new("settings-sign-out")
            .danger()
            .ghost()
            .small()
            .tab_stop(!v.overlay_open)
            .label("Sign out")
            .on_click(cx.listener(|this, _, window, cx| this.sign_out(window, cx)))
            .into_any_element(),
        Control::LowStock => field(&form.low_stock, 120., read_only),
        Control::DefaultUnit => field(&form.default_unit, 120., read_only),
        Control::SkuAuto => Switch::new("settings-sku-auto")
            .checked(form.sku_auto)
            .disabled(read_only)
            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                this.settings_form.sku_auto = *checked;
                cx.notify();
            }))
            .into_any_element(),
        Control::SkuFields => field(&form.sku_fields, 280., read_only),
        Control::SkuSeparator => field(&form.sku_separator, 80., read_only),
        Control::Theme => theme_control(v, cx),
        Control::Font => div()
            .w(px(280.))
            .child(Select::new(&form.font).placeholder("System default"))
            .into_any_element(),
        Control::TextSize => text_size_control(v, cx),
        // Drawn by `page_body` across the whole card.
        Control::Document(_) => div().into_any_element(),
        Control::LastBackup => value_text(
            theme,
            v.data
                .last_backup
                .as_deref()
                .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
                .map_or_else(
                    || "Never".to_owned(),
                    |at| {
                        at.with_timezone(&chrono::Local)
                            .format("%Y-%m-%d %H:%M")
                            .to_string()
                    },
                ),
        ),
        Control::Reset => Button::new("settings-reset")
            .danger()
            .small()
            .tab_stop(!v.overlay_open)
            .label("Reset…")
            .on_click(cx.listener(|this, _, _, cx| this.choose_reset(cx)))
            .into_any_element(),
        Control::Currency => field(&form.currency, 120., read_only),
        Control::ExchangeRate => field(&form.rate, 120., read_only),
        Control::Markup => field(&form.margin, 120., read_only),
        Control::QuotePrefix => field(&form.quote_prefix, 160., read_only),
        Control::Gct => field(&form.tax_rate, 120., read_only),
        Control::ValidityDays => field(&form.validity_days, 120., read_only),
        Control::NotesTemplate => field(&form.notes_template, 280., read_only),
        Control::Shortcut(index) => shortcut_control(v, index, cx),
        Control::ResetShortcuts => div()
            .debug_selector(|| "reset-shortcuts".into())
            .child(
                Button::new("settings-reset-shortcuts")
                    .outline()
                    .small()
                    .tab_stop(!v.overlay_open)
                    .label("Reset all")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.reset_all_shortcuts(window, cx);
                    })),
            )
            .into_any_element(),
        Control::AddUser => Button::new("settings-add-user")
            .primary()
            .small()
            .tab_stop(!v.overlay_open)
            .icon(IconName::Plus)
            .label("New user")
            .on_click(cx.listener(|this, _, window, cx| this.open_user_form(window, cx)))
            .into_any_element(),
        // Expanded into account rows before drawing; see `expand_rows`.
        Control::Users => div().into_any_element(),
        Control::LicenseEdition => value_text(
            theme,
            match &v.licensing.status {
                LicenseStatus::Active { license, .. } => license.edition.label(),
                _ => "No key needed",
            },
        ),
        Control::LicenseExpiry => value_text(
            theme,
            match &v.licensing.status {
                LicenseStatus::Active { license, .. } => license
                    .expires
                    .map_or_else(|| "Never".to_owned(), |date| date.to_string()),
                _ => "Never".to_owned(),
            },
        ),
        Control::LicenseKey => value_text(
            theme,
            match &v.licensing.status {
                LicenseStatus::Active { key, .. } => mask_key(key),
                _ => "None".to_owned(),
            },
        ),
        Control::Version => value_text(
            theme,
            v.licensing.build_expires.map_or_else(
                || env!("CARGO_PKG_VERSION").to_owned(),
                |last| format!("{}, works until {last}", env!("CARGO_PKG_VERSION")),
            ),
        ),
        Control::Updates => update_control(v, cx),
        Control::DataFile => value_text(
            theme,
            v.db_path
                .map_or_else(|| "Not open".to_owned(), |path| path.display().to_string()),
        ),
        Control::Logs => Button::new("settings-show-logs")
            .outline()
            .small()
            .tab_stop(!v.overlay_open)
            .icon(IconName::FolderOpen)
            .label("Show logs")
            .on_click(cx.listener(|this, _, _, cx| {
                let dir = this
                    .db_path
                    .as_deref()
                    .map(vassl_tools_data::logs_dir_for)
                    .unwrap_or_else(vassl_tools_data::logs_dir);
                // The folder is created at startup; open it, or its parent if logging failed.
                if dir.is_dir() {
                    cx.open_with_system(&dir);
                } else if let Some(parent) = dir.parent() {
                    cx.reveal_path(parent);
                }
            }))
            .into_any_element(),
        Control::RevealDataFile => Button::new("settings-reveal-data")
            .outline()
            .small()
            .tab_stop(!v.overlay_open)
            .icon(IconName::FolderOpen)
            .label("Show in Finder")
            .disabled(v.db_path.is_none())
            .on_click(cx.listener(|this, _, _, cx| this.reveal_data_file(cx)))
            .into_any_element(),
        Control::BackUp => Button::new("settings-back-up")
            .outline()
            .small()
            .tab_stop(!v.overlay_open)
            .label("Back up…")
            .on_click(cx.listener(|this, _, window, cx| this.back_up_database(window, cx)))
            .into_any_element(),
        Control::Restore => Button::new("settings-restore")
            .danger()
            .small()
            .tab_stop(!v.overlay_open)
            .label("Restore…")
            .on_click(cx.listener(|this, _, window, cx| this.choose_restore(window, cx)))
            .into_any_element(),
        Control::Import => Button::new("settings-import")
            .outline()
            .small()
            .tab_stop(!v.overlay_open)
            .label("Import…")
            .loading(v.importing)
            .on_click(cx.listener(|this, _, window, cx| this.import_spreadsheet(window, cx)))
            .into_any_element(),
    }
}

fn theme_control(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    let light = Appearance::from_preferences(v.preferences).light;
    h_flex()
        .gap_2()
        .children([("Dark", false), ("Light", true)].map(|(label, value)| {
            let button = Button::new(label)
                .small()
                .tab_stop(!v.overlay_open)
                .label(label);
            let button = if value == light {
                button.primary()
            } else {
                button.outline()
            };
            let button = button.on_click(cx.listener(move |this, _, window, cx| {
                let saved = if value { "light" } else { "dark" };
                this.set_preference(appearance::THEME.into(), Some(saved.into()), window, cx);
            }));
            div()
                .debug_selector(move || format!("theme-{label}"))
                .child(button)
        }))
        .into_any_element()
}

fn text_size_control(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    let percent = Appearance::from_preferences(v.preferences).percent();
    let step = |id: &'static str, label: &'static str, by: f32, cx: &mut Context<RootView>| {
        Button::new(id)
            .outline()
            .small()
            .tab_stop(!v.overlay_open)
            .label(label)
            .on_click(cx.listener(move |this, _, window, cx| this.zoom(by, window, cx)))
    };
    h_flex()
        .gap_2()
        .items_center()
        .child(step("settings-smaller", "Smaller", -1.0, cx))
        .child(value_text(v.theme, format!("{percent}%")))
        .child(
            div()
                .debug_selector(|| "settings-larger".into())
                .child(step("settings-larger", "Larger", 1.0, cx)),
        )
        .into_any_element()
}

fn shortcut_control(v: &ViewCtx<'_>, index: usize, cx: &mut Context<RootView>) -> AnyElement {
    let shortcut = &SHORTCUTS[index];
    let keys = shortcuts::effective(v.preferences)
        .into_iter()
        .nth(index)
        .unwrap_or_else(|| shortcut.keys.to_owned());
    let recording = v.recording == Some(index);
    let changed = keys != shortcut.keys;
    h_flex()
        .gap_3()
        .items_center()
        .child(if recording {
            value_text(v.theme, "Press the new keys, or Esc")
        } else {
            match Keystroke::parse(&keys) {
                Ok(stroke) => Kbd::new(stroke).into_any_element(),
                Err(_) => value_text(v.theme, keys),
            }
        })
        .when(shortcut.can_change() && !recording, |row| {
            row.child(
                Button::new(SharedString::from(format!("shortcut-change-{index}")))
                    .outline()
                    .small()
                    .tab_stop(!v.overlay_open)
                    .label("Change")
                    .on_click(cx.listener(move |this, _, _, cx| this.record_shortcut(index, cx))),
            )
        })
        .when(changed && !recording, |row| {
            row.child(
                Button::new(SharedString::from(format!("shortcut-reset-{index}")))
                    .ghost()
                    .small()
                    .tab_stop(!v.overlay_open)
                    .label("Reset")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.reset_shortcut(index, window, cx)
                    })),
            )
        })
        .into_any_element()
}

/// The update status, with the button for the next step when there is one.
fn update_control(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    let busy = matches!(
        v.updates,
        UpdateStatus::Checking | UpdateStatus::Downloading { .. } | UpdateStatus::Installing
    );
    h_flex()
        .gap_3()
        .items_center()
        .child(value_text(v.theme, v.updates.summary()))
        .when(busy, |row| {
            row.child(
                Button::new("settings-update-busy")
                    .ghost()
                    .small()
                    .tab_stop(!v.overlay_open)
                    .loading(true),
            )
        })
        .when_some(v.updates.action(), |row, (label, action)| {
            let button = Button::new("settings-update")
                .small()
                .tab_stop(!v.overlay_open)
                .label(label);
            let button = if action == UpdateAction::Check {
                button.outline()
            } else {
                button.primary()
            };
            row.child(button.on_click(cx.listener(move |this, _, window, cx| {
                this.run_update_action(action, window, cx);
            })))
        })
        .into_any_element()
}
