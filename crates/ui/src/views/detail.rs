//! The panel beside each table that shows the selected record and its actions.

use gpui::{div, prelude::*, px, AnyElement, Context, FontWeight};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex, v_flex, IconName, Sizable as _,
};
use vassl_tools_core::{AcquisitionType, Permission, PriceEntry, Product, Project, Supplier};

use super::{
    confirm_delete, delete_button, detail_line, empty_state, money, optional_text,
    project_status_tag, quotation, quotation_status_tag, stock_level_tag, ViewCtx,
};
use crate::{
    app::Section,
    forms::{quantity_text, StockDirection},
    theme::Theme,
    workspace::DeleteTarget,
    RootView,
};

pub(super) fn panel(v: &ViewCtx<'_>, section: Section, cx: &mut Context<RootView>) -> AnyElement {
    let body = match section {
        Section::Inventory => match v.selection.product.and_then(|id| v.data.product(id)) {
            Some(product) => product_detail(v, product, cx),
            None => nothing_selected(IconName::FolderOpen, "Select a product"),
        },
        Section::Pricebook => match v
            .selection
            .price_entry
            .and_then(|id| v.data.price_entries.get(id))
        {
            Some(entry) => price_detail(v, entry, cx),
            None => nothing_selected(IconName::BookOpen, "Select a price"),
        },
        Section::Quotations => match v.selection.quotation.and_then(|id| v.data.quotation(id)) {
            Some(selected) => quotation::detail(v, selected, cx),
            None => nothing_selected(IconName::FileText, "Select a quotation"),
        },
        Section::Projects => match v.selection.project.and_then(|id| v.data.project(id)) {
            Some(project) => project_detail(v, project, cx),
            None => nothing_selected(IconName::Folder, "Select a project"),
        },
        Section::Suppliers => match v.selection.supplier.and_then(|id| v.data.supplier(id)) {
            Some(supplier) => supplier_detail(v, supplier, cx),
            None => nothing_selected(IconName::Building2, "Select a supplier"),
        },
        Section::AuditLog => match v.selection.audit.and_then(|id| v.data.audit.get(id)) {
            Some(entry) => super::audit::detail(v, entry),
            None => nothing_selected(IconName::GalleryVerticalEnd, "Select a change"),
        },
        Section::Home | Section::Settings => div().into_any_element(),
    };
    v_flex()
        .gap_3()
        .p(px(20.))
        .rounded(px(20.))
        .border_1()
        .border_color(v.theme.border)
        .bg(v.theme.surface)
        .child(body)
        .into_any_element()
}

fn nothing_selected(icon: IconName, title: &'static str) -> AnyElement {
    empty_state(icon, title, "Open a row in the table to see it here.").into_any_element()
}

pub(super) fn heading(theme: &Theme, title: String, subtitle: String) -> impl IntoElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_size(crate::text_size(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.bright_white)
                .child(title),
        )
        .child(
            div()
                .text_size(crate::text_size(13.))
                .text_color(theme.muted_strong)
                .child(subtitle),
        )
}

