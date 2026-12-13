//! Sign-in, first-run administrator setup and password change.

use gpui::{div, prelude::*, px, Context, Entity, FontWeight, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    form::{field, v_form},
    h_flex,
    input::{Input, InputEvent, InputState},
    tag::Tag,
    v_flex, Disableable as _,
};
use vassl_tools_data::{ImportReport, LegacyImport};

use crate::{theme::Theme, RootView};

/// Which credential form is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthMode {
    /// Waiting to learn whether any user exists.
    Checking,
    /// Empty database: create the first administrator.
    Setup,
    SignIn,
    /// `forced` when an administrator reset the password and it must change before continuing.
    ChangePassword {
        forced: bool,
    },
}

/// A validated request, ready to send to the database worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AuthRequest {
    CreateAdmin { username: String, password: String },
    SignIn { username: String, password: String },
    ChangePassword { current: String, new: String },
}

/// Raw field values as typed.
pub(crate) struct AuthFields<'a> {
    pub username: &'a str,
    pub password: &'a str,
    pub new_password: &'a str,
    pub confirm: &'a str,
}

/// Checks the fields the current mode needs. Errors are shown under the form as written.
pub(crate) fn validate(mode: AuthMode, fields: &AuthFields<'_>) -> Result<AuthRequest, String> {
    let username = fields.username.trim();
    match mode {
        AuthMode::Checking => Err("Still opening the database…".into()),
        AuthMode::Setup => {
            if username.chars().count() < 3 {
                return Err("Choose a username of at least 3 characters.".into());
            }
            if fields.password.chars().count() < 6 {
                return Err("Choose a password of at least 6 characters.".into());
            }
            if fields.password != fields.confirm {
                return Err("The passwords do not match.".into());
            }
            Ok(AuthRequest::CreateAdmin {
                username: username.to_owned(),
                password: fields.password.to_owned(),
            })
        }
        AuthMode::SignIn => {
            if username.is_empty() || fields.password.is_empty() {
                return Err("Enter your username and password.".into());
            }
            Ok(AuthRequest::SignIn {
                username: username.to_owned(),
                password: fields.password.to_owned(),
            })
        }
        AuthMode::ChangePassword { .. } => {
            if fields.password.is_empty() {
                return Err("Enter your current password.".into());
            }
            if fields.new_password.chars().count() < 6 {
                return Err("The new password must be at least 6 characters.".into());
            }
            if fields.new_password != fields.confirm {
                return Err("The new passwords do not match.".into());
            }
            Ok(AuthRequest::ChangePassword {
                current: fields.password.to_owned(),
                new: fields.new_password.to_owned(),
            })
        }
    }
}

pub(crate) struct AuthForm {
    pub mode: AuthMode,
    pub username: Entity<InputState>,
    pub password: Entity<InputState>,
    pub new_password: Entity<InputState>,
    pub confirm: Entity<InputState>,
    pub error: Option<String>,
    pub busy: bool,
    _subscriptions: Vec<Subscription>,
}

impl AuthForm {
    pub fn new(window: &mut Window, cx: &mut Context<RootView>) -> Self {
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("Username"));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Password")
                .masked(true)
        });
        let new_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("New password")
                .masked(true)
        });
        let confirm = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Repeat the password")
                .masked(true)
        });

        // Enter in any field submits the form.
        let _subscriptions = [&username, &password, &new_password, &confirm]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.submit_auth(window, cx);
                    }
                })
            })
            .collect();

        Self {
            mode: AuthMode::Checking,
            username,
            password,
            new_password,
            confirm,
            error: None,
            busy: false,
            _subscriptions,
        }
    }

    pub fn fields<R>(&self, cx: &gpui::App, read: impl FnOnce(&AuthFields<'_>) -> R) -> R {
        let username = self.username.read(cx).value();
        let password = self.password.read(cx).value();
        let new_password = self.new_password.read(cx).value();
        let confirm = self.confirm.read(cx).value();
        read(&AuthFields {
            username: &username,
            password: &password,
            new_password: &new_password,
            confirm: &confirm,
        })
    }

    /// Clears secrets so they do not linger in memory or reappear later.
    pub fn clear_secrets(&mut self, window: &mut Window, cx: &mut Context<RootView>) {
        for input in [&self.password, &self.new_password, &self.confirm] {
            input.update(cx, |input, cx| input.clean(window, cx));
        }
    }

    pub fn show(&mut self, mode: AuthMode, window: &mut Window, cx: &mut Context<RootView>) {
        self.mode = mode;
        self.error = None;
        self.busy = false;
        self.clear_secrets(window, cx);
        let focus = match mode {
            AuthMode::Setup | AuthMode::SignIn => &self.username,
            AuthMode::ChangePassword { .. } | AuthMode::Checking => &self.password,
        };
        focus.update(cx, |input, cx| input.focus(window, cx));
    }
}

