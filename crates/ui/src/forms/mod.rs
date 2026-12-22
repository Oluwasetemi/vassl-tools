//! Modal forms. Each form owns its inputs and its open/editing/error state; the `impl RootView`
//! block next to it opens, fills and submits it.

mod line_item;
mod price;
mod product;
mod project;
mod quotation;
mod reveal;
mod settings;
mod stock;
mod supplier;
mod user;

pub(crate) use line_item::LineItemForm;
pub(crate) use price::PriceForm;
pub(crate) use product::ProductForm;
pub(crate) use project::ProjectForm;
pub(crate) use quotation::QuotationForm;
use reveal::Reveal;
#[cfg(test)]
pub(crate) use reveal::FOCUSED;
pub(crate) use settings::{role as user_role, SettingsForm};
pub(crate) use stock::{StockDirection, StockForm};
pub(crate) use supplier::SupplierForm;
pub(crate) use user::{grants_summary, UserForm};

use gpui::{
    div, prelude::*, px, relative, AnyElement, App, ClickEvent, Context, Entity, FontWeight, Point,
    ScrollHandle, SharedString, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants},
    h_flex,
    input::InputState,
    scroll::ScrollableElement as _,
    searchable_list::{SearchableListItem, SearchableVec},
    select::SelectState,
    tag::Tag,
    v_flex, Disableable as _,
};

use crate::{theme::Theme, RootView};

/// Whether a form save is waiting on the database.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SaveState {
    #[default]
    Idle,
    Saving,
}

impl SaveState {
    pub fn is_saving(self) -> bool {
        self == Self::Saving
    }
}

/// Open/editing/error state shared by every form.
#[derive(Debug, Default)]
pub(crate) struct FormState {
    pub open: bool,
    /// The record being edited, or `None` when creating one.
    pub editing: Option<i64>,
    pub error: Option<String>,
    /// How far the dialog's fields are scrolled.
    pub scroll: ScrollHandle,
}

impl FormState {
    /// Wraps a control of this form so that tabbing to it scrolls it into view.
    #[track_caller]
    pub fn reveal(&self, control: impl IntoElement) -> Reveal {
        Reveal::new(&self.scroll, control)
    }

    pub fn open_new(&mut self) {
        self.scroll.set_offset(Point::default());
        self.open = true;
        self.editing = None;
        self.error = None;
    }

    pub fn open_edit(&mut self, id: i64) {
        self.scroll.set_offset(Point::default());
        self.open = true;
        self.editing = Some(id);
        self.error = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.editing = None;
        self.error = None;
    }

    pub fn is_editing(&self) -> bool {
        self.editing.is_some()
    }
}

// Input helpers.

pub(crate) fn text_input(
    placeholder: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

pub(crate) fn input_with(
    value: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let value = value.into();
    cx.new(|cx| InputState::new(window, cx).default_value(value))
}

/// The trimmed text of `input`.
pub(crate) fn value(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().trim().to_owned()
}

/// The trimmed text of `input`, or `None` when it is blank.
pub(crate) fn optional(input: &Entity<InputState>, cx: &App) -> Option<String> {
    let text = value(input, cx);
    (!text.is_empty()).then_some(text)
}

pub(crate) fn set(
    input: &Entity<InputState>,
    text: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let text = text.into();
    input.update(cx, |input, cx| input.set_value(text, window, cx));
}

pub(crate) fn clear(inputs: &[&Entity<InputState>], window: &mut Window, cx: &mut App) {
    for input in inputs {
        input.update(cx, |input, cx| input.clean(window, cx));
    }
}

/// Parses `input` as a number, naming `label` in the error.
pub(crate) fn number(input: &Entity<InputState>, label: &str, cx: &App) -> Result<f64, String> {
    value(input, cx)
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
        .ok_or_else(|| format!("{label} must be a number."))
}

/// Formats a quantity without a trailing `.0` for whole numbers.
pub(crate) fn quantity_text(quantity: f64) -> String {
    if quantity.fract() == 0.0 {
        format!("{quantity:.0}")
    } else {
        format!("{quantity:.2}")
    }
}

// Pickers.

/// One option in a [`Picker`].
#[derive(Debug, Clone)]
pub(crate) struct Choice<V> {
    pub value: V,
    pub label: SharedString,
}

impl<V> Choice<V> {
    pub fn new(value: V, label: impl Into<SharedString>) -> Self {
        Self {
            value,
            label: label.into(),
        }
    }
}

impl<V: Clone + PartialEq + 'static> SearchableListItem for Choice<V> {
    type Value = V;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &V {
        &self.value
    }
}

pub(crate) type Picker<V> = Entity<SelectState<SearchableVec<Choice<V>>>>;

pub(crate) fn picker<V: Clone + PartialEq + 'static>(
    choices: Vec<Choice<V>>,
    window: &mut Window,
    cx: &mut App,
) -> Picker<V> {
    cx.new(|cx| SelectState::new(SearchableVec::new(choices), None, window, cx).searchable(true))
}

/// Replaces the options and selects `selected` (or nothing).
pub(crate) fn reset_picker<V: Clone + PartialEq + 'static>(
    picker: &Picker<V>,
    choices: Vec<Choice<V>>,
    selected: Option<&V>,
    window: &mut Window,
    cx: &mut App,
) {
    picker.update(cx, |state, cx| {
        state.set_items(SearchableVec::new(choices), window, cx);
        match selected {
            Some(value) => state.set_selected_value(value, window, cx),
            None => state.set_selected_index(None, window, cx),
        }
    });
}

