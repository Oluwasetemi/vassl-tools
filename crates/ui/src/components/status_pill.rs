use gpui::{div, prelude::*, px, IntoElement, RenderOnce, SharedString, Styled};

use crate::theme::Theme;

#[derive(IntoElement)]
pub struct StatusPill {
    label: SharedString,
    theme: Theme,
}

impl StatusPill {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            theme: Theme::groknight(),
        }
    }

    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }
}

impl RenderOnce for StatusPill {
    fn render(self, _window: &mut gpui::Window, _cx: &mut gpui::App) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(999.))
            .border_1()
            .border_color(self.theme.border)
            .bg(self.theme.surface)
            .text_size(px(12.))
            .text_color(self.theme.cyan)
            .child(self.label)
    }
}
