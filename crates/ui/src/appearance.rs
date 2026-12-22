//! Theme, font and text size: what Settings saves under `appearance.*`, and how it is applied.

use std::collections::HashMap;

use gpui::{px, App, Context, Rems, Window};
use gpui_component::{Theme as ComponentTheme, ThemeMode};

use crate::{theme::Theme, RootView};

pub(crate) const THEME: &str = "appearance.theme";
pub(crate) const FONT: &str = "appearance.font_family";
pub(crate) const SIZE: &str = "appearance.font_size";

/// The previous app's size numbers are kept: 13 is normal, within 10 to 24.
const NORMAL_SIZE: f32 = 13.0;
const SMALLEST: f32 = 10.0;
const LARGEST: f32 = 24.0;
/// The previous app's name for "whatever the system uses".
const SYSTEM_FONT: &str = "system-ui";

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Appearance {
    pub light: bool,
    /// `None` for the system font.
    pub font: Option<String>,
    pub size: f32,
}

impl Appearance {
    pub fn from_preferences(preferences: &HashMap<String, String>) -> Self {
        Self {
            light: preferences.get(THEME).is_some_and(|theme| theme == "light"),
            font: preferences
                .get(FONT)
                .filter(|font| !font.is_empty() && *font != SYSTEM_FONT)
                .cloned(),
            size: preferences
                .get(SIZE)
                .and_then(|size| size.parse::<f32>().ok())
                .filter(|size| size.is_finite())
                .unwrap_or(NORMAL_SIZE)
                .clamp(SMALLEST, LARGEST),
        }
    }

    /// The text size as a percentage of normal, such as 115.
    pub fn percent(&self) -> u32 {
        (self.size / NORMAL_SIZE * 100.0).round() as u32
    }

    /// Makes the whole window, component library included, follow these choices.
    pub fn apply(&self, window: &mut Window, cx: &mut App) -> Theme {
        let mode = if self.light {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        // A change of mode keeps the font set before it, so start from the system's again.
        ComponentTheme::global_mut(cx).font_family = ".SystemUIFont".into();
        ComponentTheme::change(mode, Some(window), cx);
        let theme = ComponentTheme::global_mut(cx);
        // Spacing and text are sized in rems, which the window takes from this.
        theme.font_size = px(16.0 * self.size / NORMAL_SIZE);
        if let Some(font) = &self.font {
            theme.font_family = font.clone().into();
        }
        ComponentTheme::sync_base(cx);
        window.refresh();
        if self.light {
            Theme::daylight()
        } else {
            Theme::groknight()
        }
    }
}

/// A text size of `points` at the normal setting, growing with the chosen size.
pub(crate) fn text_size(points: f32) -> Rems {
    Rems(points / 16.0)
}

impl RootView {
    /// Applies a preference at once and saves it; `None` returns it to the default.
    pub(crate) fn set_preference(
        &mut self,
        key: String,
        value: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &value {
            Some(value) => self.preferences.insert(key.clone(), value.clone()),
            None => self.preferences.remove(&key),
        };
        self.apply_preferences(window, cx);
        self.run_db(
            window,
            cx,
            move |conn| vassl_tools_data::save_preference(conn, &key, value.as_deref()),
            |_, result, window, cx| {
                if let Err(err) = result {
                    Self::notify_error(window, "Could not save the setting", &err, cx);
                }
            },
        );
        cx.notify();
    }

    /// Redraws with the current appearance and rebinds the shortcuts.
    pub(crate) fn apply_preferences(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme = Appearance::from_preferences(&self.preferences).apply(window, cx);
        self.apply_shortcuts(window, cx);
    }

    /// Makes the text one step larger (`1.0`) or smaller (`-1.0`).
    pub(crate) fn zoom(&mut self, step: f32, window: &mut Window, cx: &mut Context<Self>) {
        let size =
            (Appearance::from_preferences(&self.preferences).size + step).clamp(SMALLEST, LARGEST);
        self.set_preference(SIZE.into(), Some(format!("{size:.1}")), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_preferences_are_read_and_bounded() {
        let read = |pairs: &[(&str, &str)]| {
            Appearance::from_preferences(
                &pairs
                    .iter()
                    .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
                    .collect(),
            )
        };
        let normal = read(&[]);
        assert!(!normal.light);
        assert_eq!((normal.font.clone(), normal.percent()), (None, 100));
        let chosen = read(&[(THEME, "light"), (FONT, "Menlo"), (SIZE, "99")]);
        assert!(chosen.light);
        assert_eq!(chosen.font.as_deref(), Some("Menlo"));
        assert_eq!(chosen.size, LARGEST);
        assert_eq!(read(&[(FONT, SYSTEM_FONT), (SIZE, "huge")]), normal);
    }
}
