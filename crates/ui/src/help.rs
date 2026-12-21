//! The documents built into the app, so they read without a connection: the user guide and the
//! release notes.

use gpui::{div, prelude::*, AnyElement};
use gpui_component::text::markdown;

use crate::theme::Theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Document {
    UserGuide,
    Changelog,
}

impl Document {
    pub fn source(self) -> &'static str {
        match self {
            Self::UserGuide => include_str!("../../../docs/user-guide.md"),
            Self::Changelog => include_str!("../../../CHANGELOG.md"),
        }
    }
}

pub(crate) fn render(theme: &Theme, document: Document) -> AnyElement {
    div()
        .w_full()
        .text_size(crate::text_size(14.))
        .text_color(theme.foreground)
        .child(markdown(document.source()).selectable(true))
        .into_any_element()
}
