//! Changing keyboard shortcuts: which keys each command has, recording new ones, and binding
//! them. Overrides are saved under `keymap.*`, with the previous app's command names.

use std::collections::HashMap;

use gpui::{Context, KeyBinding, Keystroke, NoAction, Subscription, Window};
use gpui_component::{notification::Notification, WindowExt as _};

use crate::{
    actions::{self, RefreshMenus, SHORTCUTS},
    RootView,
};

/// Keys that edit text, quit, hide or minimise, which a command must not take over.
const RESERVED: [&str; 11] = [
    "secondary-a",
    "secondary-c",
    "secondary-v",
    "secondary-x",
    "secondary-z",
    "secondary-shift-z",
    "secondary-y",
    "secondary-q",
    "secondary-h",
    "secondary-alt-h",
    "secondary-m",
];

/// The shortcut waiting for its new keys.
pub(crate) struct Recording {
    pub index: usize,
    _keys: Subscription,
}

fn setting(index: usize) -> String {
    format!("keymap.{}", SHORTCUTS[index].id)
}

/// The keys of every shortcut, in [`SHORTCUTS`] order, with saved overrides applied.
pub(crate) fn effective(preferences: &HashMap<String, String>) -> Vec<String> {
    SHORTCUTS
        .iter()
        .enumerate()
        .map(|(index, shortcut)| {
            preferences
                .get(&setting(index))
                .filter(|keys| shortcut.can_change() && Keystroke::parse(keys).is_ok())
                .cloned()
                .unwrap_or_else(|| shortcut.keys.to_owned())
        })
        .collect()
}

/// The pressed keys in `KeyBinding` syntax, or `None` without Cmd or Ctrl.
fn binding_text(stroke: &Keystroke) -> Option<String> {
    let modifiers = stroke.modifiers;
    if !modifiers.secondary() {
        return None;
    }
    let mut text = String::from("secondary-");
    if cfg!(target_os = "macos") && modifiers.control {
        text.push_str("ctrl-");
    }
    if modifiers.alt {
        text.push_str("alt-");
    }
    if modifiers.shift {
        text.push_str("shift-");
    }
    text.push_str(&stroke.key);
    Some(text)
}

/// Why `keys` cannot be given to the shortcut at `index`.
fn refusal(index: usize, keys: &str, current: &[String]) -> Option<String> {
    if RESERVED.contains(&keys) {
        return Some("Those keys are used for editing text, the window or quitting.".into());
    }
    let taken = current
        .iter()
        .enumerate()
        .find(|(other, held)| *other != index && held.as_str() == keys)?;
    Some(format!(
        "Those keys already belong to \"{}\".",
        SHORTCUTS[taken.0].label
    ))
}

impl RootView {
    /// Binds the current shortcuts, releasing the keys bound before.
    pub(crate) fn apply_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = effective(&self.preferences);
        if keys == self.bound_shortcuts {
            return;
        }
        let released: Vec<_> = self
            .bound_shortcuts
            .iter()
            .filter(|held| !keys.contains(held))
            .map(|held| KeyBinding::new(held, NoAction, None))
            .collect();
        cx.bind_keys(released);
        cx.bind_keys(actions::key_bindings(&keys));
        self.bound_shortcuts = keys;
        // Menus show the keys they had when they were built.
        window.dispatch_action(Box::new(RefreshMenus), cx);
        // Runs after the menus have been rebuilt.
        if let Some(menu_bar) = self.menu_bar.clone() {
            cx.defer(move |cx| menu_bar.update(cx, |menu_bar, cx| menu_bar.reload(cx)));
        }
    }

    /// Waits for the next key press and gives it to the shortcut at `index`. Escape cancels.
    pub(crate) fn record_shortcut(&mut self, index: usize, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let keys = cx.intercept_keystrokes(move |event, window, cx| {
            cx.stop_propagation();
            let stroke = event.keystroke.clone();
            view.update(cx, |this, cx| this.finish_recording(&stroke, window, cx))
                .ok();
        });
        self.recording = Some(Recording { index, _keys: keys });
        cx.notify();
    }

    fn finish_recording(
        &mut self,
        stroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.recording.as_ref().map(|recording| recording.index) else {
            return;
        };
        if stroke.key == "escape" && !stroke.modifiers.modified() {
            self.recording = None;
            cx.notify();
            return;
        }
        // Keep waiting through plain keys, so a stray letter does not end the recording.
        let Some(keys) = binding_text(stroke) else {
            return;
        };
        self.recording = None;
        if let Some(reason) = refusal(index, &keys, &effective(&self.preferences)) {
            window.push_notification(Notification::warning(reason), cx);
            cx.notify();
            return;
        }
        let value = (keys != SHORTCUTS[index].keys).then_some(keys);
        self.set_preference(setting(index), value, window, cx);
    }

    /// Puts every shortcut back to its default.
    pub(crate) fn reset_all_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = None;
        for index in 0..SHORTCUTS.len() {
            if self.preferences.contains_key(&setting(index)) {
                self.set_preference(setting(index), None, window, cx);
            }
        }
    }

    pub(crate) fn reset_shortcut(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let default = SHORTCUTS[index].keys;
        if let Some(reason) = refusal(index, default, &effective(&self.preferences)) {
            window.push_notification(Notification::warning(reason), cx);
            return;
        }
        self.set_preference(setting(index), None, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_apply_only_to_changeable_shortcuts() {
        let escape = SHORTCUTS
            .iter()
            .position(|shortcut| shortcut.keys == "escape")
            .unwrap();
        let preferences = HashMap::from([
            (setting(0), "secondary-j".to_owned()),
            (setting(escape), "secondary-e".to_owned()),
        ]);
        let keys = effective(&preferences);
        assert_eq!(keys[0], "secondary-j");
        assert_eq!(keys[escape], "escape");
        assert_eq!(keys.len(), SHORTCUTS.len());
    }

    #[test]
    fn taken_and_editing_keys_are_refused() {
        let current = effective(&HashMap::new());
        assert!(refusal(0, "secondary-c", &current).is_some());
        assert!(refusal(0, &current[1], &current).is_some());
        assert_eq!(refusal(0, &current[0], &current), None);
        assert_eq!(refusal(0, "secondary-j", &current), None);
    }

    #[test]
    fn a_recorded_key_needs_cmd_or_ctrl() {
        assert_eq!(binding_text(&Keystroke::parse("j").unwrap()), None);
        let stroke = Keystroke::parse("secondary-shift-j").unwrap();
        assert_eq!(binding_text(&stroke).as_deref(), Some("secondary-shift-j"));
    }
}
