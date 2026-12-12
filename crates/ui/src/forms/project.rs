use gpui::{prelude::*, AnyElement, App, Context, Entity, Window};
use gpui_component::{
    form::{field, v_form},
    input::{Input, InputState},
    select::Select,
};
use vassl_tools_core::{NewProject, Project, ProjectStatus};
use vassl_tools_data::{
    create_project, delete_project, list_projects, list_quotations, update_project,
};

use super::{
    close_handler, form_overlay, optional, picked, picker, reset_picker, save_handler, set,
    text_input, value, Choice, FormFrame, FormState, Picker, SaveState,
};
use crate::{theme::Theme, RootView};

pub(crate) struct ProjectForm {
    pub state: FormState,
    name: Entity<InputState>,
    client_name: Entity<InputState>,
    client_address: Entity<InputState>,
    client_attn: Entity<InputState>,
    client_tel: Entity<InputState>,
    client_contact: Entity<InputState>,
    vassl_contact: Entity<InputState>,
    technicians: Entity<InputState>,
    description: Entity<InputState>,
    date_started: Entity<InputState>,
    date_completed: Entity<InputState>,
    signedoff_date: Entity<InputState>,
    status: Picker<ProjectStatus>,
}

fn status_choices() -> Vec<Choice<ProjectStatus>> {
    ProjectStatus::ALL
        .into_iter()
        .map(|status| Choice::new(status, status.label()))
        .collect()
}

impl ProjectForm {
    /// The field that takes the keyboard when the form opens.
    pub(crate) fn first_field(&self) -> &Entity<InputState> {
        &self.name
    }

    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            state: FormState::default(),
            name: text_input("e.g. Head office CCTV upgrade", window, cx),
            client_name: text_input("Client or company", window, cx),
            client_address: text_input("Address", window, cx),
            client_attn: text_input("Attention", window, cx),
            client_tel: text_input("Telephone", window, cx),
            client_contact: text_input("Client contact", window, cx),
            vassl_contact: text_input("Our contact", window, cx),
            technicians: text_input("Technicians on the job", window, cx),
            description: text_input("Scope of work", window, cx),
            date_started: text_input("YYYY-MM-DD", window, cx),
            date_completed: text_input("YYYY-MM-DD", window, cx),
            signedoff_date: text_input("YYYY-MM-DD", window, cx),
            status: picker(status_choices(), window, cx),
        }
    }

    /// The optional text fields, each paired with the project's value.
    fn optional_fields<'a>(
        &'a self,
        project: Option<&'a Project>,
    ) -> [(&'a Entity<InputState>, Option<&'a String>); 10] {
        let get = |f: fn(&Project) -> &Option<String>| project.and_then(|p| f(p).as_ref());
        [
            (&self.client_address, get(|p| &p.client_address)),
            (&self.client_attn, get(|p| &p.client_attn)),
            (&self.client_tel, get(|p| &p.client_tel)),
            (&self.client_contact, get(|p| &p.client_contact)),
            (&self.vassl_contact, get(|p| &p.vassl_contact)),
            (&self.technicians, get(|p| &p.technicians)),
            (&self.description, get(|p| &p.description)),
            (&self.date_started, get(|p| &p.date_started)),
            (&self.date_completed, get(|p| &p.date_completed)),
            (&self.signedoff_date, get(|p| &p.signedoff_date)),
        ]
    }

    fn fill(&self, project: Option<&Project>, window: &mut Window, cx: &mut App) {
        set(
            &self.name,
            project.map(|p| p.name.clone()).unwrap_or_default(),
            window,
            cx,
        );
        set(
            &self.client_name,
            project.map(|p| p.client_name.clone()).unwrap_or_default(),
            window,
            cx,
        );
        for (input, text) in self.optional_fields(project) {
            set(input, text.cloned().unwrap_or_default(), window, cx);
        }
        let status = project.map_or(ProjectStatus::Active, |p| p.status);
        reset_picker(&self.status, status_choices(), Some(&status), window, cx);
    }

    fn read(&self, cx: &App) -> Result<NewProject, String> {
        let dates = [
            ("Start date", &self.date_started),
            ("Completion date", &self.date_completed),
            ("Sign-off date", &self.signedoff_date),
        ];
        for (label, input) in dates {
            let text = value(input, cx);
            if !text.is_empty() && chrono::NaiveDate::parse_from_str(&text, "%Y-%m-%d").is_err() {
                return Err(format!("{label} must look like 2026-12-31."));
            }
        }
        NewProject {
            name: value(&self.name, cx),
            client_name: value(&self.client_name, cx),
            client_address: optional(&self.client_address, cx),
            client_attn: optional(&self.client_attn, cx),
            client_tel: optional(&self.client_tel, cx),
            description: optional(&self.description, cx),
            status: picked(&self.status, cx).unwrap_or_default(),
            date_started: optional(&self.date_started, cx),
            date_completed: optional(&self.date_completed, cx),
            technicians: optional(&self.technicians, cx),
            client_contact: optional(&self.client_contact, cx),
            vassl_contact: optional(&self.vassl_contact, cx),
            signedoff_date: optional(&self.signedoff_date, cx),
        }
        .normalized()
        .map_err(|err| err.to_string())
    }

    pub fn render(&self, theme: &Theme, save: SaveState, cx: &mut Context<RootView>) -> AnyElement {
        let editing = self.state.is_editing();
        form_overlay(
            FormFrame {
                id: "project-form",
                title: if editing {
                    "Edit project"
                } else {
                    "New project"
                },
                subtitle: "A project is a client job. Its quotations and the stock they use are \
                           tracked under it.",
                save_label: if editing {
                    "Save project"
                } else {
                    "Create project"
                },
                width: 640.,
            },
            theme,
            (&self.state, save),
            v_form()
                .columns(2)
                .child(
                    field()
                        .label("Project name")
                        .required(true)
                        .child(Input::new(&self.name)),
                )
                .child(
                    field()
                        .label("Client")
                        .required(true)
                        .child(Input::new(&self.client_name)),
                )
                .child(
                    field()
                        .label("Client address")
                        .col_span(2)
                        .child(Input::new(&self.client_address)),
                )
                .child(
                    field()
                        .label("Attention")
                        .child(Input::new(&self.client_attn)),
                )
                .child(
                    field()
                        .label("Telephone")
                        .child(Input::new(&self.client_tel)),
                )
                .child(
                    field()
                        .label("Client contact")
                        .child(Input::new(&self.client_contact)),
                )
                .child(
                    field()
                        .label("VASSL contact")
                        .child(Input::new(&self.vassl_contact)),
                )
                .child(
                    field()
                        .label("Technicians")
                        .col_span(2)
                        .child(Input::new(&self.technicians)),
                )
                .child(
                    field()
                        .label("Description")
                        .col_span(2)
                        .child(Input::new(&self.description)),
                )
                .child(field().label("Status").child(Select::new(&self.status)))
                .child(
                    field()
                        .label("Started")
                        .child(Input::new(&self.date_started)),
                )
                .child(
                    field()
                        .label("Completed")
                        .child(Input::new(&self.date_completed)),
                )
                .child(
                    field()
                        .label("Signed off")
                        .child(Input::new(&self.signedoff_date)),
                ),
            close_handler(cx, |this| &mut this.project_form.state),
            save_handler(cx, RootView::submit_project_form),
        )
    }
}