fn import_banner(theme: &Theme, import: &LegacyImport) -> Option<gpui::AnyElement> {
    let (tag, text) = match import {
        LegacyImport::Imported(report) => (
            Tag::success()
                .outline()
                .rounded_full()
                .child("Data imported"),
            imported_summary(report),
        ),
        LegacyImport::Failed(reason) => (
            Tag::warning()
                .outline()
                .rounded_full()
                .child("Import failed"),
            format!(
                "Your data from the previous version could not be imported, and nothing was \
                 changed. Details: {reason}"
            ),
        ),
        LegacyImport::NotFound | LegacyImport::Skipped => return None,
    };
    Some(
        v_flex()
            .gap_2()
            .p(px(12.))
            .rounded(px(12.))
            .border_1()
            .border_color(theme.border)
            .bg(theme.main_bg)
            .child(h_flex().child(tag))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme.muted_strong)
                    .child(text),
            )
            .into_any_element(),
    )
}

pub(crate) fn imported_summary(report: &ImportReport) -> String {
    let parts: Vec<String> = [
        ("products", "products"),
        ("suppliers", "suppliers"),
        ("quotations", "quotations"),
        ("price_book_entries", "prices"),
        ("users", "users"),
    ]
    .into_iter()
    .filter_map(|(table, label)| {
        let count = report.count(table);
        (count > 0).then(|| format!("{count} {label}"))
    })
    .collect();
    let what = if parts.is_empty() {
        "your settings".to_owned()
    } else {
        parts.join(", ")
    };
    format!(
        "Brought over {what} from the previous version. Sign in with your existing username \
         and password."
    )
}