pub(super) fn section_title(theme: &Theme, title: &'static str) -> impl IntoElement {
    div()
        .pt(px(6.))
        .text_size(crate::text_size(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.muted)
        .child(title)
}

/// Two detail lines side by side.
fn pair(left: impl IntoElement, right: impl IntoElement) -> impl IntoElement {
    div().grid().grid_cols(2).gap_3().child(left).child(right)
}

fn edit_button(
    id: &'static str,
    overlay_open: bool,
    on_click: impl Fn(&mut RootView, &mut gpui::Window, &mut Context<RootView>) + 'static,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    Button::new(id)
        .primary()
        .small()
        .tab_stop(!overlay_open)
        .label("Edit")
        .on_click(cx.listener(move |this, _, window, cx| {
            on_click(this, window, cx);
            cx.notify();
        }))
}

fn product_detail(v: &ViewCtx<'_>, product: &Product, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let on_hand = v.data.on_hand(product.id);
    let level = v.data.stock_level(product);
    let supplier = product
        .preferred_supplier_id
        .and_then(|id| v.data.supplier(id))
        .map(|supplier| supplier.name.clone());
    let price = if v.user.can(Permission::Pricebook) {
        v.data
            .current_price(product.id)
            .map(|entry| money(&entry.currency, entry.selling_price_usd))
    } else {
        Some("Restricted".to_owned())
    };
    let id = product.id;
    v_flex()
        .gap_3()
        .child(heading(
            theme,
            product.name.clone(),
            product
                .description
                .clone()
                .unwrap_or_else(|| product.sku.clone()),
        ))
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(
                    div()
                        .text_size(crate::text_size(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.bright_white)
                        .child(format!("{} {}", quantity_text(on_hand), product.unit)),
                )
                .child(div().text_color(theme.muted).child("on hand"))
                .child(div().flex_1())
                .child(stock_level_tag(level)),
        )
        .child(pair(
            detail_line(
                theme,
                "Minimum",
                &format!(
                    "{} {}{}",
                    quantity_text(v.data.minimum_stock(product)),
                    product.unit,
                    if product.min_stock_level <= 0.0 && v.data.low_stock_threshold > 0.0 {
                        " (default)"
                    } else {
                        ""
                    }
                ),
            ),
            detail_line(
                theme,
                "Current price",
                price.as_deref().unwrap_or("Not priced"),
            ),
        ))
        .child(pair(
            detail_line(theme, "SKU", &product.sku),
            detail_line(theme, "Category", optional_text(product.category.as_ref())),
        ))
        .child(pair(
            detail_line(theme, "Model", optional_text(product.model_number.as_ref())),
            detail_line(theme, "Part", optional_text(product.part_number.as_ref())),
        ))
        .child(pair(
            detail_line(
                theme,
                "Preferred supplier",
                optional_text(supplier.as_ref()),
            ),
            detail_line(theme, "Duty", &format!("{}%", product.duty_percent)),
        ))
        .when(product.end_of_life, |this| {
            this.child(detail_line(
                theme,
                "End of life; replace with",
                optional_text(product.replacement.as_ref()),
            ))
        })
        .children(price_history(
            v,
            id,
            v.data.current_price(id).map(|entry| entry.id),
        ))
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("product-receive")
                        .secondary()
                        .small()
                        .tab_stop(!v.overlay_open)
                        .label("Receive")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_stock_form(StockDirection::Receive, window, cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("product-withdraw")
                        .secondary()
                        .small()
                        .tab_stop(!v.overlay_open)
                        .label("Withdraw")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_stock_form(StockDirection::Withdraw, window, cx);
                            cx.notify();
                        })),
                )
                .child(div().flex_1())
                .child(edit_button(
                    "product-edit",
                    v.overlay_open,
                    move |this, window, cx| this.open_product_edit_form(id, window, cx),
                    cx,
                ))
                .children(delete_button(v, DeleteTarget::Product, cx)),
        )
        .when(v.pending_delete == Some(DeleteTarget::Product), |this| {
            this.child(confirm_delete(
                theme,
                v.overlay_open,
                "Delete this product with its price and stock history? Quotation lines keep \
                 their text.",
                Box::new(cx.listener(|this, _, window, cx| {
                    this.delete_selected_product(window, cx);
                })),
                cx,
            ))
        })
        .child(section_title(theme, "Stock movements"))
        .child(stock_history(v))
        .into_any_element()
}

fn stock_history(v: &ViewCtx<'_>) -> AnyElement {
    let theme = v.theme;
    let history = &v.data.stock_history;
    if let Some(error) = &history.error {
        return div()
            .text_color(theme.bright_red)
            .child(error.clone())
            .into_any_element();
    }
    if history.items.is_empty() {
        return div()
            .text_size(crate::text_size(12.))
            .text_color(theme.muted)
            .child(if history.loading {
                "Loading…"
            } else {
                "No movements yet."
            })
            .into_any_element();
    }
    v_flex()
        .gap_1()
        .children(history.items.iter().take(12).map(|entry| {
            let kind = match entry.acquisition_type {
                AcquisitionType::Restock => "Received",
                AcquisitionType::Project => "Project",
                AcquisitionType::Adjustment => "Adjusted",
            };
            let date = entry.acquired_at.get(..10).unwrap_or(&entry.acquired_at);
            let note = entry
                .notes
                .clone()
                .or_else(|| entry.invoice_ref.clone())
                .or_else(|| entry.supplier.clone())
                .unwrap_or_default();
            let color = if entry.quantity < 0.0 {
                theme.bright_red
            } else {
                theme.bright_green
            };
            h_flex()
                .gap_2()
                .text_size(crate::text_size(12.))
                .child(
                    div()
                        .w(px(76.))
                        .text_color(theme.muted)
                        .child(date.to_owned()),
                )
                .child(div().w(px(64.)).text_color(theme.muted_strong).child(kind))
                .child(
                    div()
                        .w(px(48.))
                        .text_color(color)
                        .child(format!("{:+}", entry.quantity)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.muted_strong)
                        .child(note),
                )
        }))
        .into_any_element()
}

