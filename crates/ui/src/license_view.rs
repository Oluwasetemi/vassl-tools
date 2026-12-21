//! Licensing on screen: the key asked for after sign-in, and the notice an expired build shows
//! instead of everything else. `vassl_tools_core::license` decides what is valid.

use chrono::NaiveDate;
use gpui::{div, prelude::*, AnyElement, Context, Entity, Subscription, Window};
use gpui_component::{
    button::{Button, ButtonVariants},
    form::{field, v_form},
    h_flex,
    input::{Input, InputEvent, InputState},
    notification::Notification,
    Disableable as _, Root as ComponentRoot, WindowExt as _,
};
use vassl_tools_core::license::{self, License, LicenseError, Secret};
use vassl_tools_data::{load_license_key, save_license_key};

use crate::{
    session_view::{card, centered},
    theme::Theme,
    updates::UpdateStatus,
    RootView,
};

/// Whether the signed-in user may use the workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LicenseStatus {
    /// Not looked at since sign-in.
    Unchecked,
    Checking,
    /// No usable key is saved.
    Needed,
    Active {
        license: License,
        key: String,
    },
}

/// Licensing state on [`RootView`].
pub(crate) struct Licensing {
    /// `None` when this build does not ask for a key.
    pub secret: Option<Secret>,
    /// The last day this build works, if it is a timed one.
    pub build_expires: Option<NaiveDate>,
    pub status: LicenseStatus,
    key: Entity<InputState>,
    error: Option<String>,
    saving: bool,
    _subscription: Subscription,
}

impl Licensing {
    pub fn new(window: &mut Window, cx: &mut Context<RootView>) -> Self {
        let key =
            cx.new(|cx| InputState::new(window, cx).placeholder("VASSL-XXXXX-XXXXX-XXXXX-XXXXX"));
        let _subscription = cx.subscribe_in(&key, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.activate_license(window, cx);
            }
        });
        Self {
            secret: license::enforced_secret(),
            build_expires: license::build_expiry(),
            status: LicenseStatus::Unchecked,
            key,
            error: None,
            saving: false,
            _subscription,
        }
    }

    pub fn build_expired(&self) -> bool {
        self.build_expires.is_some_and(|last| today() > last)
    }

    /// Whether the workspace stays closed to a signed-in user.
    pub fn blocks_workspace(&self) -> bool {
        self.secret.is_some() && !matches!(self.status, LicenseStatus::Active { .. })
    }

    /// Forgets what was read for the last user.
    pub fn reset(&mut self, window: &mut Window, cx: &mut Context<RootView>) {
        self.status = LicenseStatus::Unchecked;
        self.error = None;
        self.saving = false;
        self.key.update(cx, |input, cx| input.clean(window, cx));
    }
}

/// Today in UTC, the calendar keys and builds expire by.
fn today() -> NaiveDate {
    chrono::Utc::now().date_naive()
}

impl RootView {
    /// Reads the saved key and opens the workspace if it is good.
    pub(crate) fn check_license(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(secret) = self.licensing.secret else {
            self.open_workspace(window, cx);
            return;
        };
        self.licensing.status = LicenseStatus::Checking;
        self.run_db(
            window,
            cx,
            |conn| load_license_key(conn),
            move |this, result, window, cx| {
                // Signed out while the key was being read.
                if this.session.is_none() {
                    return;
                }
                let checked = match result {
                    Ok(Some(key)) => license::validate_key(&key, &secret, today())
                        .map(|license| (license, key))
                        .map_err(|err| Some(err.to_string())),
                    Ok(None) => Err(None),
                    Err(err) => Err(Some(format!("{err:#}"))),
                };
                match checked {
                    Ok((license, key)) => {
                        this.licensing.status = LicenseStatus::Active { license, key };
                        this.open_workspace(window, cx);
                    }
                    Err(error) => {
                        this.licensing.status = LicenseStatus::Needed;
                        this.licensing.error = error;
                        this.licensing
                            .key
                            .update(cx, |input, cx| input.focus(window, cx));
                    }
                }
            },
        );
    }

