//! Global search: a palette over everything loaded for the signed-in user that jumps to the
//! record picked.

use gpui::{div, prelude::*, px, AnyElement, Context, Entity, SharedString, Window};
use gpui_component::{
    command::{Command, CommandItem, CommandState},
    h_flex,
    tag::Tag,
    v_flex, IndexPath,
};
use vassl_tools_core::{search, AuthUser, SearchHit, SearchSources, SearchTarget};

use crate::{app::Section, theme::Theme, workspace::Workspace, RootView};

pub(crate) struct GlobalSearch {
    pub open: bool,
    state: Entity<CommandState>,
}

impl GlobalSearch {
    pub fn new(window: &mut Window, cx: &mut Context<RootView>) -> Self {
        Self {
            open: false,
            state: cx.new(|cx| CommandState::new(window, cx)),
        }
    }

    fn query(&self, cx: &gpui::App) -> SharedString {
        self.state.read(cx).query(cx)
    }
}

/// The section a hit opens in.
pub(crate) fn target_section(target: SearchTarget) -> Section {
    match target {
        SearchTarget::Product(_) => Section::Inventory,
        SearchTarget::Supplier(_) => Section::Suppliers,
        SearchTarget::Project(_) => Section::Projects,
        SearchTarget::Quotation(_) => Section::Quotations,
    }
}

/// Searches only the records `user` may open.
pub(crate) fn hits_for(query: &str, data: &Workspace, user: &AuthUser) -> Vec<SearchHit> {
    let allowed = |section: Section| section.is_visible_to(user);
    let quotes = allowed(Section::Quotations);
    search(
        query,
        SearchSources {
            products: if allowed(Section::Inventory) {
                &data.products.items
            } else {
                &[]
            },
            suppliers: if allowed(Section::Suppliers) {
                &data.suppliers.items
            } else {
                &[]
            },
            projects: if quotes { &data.projects.items } else { &[] },
            quotations: if quotes { &data.quotations.items } else { &[] },
        },
    )
}

impl RootView {
    pub(crate) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.is_none() || self.auth_gate().is_some() || self.overlay_open() {
            return;
        }
        self.search.open = true;
        let state = self.search.state.clone();
        state.update(cx, |state, cx| state.set_query("", window, cx));
        // The palette learns it has a search field on its first render, so focus after it.
        window
            .on_next_frame(move |window, cx| state.update(cx, |state, cx| state.focus(window, cx)));
        cx.notify();
    }

    pub(crate) fn close_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.open = false;
        self.focus_handle.focus(window, cx);
        cx.notify();
    }

    /// Opens the section of `target` and selects the record in it.
    pub(crate) fn go_to(
        &mut self,
        target: SearchTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let section = target_section(target);
        let id = match target {
            SearchTarget::Product(id)
            | SearchTarget::Supplier(id)
            | SearchTarget::Project(id)
            | SearchTarget::Quotation(id) => id,
        };
        // A filter that hides the record would make the jump look like it did nothing.
        let filter = match section {
            Section::Suppliers => Some(&self.supplier_filter),
            Section::Inventory => Some(&self.inventory_filter),
            _ => None,
        };
        if let Some(filter) = filter {
            filter.update(cx, |input, cx| input.set_value("", window, cx));
        }
        self.state.select(section);
        self.select_record(section, id, window, cx);
        self.close_search(window, cx);
    }

    pub(crate) fn render_search(
        &self,
        theme: &Theme,
        user: &AuthUser,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Parts of the palette are drawn later, so they keep their own copy.
        let theme = *theme;
        let query = self.search.query(cx);
        let hits = hits_for(&query, &self.data, user);
        let targets: Vec<SearchTarget> = hits.iter().map(|hit| hit.target).collect();
        let blank = query.trim().is_empty();
        let root = cx.entity().downgrade();
        let on_query = root.clone();
        let on_cancel = root.clone();

        let palette = Command::new(&self.search.state)
            .filterable(false)
            .bordered(false)
            .placeholder("Search products, suppliers, projects and quotations")
            .max_h(px(380.))
            .items(
                hits.into_iter()
                    .map(|hit| search_item(&theme, hit))
                    .collect::<Vec<_>>(),
            )
            .on_query(move |_, _, cx| {
                on_query.update(cx, |_, cx| cx.notify()).ok();
            })
            .on_confirm(move |index: IndexPath, window, cx| {
                if let Some(target) = targets.get(index.row).copied() {
                    root.update(cx, |this, cx| this.go_to(target, window, cx))
                        .ok();
                }
            })
            .on_cancel(move |window, cx| {
                on_cancel
                    .update(cx, |this, cx| this.close_search(window, cx))
                    .ok();
            })
            .empty(move |_, _, _| {
                div()
                    .p(px(14.))
                    .text_size(crate::text_size(13.))
                    .text_color(theme.muted_strong)
                    .child(if blank {
                        "Type a name, SKU, client, email or quotation number."
                    } else {
                        "Nothing matches that search."
                    })
            });

        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .justify_center()
            // Top-aligned so the panel grows with its results instead of stretching.
            .items_start()
            .pt(px(96.))
            .bg(gpui::rgba(0x00000099))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _, window, cx| this.close_search(window, cx)),
            )
            .child(
                v_flex()
                    .id("global-search")
                    .w(px(600.))
                    .max_h(px(460.))
                    .p(px(8.))
                    .rounded(px(16.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.modal_bg)
                    .shadow_lg()
                    // Clicks inside the palette must not reach the backdrop.
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(palette),
            )
            .into_any_element()
    }
}

