//! What can be done to a table row without the detail panel: the right-click menu, and moving
//! the selection with the arrow keys.

use std::{cell::Cell, rc::Rc};

use gpui::{
    canvas, div, prelude::*, AnyElement, ClipboardItem, Context, Entity, ScrollHandle, Window,
};
use gpui_component::menu::{ContextMenuExt as _, PopupMenuItem};
use vassl_tools_core::{AuthUser, Permission};

use crate::{app::Section, forms::StockDirection, workspace::DeleteTarget, RootView};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowAction {
    Open,
    Edit,
    Receive,
    Withdraw,
    CopySku,
    Delete,
}

impl RowAction {
    fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Edit => "Edit",
            Self::Receive => "Receive stock",
            Self::Withdraw => "Withdraw stock",
            Self::CopySku => "Copy SKU",
            Self::Delete => "Delete…",
        }
    }
}

/// The menu of a row in `section`, holding only what `user` may do.
pub(crate) fn actions_for(section: Section, user: &AuthUser) -> Vec<RowAction> {
    let mut actions = vec![RowAction::Open];
    if section == Section::AuditLog {
        return actions;
    }
    // Changing an existing price needs its own grant.
    if section != Section::Pricebook || user.can(Permission::PriceEdit) {
        actions.push(RowAction::Edit);
    }
    if section == Section::Inventory {
        actions.extend([RowAction::Receive, RowAction::Withdraw, RowAction::CopySku]);
    }
    if user.can(Permission::Delete) {
        actions.push(RowAction::Delete);
    }
    actions
}

/// `content` with the right-click menu of row `id`.
pub(crate) fn with_menu(
    content: impl IntoElement,
    view: Entity<RootView>,
    section: Section,
    id: i64,
    cell: usize,
    actions: Vec<RowAction>,
) -> AnyElement {
    let name = format!("row-menu-{section:?}-{id}-{cell}");
    div()
        .id(gpui::SharedString::from(name.clone()))
        .debug_selector(move || name)
        .w_full()
        .min_w_0()
        .child(content)
        .context_menu(move |menu, _, _| {
            actions.iter().fold(menu, |menu, &action| {
                let view = view.clone();
                menu.item(
                    PopupMenuItem::new(action.label()).on_click(move |_, window, cx| {
                        view.update(cx, |this, cx| {
                            this.run_row_action(section, id, action, window, cx);
                        });
                    }),
                )
            })
        })
        .into_any_element()
}

/// Draws nothing; once the selected row is laid out, scrolls the page so all of it shows.
pub(crate) fn reveal(scroll: ScrollHandle, wanted: Rc<Cell<bool>>) -> impl IntoElement {
    canvas(
        move |row, window, _| {
            if !wanted.take() {
                return;
            }
            let page = scroll.bounds();
            let shift = if row.top() < page.top() {
                page.top() - row.top()
            } else if row.bottom() > page.bottom() {
                page.bottom() - row.bottom()
            } else {
                return;
            };
            let mut offset = scroll.offset();
            offset.y += shift;
            scroll.set_offset(offset);
            window.refresh();
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// The row `step` places from the selected one, staying within the list. With nothing selected
/// in the list, the first row.
fn neighbour(rows: &[i64], selected: Option<i64>, step: isize) -> Option<i64> {
    let at = selected.and_then(|id| rows.iter().position(|&row| row == id));
    let next = match at {
        Some(at) => at
            .saturating_add_signed(step)
            .min(rows.len().saturating_sub(1)),
        None => 0,
    };
    rows.get(next).copied()
}

impl RootView {
    pub(crate) fn run_row_action(
        &mut self,
        section: Section,
        id: i64,
        action: RowAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_record(section, id, window, cx);
        match action {
            RowAction::Open => {}
            RowAction::Edit => match section {
                Section::Inventory => self.open_product_edit_form(id, window, cx),
                Section::Pricebook => self.open_price_edit_form(id, window, cx),
                Section::Quotations => self.open_quotation_edit_form(id, window, cx),
                Section::Projects => self.open_project_edit_form(id, window, cx),
                Section::Suppliers => self.open_supplier_edit_form(id, window, cx),
                Section::Home | Section::AuditLog | Section::Settings => {}
            },
            RowAction::Receive => self.open_stock_form(StockDirection::Receive, window, cx),
            RowAction::Withdraw => self.open_stock_form(StockDirection::Withdraw, window, cx),
            RowAction::CopySku => {
                if let Some(product) = self.data.product(id) {
                    cx.write_to_clipboard(ClipboardItem::new_string(product.sku.clone()));
                }
            }
            // The detail panel then asks to confirm, as for its own Delete button.
            RowAction::Delete => {
                self.pending_delete = match section {
                    Section::Inventory => Some(DeleteTarget::Product),
                    Section::Pricebook => Some(DeleteTarget::PriceEntry),
                    Section::Quotations => Some(DeleteTarget::Quotation),
                    Section::Projects => Some(DeleteTarget::Project),
                    Section::Suppliers => Some(DeleteTarget::Supplier),
                    Section::Home | Section::AuditLog | Section::Settings => None,
                };
                self.reveal_confirm.set(true);
            }
        }
        cx.notify();
    }

    /// Moves the selection in the current table by one row.
    pub(crate) fn select_adjacent(
        &mut self,
        step: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let section = self.state.selected_section;
        let selected = match section {
            Section::Inventory => self.selection.product,
            Section::Pricebook => self.selection.price_entry,
            Section::Quotations => self.selection.quotation,
            Section::Projects => self.selection.project,
            Section::Suppliers => self.selection.supplier,
            Section::AuditLog => self.selection.audit,
            Section::Home | Section::Settings => None,
        };
        let next = neighbour(&self.row_ids.borrow(), selected, step);
        match next {
            Some(id) if !self.overlay_open() && section != Section::Settings => {
                self.select_record(section, id, window, cx);
                self.reveal_selection.set(true);
                cx.notify();
            }
            _ => cx.propagate(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vassl_tools_core::{AccountStatus, Permissions};

    #[test]
    fn arrows_stop_at_the_ends() {
        let rows = [10, 20, 30];
        assert_eq!(neighbour(&rows, Some(10), 1), Some(20));
        assert_eq!(neighbour(&rows, Some(30), 1), Some(30));
        assert_eq!(neighbour(&rows, Some(10), -1), Some(10));
        assert_eq!(neighbour(&rows, Some(99), 1), Some(10));
        assert_eq!(neighbour(&[], Some(1), 1), None);
    }

    #[test]
    fn menus_offer_only_what_the_user_may_do() {
        let user = AuthUser {
            id: 1,
            username: "clerk".into(),
            is_admin: false,
            permissions: Permissions::default(),
            must_change_password: false,
            status: AccountStatus::Active,
        };
        assert_eq!(
            actions_for(Section::Pricebook, &user),
            vec![RowAction::Open]
        );
        assert_eq!(
            actions_for(Section::Suppliers, &user),
            vec![RowAction::Open, RowAction::Edit]
        );
    }
}
