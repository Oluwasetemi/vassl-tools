//! The home page: what needs attention today.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString};
use gpui_component::{h_flex, v_flex, Icon, IconName};
use vassl_tools_core::{Permission, QuotationStatus};

use super::{quotation_status_tag, stock_level_tag, ViewCtx};
use crate::{app::Section, forms::quantity_text, theme::Theme, RootView};

pub(super) fn render(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let mut cards = Vec::new();
    if v.user.can(Permission::Inventory) {
        cards.push(restock_card(v, cx));
    }
    if v.user.can(Permission::Quotations) {
        cards.push(open_quotes_card(v, cx));
    }
    if cards.is_empty() {
        cards.push(
            card(theme, IconName::CircleUser, "Welcome")
                .child(
                    div()
                        .text_color(theme.muted_strong)
                        .child("Your account can use Suppliers and Settings. Ask an administrator for more access."),
                )
                .into_any_element(),
        );
    }
    div()
        .grid()
        .grid_cols(2)
        .gap_4()
        .children(cards)
        .into_any_element()
}

fn card(theme: &Theme, icon: IconName, title: &'static str) -> gpui::Div {
    v_flex()
        .gap_3()
        .p(px(18.))
        .rounded(px(20.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface_raised)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(Icon::new(icon).size(px(16.)))
                .child(
                    div()
                        .text_size(crate::text_size(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(title),
                ),
        )
}

fn row_base(theme: &Theme, id: SharedString) -> gpui::Stateful<gpui::Div> {
    h_flex()
        .id(id)
        .gap_2()
        .items_center()
        .p(px(8.))
        .rounded(px(10.))
        .cursor_pointer()
        .hover(move |style| style.bg(theme.hover))
}

fn restock_card(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let alerts = v.data.restock_alerts();
    card(theme, IconName::TriangleAlert, "Restock alerts")
        .when(alerts.is_empty(), |this| {
            this.child(
                div()
                    .text_size(crate::text_size(13.))
                    .text_color(theme.muted_strong)
                    .child("Everything is above its minimum stock level."),
            )
        })
        .children(alerts.into_iter().take(10).map(|product| {
            let id = product.id;
            row_base(theme, format!("restock-{id}").into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.state.select(Section::Inventory);
                    this.select_product(id, window, cx);
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_color(theme.bright_white)
                                .child(product.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(crate::text_size(12.))
                                .text_color(theme.muted_strong)
                                .child(format!(
                                    "{} on hand · minimum {}",
                                    quantity_text(v.data.on_hand(id)),
                                    quantity_text(v.data.minimum_stock(product))
                                )),
                        ),
                )
                .child(stock_level_tag(v.data.stock_level(product)))
        }))
        .into_any_element()
}

fn open_quotes_card(v: &ViewCtx<'_>, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let open = v
        .data
        .quotations
        .items
        .iter()
        .filter(|quotation| {
            matches!(
                quotation.status,
                QuotationStatus::Draft | QuotationStatus::Sent
            )
        })
        .collect::<Vec<_>>();
    card(theme, IconName::FileText, "Open quotations")
        .when(open.is_empty(), |this| {
            this.child(
                div()
                    .text_size(crate::text_size(13.))
                    .text_color(theme.muted_strong)
                    .child("No drafts or quotations waiting on a client."),
            )
        })
        .children(open.into_iter().take(10).map(|quotation| {
            let id = quotation.id;
            let client = v
                .data
                .project(quotation.project_id)
                .map_or_else(String::new, |project| project.client_name.clone());
            row_base(theme, format!("open-quote-{id}").into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.state.select(Section::Quotations);
                    this.select_quotation(id, window, cx);
                    cx.notify();
                }))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_color(theme.bright_white)
                                .child(quotation.reference_number.clone()),
                        )
                        .child(
                            div()
                                .text_size(crate::text_size(12.))
                                .text_color(theme.muted_strong)
                                .child(client),
                        ),
                )
                .child(quotation_status_tag(quotation.status))
        }))
        .into_any_element()
}
