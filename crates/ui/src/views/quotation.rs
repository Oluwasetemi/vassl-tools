//! The quotation detail: status actions, line items and the money breakdown.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight, SharedString};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex, v_flex, IconName, Sizable as _,
};
use vassl_tools_core::{Permission, Quotation, QuotationItem, QuotationStatus, QuotationTotals};

use super::{
    confirm_delete, delete_button, detail::heading, detail::section_title, detail_line, jmd,
    quotation_status_tag, usd, ViewCtx,
};
use crate::{forms::quantity_text, theme::Theme, workspace::DeleteTarget, RootView};

/// The moves offered from each status, as (label, target).
pub(crate) fn status_actions(
    status: QuotationStatus,
) -> &'static [(&'static str, QuotationStatus)] {
    use QuotationStatus::*;
    match status {
        Draft => &[("Mark sent", Sent), ("Accept", Accepted)],
        Sent => &[
            ("Accept", Accepted),
            ("Reject", Rejected),
            ("Back to draft", Draft),
        ],
        Accepted => &[("Reopen", Sent)],
        Rejected => &[("Reopen", Draft)],
    }
}

pub(super) fn detail(
    v: &ViewCtx<'_>,
    quotation: &Quotation,
    cx: &mut Context<RootView>,
) -> AnyElement {
    let theme = v.theme;
    let project = v.data.project(quotation.project_id).map_or_else(
        || "Unknown project".to_owned(),
        |project| format!("{} · {}", project.name, project.client_name),
    );
    let lines_for_quote: &[QuotationItem] = if v.data.quotation_items_for == Some(quotation.id) {
        &v.data.quotation_items.items
    } else {
        &[]
    };
    let id = quotation.id;
    v_flex()
        .gap_3()
        .child(
            h_flex()
                .items_start()
                .child(div().flex_1().child(heading(
                    theme,
                    quotation.reference_number.clone(),
                    project,
                )))
                .child(quotation_status_tag(quotation.status)),
        )
        .child(
            h_flex()
                .gap_2()
                .flex_wrap()
                .children(
                    status_actions(quotation.status)
                        .iter()
                        .map(|&(label, target)| {
                            let button =
                                Button::new(SharedString::from(format!("status-{target:?}")))
                                    .small()
                                    .tab_stop(!v.overlay_open)
                                    .label(label)
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.change_quotation_status(target, window, cx);
                                    }));
                            if target == QuotationStatus::Accepted {
                                button.success()
                            } else {
                                button.secondary()
                            }
                        }),
                )
                .child(div().flex_1())
                .child(
                    Button::new("quotation-edit")
                        .primary()
                        .small()
                        .tab_stop(!v.overlay_open)
                        .label("Edit")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_quotation_edit_form(id, window, cx);
                            cx.notify();
                        })),
                )
                .children(delete_button(v, DeleteTarget::Quotation, cx)),
        )
        .when(v.pending_delete == Some(DeleteTarget::Quotation), |this| {
            this.child(confirm_delete(
                theme,
                v.overlay_open,
                if quotation.status.holds_stock() {
                    "Delete this accepted quotation? Its products go back into stock."
                } else {
                    "Delete this quotation and its lines?"
                },
                Box::new(cx.listener(|this, _, window, cx| {
                    this.delete_selected_quotation(window, cx);
                })),
                cx,
            ))
        })
        .when(quotation.status.holds_stock(), |this| {
            this.child(
                div()
                    .text_size(crate::text_size(12.))
                    .text_color(theme.bright_yellow)
                    .child("Accepted: changing lines moves stock straight away."),
            )
        })
        .child(
            div()
                .grid()
                .grid_cols(3)
                .gap_3()
                .child(detail_line(
                    theme,
                    "Date",
                    quotation.display_date().as_deref().unwrap_or("—"),
                ))
                .child(detail_line(
                    theme,
                    "Valid for",
                    &format!("{} days", quotation.validity_days),
                ))
                .child(detail_line(theme, "Prepared by", &quotation.created_by)),
        )
        .child(
            h_flex()
                .items_center()
                .child(section_title(theme, "Lines"))
                .child(div().flex_1())
                .child(
                    Button::new("add-line")
                        .ghost()
                        .small()
                        .tab_stop(!v.overlay_open)
                        .icon(IconName::Plus)
                        .label("Add line")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_line_item_form(window, cx);
                            cx.notify();
                        })),
                ),
        )
        .child(lines(v, quotation.id, cx))
        .child(totals(
            theme,
            &QuotationTotals::compute(quotation, lines_for_quote),
        ))
        .when_some(quotation.notes.as_ref(), |this, notes| {
            this.child(detail_line(theme, "Notes", notes))
        })
        .into_any_element()
}