pub(crate) fn auth_screen(
    theme: &Theme,
    form: &AuthForm,
    import: Option<&LegacyImport>,
    cx: &mut Context<RootView>,
) -> impl IntoElement {
    let (title, subtitle, action) = match form.mode {
        AuthMode::Checking => (
            "Opening VASSL Tools",
            "Getting your workspace ready…",
            "Sign in",
        ),
        AuthMode::Setup => (
            "Create the administrator",
            "This is a new workspace. The first account can manage users and has every permission.",
            "Create administrator",
        ),
        AuthMode::SignIn => ("Sign in", "Sign in to VASSL Tools to continue.", "Sign in"),
        AuthMode::ChangePassword { forced: true } => (
            "Choose a new password",
            "Your password was reset by an administrator. Choose a new one to continue.",
            "Change password",
        ),
        AuthMode::ChangePassword { forced: false } => (
            "Change password",
            "Enter your current password, then choose a new one.",
            "Change password",
        ),
    };
    let mode = form.mode;
    let show_username = matches!(mode, AuthMode::Setup | AuthMode::SignIn);
    let show_new = matches!(mode, AuthMode::ChangePassword { .. });
    let show_confirm = matches!(mode, AuthMode::Setup | AuthMode::ChangePassword { .. });
    let password_label = if show_new {
        "Current password"
    } else {
        "Password"
    };

    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(theme.window_fill())
        .child(
            v_flex()
                .w(px(420.))
                .gap_4()
                .p(px(24.))
                .rounded(px(18.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.surface_raised)
                .child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme.bright_white)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(theme.muted_strong)
                                .child(subtitle),
                        ),
                )
                .when_some(
                    import
                        .filter(|_| matches!(mode, AuthMode::SignIn | AuthMode::Setup))
                        .and_then(|import| import_banner(theme, import)),
                    |this, banner| this.child(banner),
                )
                .when(mode != AuthMode::Checking, |this| {
                    this.child(
                        v_form()
                            .when(show_username, |this| {
                                this.child(
                                    field().label("Username").child(Input::new(&form.username)),
                                )
                            })
                            .child(
                                field()
                                    .label(password_label)
                                    .child(Input::new(&form.password).mask_toggle()),
                            )
                            .when(show_new, |this| {
                                this.child(
                                    field()
                                        .label("New password")
                                        .description("At least 6 characters.")
                                        .child(Input::new(&form.new_password).mask_toggle()),
                                )
                            })
                            .when(show_confirm, |this| {
                                this.child(
                                    field()
                                        .label("Repeat password")
                                        .child(Input::new(&form.confirm).mask_toggle()),
                                )
                            }),
                    )
                })
                .when_some(form.error.as_deref(), |this, error| {
                    this.child(
                        div()
                            .text_size(px(13.))
                            .text_color(theme.bright_red)
                            .child(error.to_owned()),
                    )
                })
                .child(
                    h_flex()
                        .justify_end()
                        .gap_2()
                        .when(mode == AuthMode::ChangePassword { forced: false }, |this| {
                            this.child(
                                Button::new("auth-cancel")
                                    .secondary()
                                    .label("Cancel")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.close_password_change(window, cx);
                                    })),
                            )
                        })
                        .when(mode == AuthMode::ChangePassword { forced: true }, |this| {
                            this.child(
                                Button::new("auth-sign-out")
                                    .ghost()
                                    .label("Sign out")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.sign_out(window, cx);
                                    })),
                            )
                        })
                        .child(
                            Button::new("auth-submit")
                                .primary()
                                .label(action)
                                .loading(form.busy || mode == AuthMode::Checking)
                                .disabled(form.busy || mode == AuthMode::Checking)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.submit_auth(window, cx);
                                })),
                        ),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fields<'a>(
        username: &'a str,
        password: &'a str,
        new_password: &'a str,
        confirm: &'a str,
    ) -> AuthFields<'a> {
        AuthFields {
            username,
            password,
            new_password,
            confirm,
        }
    }

    #[test]
    fn setup_requires_matching_strong_password() {
        let mode = AuthMode::Setup;
        assert!(validate(mode, &fields("ad", "secret1", "", "secret1")).is_err());
        assert!(validate(mode, &fields("admin", "123", "", "123")).is_err());
        assert!(validate(mode, &fields("admin", "secret1", "", "secret2")).is_err());
        assert_eq!(
            validate(mode, &fields(" admin ", "secret1", "", "secret1")),
            Ok(AuthRequest::CreateAdmin {
                username: "admin".into(),
                password: "secret1".into()
            })
        );
    }

    #[test]
    fn sign_in_requires_both_fields() {
        assert!(validate(AuthMode::SignIn, &fields("", "x", "", "")).is_err());
        assert!(validate(AuthMode::SignIn, &fields("admin", "", "", "")).is_err());
        assert!(validate(AuthMode::SignIn, &fields("admin", "x", "", "")).is_ok());
    }

    #[test]
    fn password_change_checks_new_password() {
        let mode = AuthMode::ChangePassword { forced: true };
        assert!(validate(mode, &fields("", "old", "short", "short")).is_err());
        assert!(validate(mode, &fields("", "old", "newpass1", "newpass2")).is_err());
        assert_eq!(
            validate(mode, &fields("", "old", "newpass1", "newpass1")),
            Ok(AuthRequest::ChangePassword {
                current: "old".into(),
                new: "newpass1".into()
            })
        );
    }

    #[test]
    fn import_summary_names_what_was_brought_over() {
        let report = ImportReport {
            source: PathBuf::from("/old/db.sqlite"),
            rows: vec![("products".into(), 12), ("quotations".into(), 3)],
        };
        let summary = imported_summary(&report);
        assert!(summary.contains("12 products, 3 quotations"), "{summary}");
    }
}
