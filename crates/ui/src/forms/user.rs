//! Adding staff accounts and changing what they may do. Administrators only.

use gpui::{div, prelude::*, AnyElement, App, Context, Entity, SharedString, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
    notification::Notification,
    switch::Switch,
    v_flex, WindowExt as _,
};
use vassl_tools_core::{AccountStatus, AuthUser, Permissions};
use vassl_tools_data::{create_user, list_users, update_user, NewUser, UserUpdate};

use super::{
    clear, close_handler, form_overlay, save_handler, set, text_input, value, FormFrame, FormState,
    SaveState,
};
use crate::{theme::Theme, RootView};

/// One grant a staff account can hold, as the form lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Grant {
    Inventory,
    Pricebook,
    Quotations,
    Delete,
    PriceEdit,
}

impl Grant {
    pub const ALL: [Self; 5] = [
        Self::Inventory,
        Self::Pricebook,
        Self::Quotations,
        Self::Delete,
        Self::PriceEdit,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Inventory => "Inventory",
            Self::Pricebook => "Price book",
            Self::Quotations => "Quotations and projects",
            Self::Delete => "Delete records",
            Self::PriceEdit => "Edit existing prices",
        }
    }

    pub fn get(self, permissions: &Permissions) -> bool {
        match self {
            Self::Inventory => permissions.inventory,
            Self::Pricebook => permissions.pricebook,
            Self::Quotations => permissions.quotations,
            Self::Delete => permissions.delete,
            Self::PriceEdit => permissions.price_edit,
        }
    }

    fn set(self, permissions: &mut Permissions, on: bool) {
        let slot = match self {
            Self::Inventory => &mut permissions.inventory,
            Self::Pricebook => &mut permissions.pricebook,
            Self::Quotations => &mut permissions.quotations,
            Self::Delete => &mut permissions.delete,
            Self::PriceEdit => &mut permissions.price_edit,
        };
        *slot = on;
    }
}

/// "Inventory, Quotations and projects" or "No access yet".
pub(crate) fn grants_summary(user: &AuthUser) -> String {
    if user.is_admin {
        return "Full access".into();
    }
    let granted: Vec<_> = Grant::ALL
        .into_iter()
        .filter(|grant| grant.get(&user.permissions))
        .map(Grant::label)
        .collect();
    if granted.is_empty() {
        "No access yet".into()
    } else {
        granted.join(", ")
    }
}

pub(crate) struct UserForm {
    pub state: FormState,
    username: Entity<InputState>,
    password: Entity<InputState>,
    permissions: Permissions,
    active: bool,
}