fn lines(v: &ViewCtx<'_>, quotation_id: i64, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let items = &v.data.quotation_items;
    let matches_quote = v.data.quotation_items_for == Some(quotation_id);
    if matches_quote {
        if let Some(error) = &items.error {
            return div()
                .text_color(theme.bright_red)
                .child(error.clone())
                .into_any_element();
        }
    }
    if !matches_quote || items.items.is_empty() {
        return div()
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .text_size(crate::text_size(12.))
            .text_color(theme.muted)
            .child(if !matches_quote || items.loading {
                "Loading lines…"
            } else {
                "No lines yet. Add products or custom lines such as labour."
            })
            .into_any_element();
    }
    let can_delete = v.user.can(Permission::Delete);
    v_flex()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .children(items.items.iter().map(|item| {
            let item_id = item.id;
            let confirming = v.pending_delete == Some(DeleteTarget::QuotationItem(item_id));
            let unit = item.unit.as_deref().unwrap_or("");
            let mut pricing = format!(
                "{} {unit} × {}",
                quantity_text(item.quantity),
                usd(item.unit_price_usd)
            );
            if item.discount_percent > 0.0 {
                pricing.push_str(&format!(" less {}%", item.discount_percent));
            }
            v_flex()
                .p(px(10.))
                .gap_1()
                .border_b_1()
                .border_color(theme.border)
                .child(
                    h_flex()
                        .gap_2()
                        .items_start()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_color(theme.bright_white)
                                        .child(item.description.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(crate::text_size(12.))
                                        .text_color(theme.muted_strong)
                                        .child(pricing),
                                ),
                        )
                        .child(
                            div()
                                .text_color(theme.bright_white)
                                .child(usd(item.total_usd)),
                        ),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .justify_end()
                        .child(
                            Button::new(SharedString::from(format!("edit-line-{item_id}")))
                                .ghost()
                                .xsmall()
                                .tab_stop(!v.overlay_open)
                                .label("Edit")
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_line_item_edit_form(item_id, window, cx);
                                    cx.notify();
                                })),
                        )
                        .when(can_delete, |row| {
                            row.child(
                                Button::new(SharedString::from(format!("remove-line-{item_id}")))
                                    .ghost()
                                    .xsmall()
                                    .tab_stop(!v.overlay_open)
                                    .label(if confirming {
                                        "Confirm remove"
                                    } else {
                                        "Remove"
                                    })
                                    .when(confirming, |button| button.danger())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if this.pending_delete
                                            == Some(DeleteTarget::QuotationItem(item_id))
                                        {
                                            this.delete_line_item(item_id, window, cx);
                                        } else {
                                            this.pending_delete =
                                                Some(DeleteTarget::QuotationItem(item_id));
                                        }
                                        cx.notify();
                                    })),
                            )
                        }),
                )
        }))
        .into_any_element()
}

fn totals(theme: &Theme, totals: &QuotationTotals) -> impl IntoElement {
    let row = |label: String, amount: String, strong: bool| {
        h_flex()
            .text_size(crate::text_size(13.))
            .child(
                div()
                    .flex_1()
                    .text_color(if strong {
                        theme.bright_white
                    } else {
                        theme.muted_strong
                    })
                    .child(label),
            )
            .child(
                div()
                    .when(strong, |this| this.font_weight(FontWeight::SEMIBOLD))
                    .text_color(if strong {
                        theme.bright_green
                    } else {
                        theme.foreground
                    })
                    .child(amount),
            )
    };
    let rule = || div().h(px(1.)).my(px(2.)).bg(theme.border);
    v_flex()
        .gap_1()
        .p(px(12.))
        .rounded(px(12.))
        .bg(theme.main_bg)
        .child(row("Sub-total".into(), usd(totals.subtotal_usd), false))
        .when(totals.discount_usd > 0.0, |this| {
            this.child(row(
                format!("Less discount ({}%)", totals.discount_percent),
                format!("- {}", usd(totals.discount_usd)),
                false,
            ))
            .child(row("Net".into(), usd(totals.net_usd), false))
        })
        .child(row(
            format!("GCT ({}%)", totals.gct_percent),
            usd(totals.gct_usd),
            false,
        ))
        .child(rule())
        .child(row("Grand total".into(), usd(totals.grand_total_usd), true))
        .child(row(
            format!("Grand total at J${}", totals.exchange_rate_jmd),
            jmd(totals.grand_total_jmd),
            true,
        ))
        .child(rule())
        .child(row(
            "Deposit on order (50%)".into(),
            jmd(totals.deposit_jmd),
            false,
        ))
        .child(row(
            "Balance on completion".into(),
            jmd(totals.balance_jmd),
            false,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_status_offers_a_way_on_and_never_to_itself() {
        for status in QuotationStatus::ALL {
            let actions = status_actions(status);
            assert!(!actions.is_empty());
            assert!(actions.iter().all(|(_, target)| *target != status));
        }
    }
}