fn search_item(theme: &Theme, hit: SearchHit) -> CommandItem {
    let SearchHit {
        target,
        label,
        detail,
    } = hit;
    // The row is drawn later, so it keeps its own copy.
    let theme = *theme;
    CommandItem::new().label(label.clone()).child(move |_, _| {
        h_flex()
            .w_full()
            .gap_3()
            .items_center()
            .child(
                div().w(px(84.)).flex_none().child(
                    Tag::secondary()
                        .outline()
                        .rounded_full()
                        .child(target.kind_label()),
                ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(crate::text_size(13.))
                    .text_color(theme.bright_white)
                    .child(label.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(px(220.))
                    .truncate()
                    .text_size(crate::text_size(12.))
                    .text_color(theme.muted)
                    .child(detail.clone()),
            )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vassl_tools_core::{AccountStatus, Permissions, Product, Supplier};

    fn user(permissions: Permissions) -> AuthUser {
        AuthUser {
            id: 2,
            username: "clerk".into(),
            is_admin: false,
            permissions,
            must_change_password: false,
            status: AccountStatus::Active,
        }
    }

    fn workspace() -> Workspace {
        let mut data = Workspace::default();
        data.products.replace(vec![Product {
            id: 1,
            sku: "CAM-1".into(),
            name: "Acme camera".into(),
            category: None,
            unit: "pcs".into(),
            min_stock_level: 0.0,
            description: None,
            notes: None,
            preferred_supplier_id: None,
            created_at: String::new(),
            model_number: None,
            part_number: None,
            duty_percent: 0.0,
            end_of_life: false,
            replacement: None,
        }]);
        data.suppliers.replace(vec![Supplier {
            id: 5,
            name: "Acme Ltd".into(),
            contact_person: None,
            email: None,
            phone: None,
            address: None,
            notes: None,
            created_at: String::new(),
        }]);
        data
    }

    #[test]
    fn search_skips_sections_the_user_cannot_open() {
        let data = workspace();
        let clerk = hits_for("acme", &data, &user(Permissions::default()));
        assert_eq!(
            clerk.iter().map(|hit| hit.target).collect::<Vec<_>>(),
            [SearchTarget::Supplier(5)]
        );
        let stock_keeper = hits_for(
            "acme",
            &data,
            &user(Permissions {
                inventory: true,
                ..Permissions::default()
            }),
        );
        assert_eq!(stock_keeper.len(), 2);
    }

    #[test]
    fn hits_open_the_section_that_lists_them() {
        assert_eq!(
            target_section(SearchTarget::Quotation(1)),
            Section::Quotations
        );
        assert_eq!(target_section(SearchTarget::Project(1)), Section::Projects);
    }
}