/// Every price recorded for a product, newest first. `shown` is marked.
fn price_history(v: &ViewCtx<'_>, product_id: i64, shown: Option<i64>) -> Option<AnyElement> {
    if !v.user.can(Permission::Pricebook) {
        return None;
    }
    let mut entries: Vec<_> = v
        .data
        .price_entries
        .items
        .iter()
        .filter(|entry| entry.product_id == product_id)
        .collect();
    if entries.is_empty() {
        return None;
    }
    entries.sort_by(|a, b| (&b.effective_date, b.id).cmp(&(&a.effective_date, a.id)));
    Some(
        v_flex()
            .gap_2()
            .child(section_title(v.theme, "Price history"))
            .children(entries.into_iter().map(|entry| {
                h_flex()
                    .justify_between()
                    .gap_3()
                    .text_size(crate::text_size(12.))
                    .text_color(if shown == Some(entry.id) {
                        v.theme.bright_white
                    } else {
                        v.theme.muted_strong
                    })
                    .child(entry.effective_date.clone())
                    .child(format!("qty {}", quantity_text(entry.quantity)))
                    .child(format!(
                        "cost {}",
                        money(&entry.currency, entry.cost_price_usd)
                    ))
                    .child(money(&entry.currency, entry.selling_price_usd))
            }))
            .into_any_element(),
    )
}

fn price_detail(v: &ViewCtx<'_>, entry: &PriceEntry, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let product = v
        .data
        .product(entry.product_id)
        .map_or_else(|| "Unknown product".to_owned(), |p| p.name.clone());
    let id = entry.id;
    v_flex()
        .gap_3()
        .child(heading(
            theme,
            product,
            format!("Effective from {}", entry.effective_date),
        ))
        .child(
            div()
                .text_size(crate::text_size(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.bright_white)
                .child(money(&entry.currency, entry.selling_price_usd)),
        )
        .child(pair(
            detail_line(theme, "Cost", &money(&entry.currency, entry.cost_price_usd)),
            detail_line(theme, "Duty", &money(&entry.currency, entry.duty_cost_usd)),
        ))
        .child(pair(
            detail_line(theme, "Markup", &format!("{}%", entry.markup_percent)),
            detail_line(theme, "Quantity", &quantity_text(entry.quantity)),
        ))
        .when_some(entry.notes.as_ref(), |this, notes| {
            this.child(detail_line(theme, "Notes", notes))
        })
        .children(price_history(v, entry.product_id, Some(id)))
        .child(
            h_flex()
                .gap_2()
                .child(div().flex_1())
                .when(v.user.can(Permission::PriceEdit), |this| {
                    this.child(edit_button(
                        "price-edit",
                        v.overlay_open,
                        move |this, window, cx| this.open_price_edit_form(id, window, cx),
                        cx,
                    ))
                })
                .children(delete_button(v, DeleteTarget::PriceEntry, cx)),
        )
        .when(v.pending_delete == Some(DeleteTarget::PriceEntry), |this| {
            this.child(confirm_delete(
                theme,
                v.overlay_open,
                "Delete this price?",
                Box::new(cx.listener(|this, _, window, cx| {
                    this.delete_selected_price_entry(window, cx);
                })),
                cx,
            ))
        })
        .into_any_element()
}

fn project_detail(v: &ViewCtx<'_>, project: &Project, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let id = project.id;
    let quotations = v
        .data
        .quotations
        .items
        .iter()
        .filter(|quotation| quotation.project_id == id)
        .collect::<Vec<_>>();
    v_flex()
        .gap_3()
        .child(
            h_flex()
                .items_start()
                .child(div().flex_1().child(heading(
                    theme,
                    project.name.clone(),
                    project.client_name.clone(),
                )))
                .child(project_status_tag(project.status)),
        )
        .when_some(project.description.as_ref(), |this, description| {
            this.child(
                div()
                    .text_size(crate::text_size(13.))
                    .text_color(theme.foreground)
                    .child(description.clone()),
            )
        })
        .child(pair(
            detail_line(
                theme,
                "Attention",
                optional_text(project.client_attn.as_ref()),
            ),
            detail_line(
                theme,
                "Telephone",
                optional_text(project.client_tel.as_ref()),
            ),
        ))
        .child(detail_line(
            theme,
            "Address",
            optional_text(project.client_address.as_ref()),
        ))
        .child(pair(
            detail_line(
                theme,
                "Client contact",
                optional_text(project.client_contact.as_ref()),
            ),
            detail_line(
                theme,
                "VASSL contact",
                optional_text(project.vassl_contact.as_ref()),
            ),
        ))
        .child(detail_line(
            theme,
            "Technicians",
            optional_text(project.technicians.as_ref()),
        ))
        .child(pair(
            detail_line(
                theme,
                "Started",
                optional_text(project.date_started.as_ref()),
            ),
            detail_line(
                theme,
                "Completed",
                optional_text(project.date_completed.as_ref()),
            ),
        ))
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("project-new-quotation")
                        .secondary()
                        .small()
                        .tab_stop(!v.overlay_open)
                        .icon(IconName::Plus)
                        .label("Quotation")
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_quotation_form(Some(id), window, cx);
                            cx.notify();
                        })),
                )
                .child(div().flex_1())
                .child(edit_button(
                    "project-edit",
                    v.overlay_open,
                    move |this, window, cx| this.open_project_edit_form(id, window, cx),
                    cx,
                ))
                .children(delete_button(v, DeleteTarget::Project, cx)),
        )
        .when(v.pending_delete == Some(DeleteTarget::Project), |this| {
            this.child(confirm_delete(
                theme,
                v.overlay_open,
                "Delete this project and all of its quotations? Stock already used stays used.",
                Box::new(cx.listener(|this, _, window, cx| {
                    this.delete_selected_project(window, cx);
                })),
                cx,
            ))
        })
        .child(section_title(theme, "Quotations"))
        .when(quotations.is_empty(), |this| {
            this.child(
                div()
                    .text_size(crate::text_size(12.))
                    .text_color(theme.muted)
                    .child("No quotations for this project yet."),
            )
        })
        .children(quotations.into_iter().map(|quotation| {
            let quotation_id = quotation.id;
            h_flex()
                .id(gpui::SharedString::from(format!(
                    "project-quote-{quotation_id}"
                )))
                .gap_2()
                .items_center()
                .p(px(8.))
                .rounded(px(10.))
                .cursor_pointer()
                .hover(|style| style.bg(theme.hover))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.state.select(Section::Quotations);
                    this.select_quotation(quotation_id, window, cx);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex_1()
                        .text_color(theme.bright_white)
                        .child(quotation.reference_number.clone()),
                )
                .child(quotation_status_tag(quotation.status))
        }))
        .into_any_element()
}