    pub(crate) fn activate_license(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(secret) = self.licensing.secret else {
            return;
        };
        if self.licensing.saving || self.licensing.status != LicenseStatus::Needed {
            return;
        }
        let key = self.licensing.key.read(cx).value().trim().to_uppercase();
        let license = match license::validate_key(&key, &secret, today()) {
            Ok(license) => license,
            Err(err) => {
                self.licensing.error = Some(match err {
                    LicenseError::InvalidFormat if key.is_empty() => {
                        "Enter your license key.".into()
                    }
                    other => other.to_string(),
                });
                cx.notify();
                return;
            }
        };
        self.licensing.saving = true;
        self.licensing.error = None;
        cx.notify();
        let saved = key.clone();
        self.run_db(
            window,
            cx,
            move |conn| save_license_key(conn, &saved),
            move |this, result, window, cx| {
                this.licensing.saving = false;
                if this.session.is_none() {
                    return;
                }
                match result {
                    Ok(()) => {
                        this.licensing.status = LicenseStatus::Active { license, key };
                        window.push_notification(Notification::success("License activated."), cx);
                        this.open_workspace(window, cx);
                    }
                    Err(err) => this.licensing.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    /// Shown after sign-in until there is a good key.
    pub(crate) fn license_screen(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Nothing while the saved key is read, so a licensed user never sees the form flash.
        if self.licensing.status != LicenseStatus::Needed {
            return div().into_any_element();
        }
        let content = card(
            theme,
            "Enter your license key",
            "VASSL Tools needs a license key on this computer. Ask your VASSL administrator \
             if you do not have one.",
        )
        .child(
            v_form().child(
                field()
                    .label("License key")
                    .child(Input::new(&self.licensing.key)),
            ),
        )
        .when_some(self.licensing.error.clone(), |this, error| {
            this.child(
                div()
                    .text_size(crate::text_size(13.))
                    .text_color(theme.bright_red)
                    .child(error),
            )
        })
        .child(
            h_flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("license-sign-out")
                        .ghost()
                        .label("Sign out")
                        .on_click(cx.listener(|this, _, window, cx| this.sign_out(window, cx))),
                )
                .child(
                    Button::new("license-activate")
                        .primary()
                        .label("Activate")
                        .loading(self.licensing.saving)
                        .disabled(self.licensing.saving)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.activate_license(window, cx);
                        })),
                ),
        );
        centered(theme, content)
            .when_some(
                ComponentRoot::render_notification_layer(window, cx),
                |this, layer| this.child(layer),
            )
            .into_any_element()
    }

