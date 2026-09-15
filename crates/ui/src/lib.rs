mod app;
mod components;
mod theme;

pub use app::{ActivityTone, AppState, Section};
pub use components::{Button, ButtonVariant, MetricCard, StatusPill, BUTTON_VARIANTS};
pub use theme::Theme;

use gpui::{div, prelude::*, px, Context, FontWeight, SharedString, Window};

pub struct RootView {
    state: AppState,
    theme: Theme,
}

impl RootView {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            state: AppState::new(),
            theme: Theme::groknight(),
        }
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let selected = self.state.selected_section;

        div()
            .flex()
            .size_full()
            .bg(theme.window_fill())
            .text_color(theme.foreground)
            .child(
                div()
                    .flex()
                    .size_full()
                    .m(px(12.))
                    .rounded(px(24.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.main_bg)
                    .child(sidebar(theme, selected, cx))
                    .child(main_content(theme, &self.state, cx)),
            )
    }
}

fn sidebar(theme: Theme, selected: Section, cx: &mut Context<RootView>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .justify_between()
        .w(px(260.))
        .p(px(18.))
        .border_r_1()
        .border_color(theme.border)
        .bg(theme.sidebar_bg)
        .child(
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(22.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.bright_white)
                                .child("VASSL Tools"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(theme.muted_strong)
                                .child("Fresh GPUI desktop starter"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(Section::ALL.into_iter().map(|section| {
                            let is_selected = section == selected;
                            let bg = if is_selected {
                                theme.selected
                            } else {
                                gpui::transparent_black()
                            };
                            let fg = if is_selected {
                                theme.bright_white
                            } else {
                                theme.muted_strong
                            };
                            div()
                                .id(format!("nav-{}", section.label()).to_lowercase())
                                .px(px(12.))
                                .py(px(10.))
                                .rounded(px(12.))
                                .bg(bg)
                                .text_size(px(14.))
                                .text_color(fg)
                                .hover(move |style| {
                                    style.bg(theme.hover).text_color(theme.bright_white)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.state.select(section);
                                    cx.notify();
                                }))
                                .child(section.label())
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(StatusPill::new("Local-first preview").theme(theme))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(theme.muted)
                        .child("A clean foundation for rebuilding the VASSL workflows."),
                ),
        )
}

fn main_content(theme: Theme, state: &AppState, cx: &mut Context<RootView>) -> impl IntoElement {
    let section = state.selected_section;
    let title: SharedString = section.label().into();
    let subtitle: SharedString = section.description().into();

    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap_4()
        .p(px(28.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(34.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(theme.bright_white)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(15.))
                                .text_color(theme.muted_strong)
                                .child(subtitle),
                        ),
                )
                .child(
                    Button::new("primary-action", "Start workflow")
                        .variant(ButtonVariant::Info)
                        .theme(theme)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.state.record_launch();
                            cx.notify();
                        })),
                ),
        )
        .child(div().grid().grid_cols(4).gap_3().children(
            state.metrics().into_iter().map(|metric| {
                MetricCard::new(metric.label, metric.value, metric.detail).theme(theme)
            }),
        ))
        .child(
            div()
                .flex()
                .gap_4()
                .child(workbench_panel(theme, section))
                .child(activity_panel(theme, state)),
        )
}

fn workbench_panel(theme: Theme, section: Section) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap_4()
        .p(px(20.))
        .rounded(px(20.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface_raised)
        .child(
            div()
                .text_size(px(13.))
                .text_color(theme.cyan)
                .child("Architecture preview"),
        )
        .child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.bright_white)
                .child("Composable modules, focused state, clean desktop shell"),
        )
        .child(
            div()
                .text_size(px(14.))
                .text_color(theme.muted_strong)
                .child(section.description()),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(check_item(
                    theme,
                    "Desktop crate owns app lifecycle, menus, and window options.",
                ))
                .child(check_item(
                    theme,
                    "UI crate owns views, theme tokens, and reusable components.",
                ))
                .child(check_item(
                    theme,
                    "Domain/data crates can be added without coupling them to rendering.",
                )),
        )
}

fn activity_panel(theme: Theme, state: &AppState) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .w(px(340.))
        .gap_3()
        .p(px(20.))
        .rounded(px(20.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.surface)
        .child(
            div()
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .text_color(theme.bright_white)
                .child("Next build slices"),
        )
        .children(state.activities().into_iter().map(|activity| {
            let color = match activity.tone {
                ActivityTone::Good => theme.bright_green,
                ActivityTone::Warning => theme.bright_yellow,
                ActivityTone::Info => theme.bright_blue,
            };

            div()
                .flex()
                .flex_col()
                .gap_1()
                .p(px(12.))
                .rounded(px(14.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.main_bg)
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(color)
                        .child(activity.title),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(theme.muted_strong)
                        .child(activity.body),
                )
        }))
}

fn check_item(theme: Theme, label: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(14.))
        .text_color(theme.muted_strong)
        .child(div().size(px(7.)).rounded(px(999.)).bg(theme.bright_green))
        .child(label)
}