fn supplier_detail(v: &ViewCtx<'_>, supplier: &Supplier, cx: &mut Context<RootView>) -> AnyElement {
    let theme = v.theme;
    let id = supplier.id;
    let can_inventory = v.user.can(Permission::Inventory);
    let products = if can_inventory {
        v.data
            .products
            .items
            .iter()
            .filter(|product| product.preferred_supplier_id == Some(id))
            .map(|product| product.name.clone())
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    v_flex()
        .gap_3()
        .child(heading(
            theme,
            supplier.name.clone(),
            supplier.notes.clone().unwrap_or_else(|| "No notes".into()),
        ))
        .child(detail_line(
            theme,
            "Contact",
            optional_text(supplier.contact_person.as_ref()),
        ))
        .child(pair(
            detail_line(theme, "Email", optional_text(supplier.email.as_ref())),
            detail_line(theme, "Phone", optional_text(supplier.phone.as_ref())),
        ))
        .child(detail_line(
            theme,
            "Address",
            optional_text(supplier.address.as_ref()),
        ))
        .child(
            h_flex()
                .gap_2()
                .child(div().flex_1())
                .child(edit_button(
                    "supplier-edit",
                    v.overlay_open,
                    move |this, window, cx| this.open_supplier_edit_form(id, window, cx),
                    cx,
                ))
                .children(delete_button(v, DeleteTarget::Supplier, cx)),
        )
        .when(v.pending_delete == Some(DeleteTarget::Supplier), |this| {
            this.child(confirm_delete(
                theme,
                v.overlay_open,
                "Delete this supplier? Products that use it keep working without one.",
                Box::new(cx.listener(|this, _, window, cx| {
                    this.delete_selected_supplier(window, cx);
                })),
                cx,
            ))
        })
        .when(can_inventory, |this| {
            this.child(section_title(theme, "Preferred supplier for"))
                .child(
                    div()
                        .text_size(crate::text_size(12.))
                        .text_color(theme.muted_strong)
                        .child(if products.is_empty() {
                            "No products yet.".to_owned()
                        } else {
                            products.join(", ")
                        }),
                )
        })
        .into_any_element()
}