pub(crate) fn picked<V: Clone + PartialEq + 'static>(picker: &Picker<V>, cx: &App) -> Option<V> {
    picker.read(cx).selected_value().cloned()
}

// Layout.

type ClickFn = dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static;
type ClickHandler = Box<ClickFn>;

/// What a form overlay shows around its fields.
pub(crate) struct FormFrame {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub save_label: &'static str,
    pub width: f32,
}

/// Space around the scrolling form body for a field's focus ring.
const RING_ROOM: f32 = 4.;
/// Space to the right of the fields for the scrollbar, taken from the dialog's padding.
const SCROLLBAR_ROOM: f32 = 16.;

/// A centred modal with a header, the form body, the error and Cancel/Save buttons.
pub(crate) fn form_overlay(
    frame: FormFrame,
    theme: &Theme,
    state: (&FormState, SaveState),
    body: impl IntoElement,
    on_cancel: ClickHandler,
    on_save: ClickHandler,
) -> AnyElement {
    let (form, save) = state;
    let saving = save.is_saving();
    let on_cancel: std::rc::Rc<ClickFn> = on_cancel.into();
    let close = on_cancel.clone();
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x00000099))
        .child(
            v_flex()
                .w(px(frame.width))
                .max_w(relative(0.92))
                .max_h(relative(0.88))
                .gap_4()
                .p(px(20.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.modal_bg)
                .shadow_lg()
                .child(
                    h_flex()
                        .flex_none()
                        .items_start()
                        .gap_3()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap_1()
                                .child(
                                    div()
                                        .text_size(crate::text_size(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(theme.bright_white)
                                        .child(frame.title),
                                )
                                .child(
                                    div()
                                        .text_size(crate::text_size(13.))
                                        .text_color(theme.muted_strong)
                                        .child(frame.subtitle),
                                ),
                        )
                        .child(
                            div().flex_none().child(
                                Button::new(SharedString::from(format!("{}-close", frame.id)))
                                    .ghost()
                                    .label("Close")
                                    .on_click(move |event, window, cx| close(event, window, cx)),
                            ),
                        ),
                )
                .child(
                    // A focused field draws its ring outside its border, and the scroll area
                    // clips at its edge: pad inside it, and pull it out by as much so the
                    // fields stay in line with the title and buttons. The scrollbar gets the
                    // dialog's right padding, so it does not cover the fields.
                    v_flex()
                        .flex_1()
                        .my(px(-RING_ROOM))
                        .ml(px(-RING_ROOM))
                        .mr(px(-SCROLLBAR_ROOM))
                        .overflow_hidden()
                        .child(
                            div()
                                .flex_1()
                                .relative()
                                .overflow_hidden()
                                .child(
                                    // The scroll area stays in normal flow, so a short form's
                                    // content still gives the dialog its height.
                                    div()
                                        .id(SharedString::from(format!("{}-body", frame.id)))
                                        .size_full()
                                        .flex()
                                        .flex_col()
                                        .overflow_y_scroll()
                                        .track_scroll(&form.scroll)
                                        .child(
                                            v_flex()
                                                .flex_none()
                                                .min_h_full()
                                                .p(px(RING_ROOM))
                                                .pr(px(SCROLLBAR_ROOM))
                                                .child(body),
                                        ),
                                )
                                .vertical_scrollbar(&form.scroll),
                        ),
                )
                .when_some(form.error.clone(), |this, error| {
                    this.child(div().flex_none().child(error_tag(error)))
                })
                .child(
                    h_flex()
                        .flex_none()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new(SharedString::from(format!("{}-cancel", frame.id)))
                                .secondary()
                                .label("Cancel")
                                .on_click(move |event, window, cx| on_cancel(event, window, cx)),
                        )
                        .child(
                            Button::new(SharedString::from(format!("{}-save", frame.id)))
                                .debug_selector(|| "form-save".into())
                                .primary()
                                .loading(saving)
                                .disabled(saving)
                                .label(frame.save_label)
                                .on_click(on_save),
                        ),
                ),
        )
        .into_any_element()
}

pub(crate) fn error_tag(message: impl Into<SharedString>) -> impl IntoElement {
    Tag::danger().outline().rounded_full().child(message.into())
}

/// A Cancel handler that closes the form chosen by `form` and re-renders.
pub(crate) fn close_handler(
    cx: &mut Context<RootView>,
    form: fn(&mut RootView) -> &mut FormState,
) -> ClickHandler {
    Box::new(cx.listener(move |this, _, _, cx| {
        form(this).close();
        cx.notify();
    }))
}

/// A Save handler that runs `submit` and re-renders.
pub(crate) fn save_handler(
    cx: &mut Context<RootView>,
    submit: fn(&mut RootView, &mut Window, &mut Context<RootView>),
) -> ClickHandler {
    Box::new(cx.listener(move |this, _, window, cx| {
        submit(this, window, cx);
        cx.notify();
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn form_state_tracks_create_and_edit() {
        let mut form = FormState::default();
        form.open_edit(4);
        assert!(form.open && form.is_editing());
        form.error = Some("bad".into());
        form.open_new();
        assert!(form.open && !form.is_editing() && form.error.is_none());
        form.close();
        assert!(!form.open);
    }

    #[test]
    fn quantity_text_drops_trailing_zeroes_for_whole_numbers() {
        assert_eq!(quantity_text(3.0), "3");
        assert_eq!(quantity_text(2.5), "2.50");
    }
}