impl RootView {
    pub(crate) fn open_project_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.project_form.fill(None, window, cx);
        self.project_form.state.open_new();
    }

    pub(crate) fn open_project_edit_form(
        &mut self,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(project) = self.data.project(id).cloned() else {
            return;
        };
        self.project_form.fill(Some(&project), window, cx);
        self.project_form.state.open_edit(id);
    }

    pub(crate) fn submit_project_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let project = match self.project_form.read(cx) {
            Ok(project) => project,
            Err(message) => {
                self.project_form.state.error = Some(message);
                return;
            }
        };
        if !self.begin_save() {
            return;
        }
        let editing = self.project_form.state.editing;
        self.run_db(
            window,
            cx,
            move |conn| {
                let saved = match editing {
                    Some(id) => update_project(conn, id, project)?,
                    None => create_project(conn, project)?,
                };
                Ok((saved.id, list_projects(conn)?))
            },
            |this, result, window, cx| {
                this.finish_save();
                match result {
                    Ok((id, projects)) => {
                        this.apply_projects(Ok(projects));
                        this.selection.project = Some(id);
                        this.project_form.state.close();
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => this.project_form.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    pub(crate) fn delete_selected_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.selection.project else {
            return;
        };
        self.run_db(
            window,
            cx,
            move |conn| {
                delete_project(conn, id)?;
                Ok((list_projects(conn)?, list_quotations(conn)?))
            },
            |this, result, window, cx| {
                this.pending_delete = None;
                match result {
                    Ok((projects, quotations)) => {
                        this.apply_projects(Ok(projects));
                        // Its quotations went with it.
                        this.apply_quotations(Ok(quotations), window, cx);
                        this.refresh_latest_audit(window, cx);
                    }
                    Err(err) => Self::notify_error(window, "Could not delete project", &err, cx),
                }
            },
        );
    }
}
