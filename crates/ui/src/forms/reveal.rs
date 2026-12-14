//! Keeps the field with keyboard focus on screen in a form that scrolls.

use std::panic::Location;

use gpui::{
    point, px, AnyElement, App, Bounds, Element, ElementId, FocusHandle, GlobalElementId,
    InspectorElementId, IntoElement, LayoutId, Pixels, ScrollHandle, Window,
};

/// Space kept above a revealed control, so that its label shows too.
const LABEL_ROOM: Pixels = px(28.);
/// Space kept below it, for the focus ring.
const RING_ROOM: Pixels = px(4.);

/// Wraps a control of a scrolling form, without changing its layout. When keyboard focus
/// moves into the control, the form scrolls until the control is in view.
pub(crate) struct Reveal {
    id: ElementId,
    scroll: ScrollHandle,
    child: AnyElement,
}

impl Reveal {
    /// The call site identifies the control; give [`Self::id`] to controls made in a loop.
    #[track_caller]
    pub fn new(scroll: &ScrollHandle, child: impl IntoElement) -> Self {
        Self {
            id: ElementId::CodeLocation(*Location::caller()),
            scroll: scroll.clone(),
            child: child.into_any_element(),
        }
    }

    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        self.id = id.into();
        self
    }
}

impl IntoElement for Reveal {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl Element for Reveal {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(id) = id else {
            self.child.prepaint(window, cx);
            return;
        };
        let newly_focused = window.with_element_state(
            id,
            |state: Option<(FocusHandle, bool)>, window: &mut Window| {
                // A handle of our own, never focused itself, which tells whether the focused
                // element is inside this one.
                let (handle, was_focused) = state.unwrap_or_else(|| (cx.focus_handle(), false));
                window.set_focus_handle(&handle, cx);
                let focused = handle.contains_focused(window, cx);
                #[cfg(test)]
                if focused {
                    FOCUSED.set(Some(bounds));
                }
                (focused && !was_focused, (handle, focused))
            },
        );
        // A click lands on something already in view; scrolling under the pointer would
        // move the text being selected.
        if newly_focused && window.last_input_was_keyboard() {
            scroll_to(&self.scroll, bounds, window, cx);
        }
        self.child.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

/// Scrolls vertically until `bounds` is in view, preferring its top when it cannot all fit.
fn scroll_to(scroll: &ScrollHandle, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let view = scroll.bounds();
    let above = view.top() - (bounds.top() - LABEL_ROOM);
    let below = bounds.bottom() + RING_ROOM - view.bottom();
    let shift = if above > px(0.) {
        above
    } else if below > px(0.) {
        -below.min(-above)
    } else {
        return;
    };
    let offset = scroll.offset();
    scroll.set_offset(point(offset.x, (offset.y + shift).min(px(0.))));
    // This frame is already laid out at the old offset.
    window.defer(cx, |window, _| window.refresh());
}

#[cfg(test)]
thread_local! {
    /// Where the control holding focus was last drawn.
    pub(crate) static FOCUSED: std::cell::Cell<Option<Bounds<Pixels>>> =
        const { std::cell::Cell::new(None) };
}