impl UserForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        if self.state.is_editing() {
            &self.password
        } else {
            &self.username
        }
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            username: text_input("Username", window, cx),
            password: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("At least 8 characters")
                    .masked(true)
            }),
            permissions: Permissions::default(),
            active: true,
        }
    }

    fn read(&self, cx: &App) -> Result<UserRequest, String> {
        let password = self.password.read(cx).value().to_string();
        match self.state.editing {
            None => {
                let username = value(&self.username, cx);
                if username.is_empty() {
                    return Err("Enter a username.".into());
                }
                if password.is_empty() {
                    return Err("Enter a temporary password.".into());
                }
                Ok(UserRequest::Create(NewUser {
                    username,
                    password,
                    is_admin: false,
                    permissions: self.permissions,
                }))
            }
            Some(id) => Ok(UserRequest::Update(
                id,
                UserUpdate {
                    permissions: self.permissions,
                    status: if self.active {
                        AccountStatus::Active
                    } else {
                        AccountStatus::Deactivated
                    },
                    temporary_password: (!password.is_empty()).then_some(password),
                },
            )),
        }
    }

    pub fn render(&self, theme: &Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let editing = self.state.is_editing();
        let switch_row = |id: SharedString, label: &'static str, on: bool| {
            Switch::new(id).label(label).checked(on)
        };
        form_overlay(
            FormFrame {
                id: "user-form",
                title: if editing { "Edit user" } else { "New user" },
                subtitle: "Staff see only the parts of the app you turn on here. They choose \
                           their own password the first time they sign in.",
                save_label: if editing { "Save user" } else { "Create user" },
                width: 480.,
            },
            theme,
            (&self.state, save),
            v_form()
                .child(
                    field().label("Username").required(!editing).child(
                        self.state
                            .reveal(Input::new(&self.username).disabled(editing)),
                    ),
                )
                .child(
                    field()
                        .label(if editing {
                            "New temporary password (optional)"
                        } else {
                            "Temporary password"
                        })
                        .required(!editing)
                        .child(self.state.reveal(Input::new(&self.password).mask_toggle())),
                )
                .child(
                    field().label("Access").child(v_flex().gap_2().children(
                        Grant::ALL.into_iter().map(|grant| {
                            let switch = switch_row(
                                SharedString::from(format!("grant-{grant:?}")),
                                grant.label(),
                                grant.get(&self.permissions),
                            )
                            .on_click(cx.listener(
                                move |this, on: &bool, _, cx| {
                                    Grant::set(grant, &mut this.user_form.permissions, *on);
                                    cx.notify();
                                },
                            ));
                            self.state
                                .reveal(switch)
                                .id(SharedString::from(format!("reveal-{grant:?}")))
                        }),
                    )),
                )
                .when(editing, |form| {
                    form.child(
                        field()
                            .label("Account")
                            .child(
                                div().child(
                                    self.state.reveal(
                                        switch_row(
                                            "user-active".into(),
                                            "Can sign in",
                                            self.active,
                                        )
                                        .on_click(
                                            cx.listener(|this, on: &bool, _, cx| {
                                                this.user_form.active = *on;
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                                ),
                            ),
                    )
                }),
            close_handler(cx, |this| &mut this.user_form.state),
            save_handler(cx, RootView::submit_user_form),
        )
        .into_any_element()
    }
}

enum UserRequest {
    Create(NewUser),
    Update(i64, UserUpdate),
}

impl RootView {
    pub(crate) fn open_user_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let form = &mut self.user_form;
        clear(&[&form.username, &form.password], window, cx);
        form.permissions = Permissions::default();
        form.active = true;
        form.state.open_new();
        cx.notify();
    }

    pub(crate) fn open_user_edit_form(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(user) = self.data.users.get(id).cloned() else {
            return;
        };
        let form = &mut self.user_form;
        set(&form.username, user.username, window, cx);
        clear(&[&form.password], window, cx);
        form.permissions = user.permissions;
        form.active = user.status == AccountStatus::Active;
        form.state.open_edit(id);
        cx.notify();
    }

    pub(crate) fn submit_user_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = match self.user_form.read(cx) {
            Ok(request) => request,
            Err(message) => {
                self.user_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        self.run_db(
            window,
            cx,
            move |conn| {
                let user = match &request {
                    UserRequest::Create(new) => create_user(conn, new)?,
                    UserRequest::Update(id, update) => update_user(conn, *id, update)?,
                };
                Ok((user, list_users(conn)?))
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok((user, users)) => {
                        this.data.users.finish(Ok(users));
                        this.user_form.state.close();
                        this.refresh_latest_audit(window, cx);
                        window.push_notification(
                            Notification::success(format!("{} was saved.", user.username)),
                            cx,
                        );
                    }
                    Err(err) => this.user_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grants_read_and_write_their_own_flag() {
        let mut permissions = Permissions::default();
        for grant in Grant::ALL {
            grant.set(&mut permissions, true);
            assert!(grant.get(&permissions));
        }
        assert_eq!(permissions, Permissions::ALL);
    }

    #[test]
    fn summary_names_the_grants() {
        let mut user = AuthUser {
            id: 2,
            username: "clerk".into(),
            is_admin: false,
            permissions: Permissions::default(),
            must_change_password: false,
            status: AccountStatus::Active,
        };
        assert_eq!(grants_summary(&user), "No access yet");
        user.permissions.quotations = true;
        user.permissions.delete = true;
        assert_eq!(
            grants_summary(&user),
            "Quotations and projects, Delete records"
        );
        user.is_admin = true;
        assert_eq!(grants_summary(&user), "Full access");
    }
}
