use gpui::{div, prelude::*, px, IntoElement, RenderOnce, SharedString, Styled};

use crate::theme::Theme;

#[derive(IntoElement)]
pub struct MetricCard {
    label: SharedString,
    value: SharedString,
    detail: SharedString,
    theme: Theme,
}

impl MetricCard {
    pub fn new(
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        detail: impl Into<SharedString>,
    ) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            detail: detail.into(),
            theme: Theme::groknight(),
        }
    }

    pub fn theme(mut self, theme: &Theme) -> Self {
        self.theme = *theme;
        self
    }
}

impl RenderOnce for MetricCard {
    fn render(self, _window: &mut gpui::Window, _cx: &mut gpui::App) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .p(px(16.))
            .rounded(px(18.))
            .border_1()
            .border_color(self.theme.border)
            .bg(self.theme.surface)
            .child(
                div()
                    .text_size(crate::text_size(12.))
                    .text_color(self.theme.muted_strong)
                    .child(self.label),
            )
            .child(
                div()
                    .text_size(crate::text_size(28.))
                    .text_color(self.theme.bright_white)
                    .child(self.value),
            )
            .child(
                div()
                    .text_size(crate::text_size(13.))
                    .text_color(self.theme.muted)
                    .child(self.detail),
            )
    }
}