    /// Takes the place of the whole app once a timed build is past its last day. The updater
    /// stays reachable, so the way out is on the same screen.
    pub(crate) fn expired_screen(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let last = self
            .licensing
            .build_expires
            .map_or_else(String::new, |date| date.to_string());
        let status = &self.updates.status;
        let help = if *status == UpdateStatus::Unavailable {
            "Ask your VASSL administrator for a newer version.".to_owned()
        } else {
            status.summary()
        };
        let content = card(
            theme,
            "This version has expired",
            format!(
                "VASSL Tools {} worked until {last}. Your data is untouched; install a newer \
                 version to carry on.",
                env!("CARGO_PKG_VERSION")
            ),
        )
        .child(
            div()
                .text_size(crate::text_size(13.))
                .text_color(theme.foreground)
                .child(help),
        )
        .when_some(status.action(), |this, (label, action)| {
            this.child(
                h_flex().justify_end().child(
                    Button::new("expired-update")
                        .primary()
                        .label(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.run_update_action(action, window, cx);
                        })),
                ),
            )
        });
        centered(theme, content)
            .when_some(
                ComponentRoot::render_notification_layer(window, cx),
                |this, layer| this.child(layer),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::{cell::RefCell, path::PathBuf, rc::Rc};

    use gpui::{TestAppContext, VisualTestContext};
    use gpui_component::Root;
    use vassl_tools_core::license::{generate_key, Edition};
    use vassl_tools_data::{create_first_admin, DbExecutor, LegacyImport, OpenReport};

    use super::*;

    const SECRET: Secret = [9; 32];

    struct App<'a> {
        view: Entity<RootView>,
        db: DbExecutor,
        dir: PathBuf,
        cx: &'a mut VisualTestContext,
    }

    impl Drop for App<'_> {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl<'a> App<'a> {
        /// The sign-in screen of a build that asks for a license, over a scratch database.
        fn open(name: &str, cx: &'a mut TestAppContext) -> Self {
            cx.executor().allow_parking();
            cx.update(gpui_component::init);
            let dir =
                std::env::temp_dir().join(format!("vassl-license-{name}-{}", std::process::id()));
            let path = dir.join("vassl.db");
            let db = DbExecutor::open(&path).expect("scratch database");
            futures_executor::block_on(
                db.submit(|conn| create_first_admin(conn, "admin", "secret123")),
            )
            .expect("administrator");

            let report = OpenReport {
                path,
                legacy_import: LegacyImport::NotFound,
                restored_over: None,
            };
            let slot = Rc::new(RefCell::new(None));
            let startup = Ok((db.clone(), report));
            let (_, cx) = cx.add_window_view({
                let slot = slot.clone();
                move |window, cx| {
                    let view = cx.new(|cx| RootView::new(startup, window, cx));
                    view.update(cx, |view, _| view.licensing.secret = Some(SECRET));
                    *slot.borrow_mut() = Some(view.clone());
                    Root::new(view, window, cx)
                }
            });
            let view = slot.borrow_mut().take().expect("the view");
            let mut app = Self { view, db, dir, cx };
            app.settle();
            app
        }

        /// Lets the database worker answer and the view react.
        fn settle(&mut self) {
            for _ in 0..5 {
                self.cx.run_until_parked();
                futures_executor::block_on(self.db.submit(|_| Ok(()))).expect("worker");
            }
            self.cx.run_until_parked();
        }

        fn sign_in(&mut self) {
            self.cx.update(|window, cx| {
                self.view.update(cx, |view, cx| {
                    for (input, text) in [
                        (view.auth.username.clone(), "admin"),
                        (view.auth.password.clone(), "secret123"),
                    ] {
                        input.update(cx, |input, cx| input.set_value(text, window, cx));
                    }
                    view.submit_auth(window, cx);
                });
            });
            self.settle();
        }

        fn enter_key(&mut self, key: &str) {
            let key = key.to_owned();
            self.cx.update(|window, cx| {
                self.view.update(cx, |view, cx| {
                    view.licensing
                        .key
                        .update(cx, |input, cx| input.set_value(key, window, cx));
                    view.activate_license(window, cx);
                });
            });
            self.settle();
        }

        fn status(&mut self) -> LicenseStatus {
            self.cx
                .read(|cx| self.view.read(cx).licensing.status.clone())
        }

        fn blocked(&mut self) -> bool {
            self.cx
                .read(|cx| self.view.read(cx).licensing.blocks_workspace())
        }
    }

    #[gpui::test]
    fn the_workspace_opens_only_with_a_good_key_and_remembers_it(cx: &mut TestAppContext) {
        let mut app = App::open("activate", cx);
        app.sign_in();
        assert_eq!(app.status(), LicenseStatus::Needed);
        assert!(app.blocked());

        app.enter_key("VASSL-AAAAA-AAAAA-AAAAA-AAAAA");
        assert!(app.blocked(), "a key signed with another secret is refused");
        let expired = generate_key(Edition::Pro, NaiveDate::from_ymd_opt(2021, 1, 1), &SECRET);
        app.enter_key(&expired);
        assert!(app.blocked(), "an expired key is refused");

        let good = generate_key(Edition::Pro, None, &SECRET);
        app.enter_key(&good.to_lowercase());
        assert!(!app.blocked());

        app.cx.update(|window, cx| {
            app.view.update(cx, |view, cx| view.sign_out(window, cx));
        });
        app.settle();
        assert!(app.blocked());
        app.sign_in();
        assert!(!app.blocked(), "the saved key is used at the next sign-in");
    }

    #[gpui::test]
    fn a_build_without_a_secret_asks_for_nothing(cx: &mut TestAppContext) {
        let mut app = App::open("unenforced", cx);
        app.cx
            .update(|_, cx| app.view.update(cx, |view, _| view.licensing.secret = None));
        app.sign_in();
        assert!(!app.blocked());
        assert_eq!(app.status(), LicenseStatus::Unchecked);
    }
}
