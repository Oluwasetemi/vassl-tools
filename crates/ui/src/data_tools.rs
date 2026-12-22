//! Moving data in and out: spreadsheet import, database backup and restore.

use std::path::PathBuf;

use gpui::{div, prelude::*, px, AnyElement, Context, PathPromptOptions, Window};
use gpui_component::{notification::Notification, v_flex, WindowExt as _};
use vassl_tools_core::{ImportSummary, Permission};
use vassl_tools_data::{backup_database, import_rows, stage_reset, stage_restore};

use crate::{
    forms::{form_overlay, FormFrame, FormState, SaveState},
    theme::Theme,
    workspace::load_inventory,
    RootView,
};

/// A restore, or with no `source` a reset, waiting for the administrator to confirm it.
#[derive(Default)]
pub(crate) struct RestoreConfirm {
    pub state: FormState,
    pub source: Option<PathBuf>,
}

/// Whether `user` may import spreadsheets: it updates products and writes effective prices.
pub(crate) fn can_import(user: &vassl_tools_core::AuthUser) -> bool {
    user.can(Permission::Inventory)
        && user.can(Permission::Pricebook)
        && user.can(Permission::PriceEdit)
}

impl RootView {
    /// Asks for a workbook, reads it off the UI thread, then imports it.
    pub(crate) fn import_spreadsheet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.importing {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            // Cancelled, or the dialog failed to open: nothing to do either way.
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.importing = true;
                cx.notify();
            })
            .ok();
            let read = cx
                .background_executor()
                .spawn(async move { vassl_tools_import::read_workbook(&path) })
                .await;
            this.update_in(cx, |this, window, cx| match read {
                Ok(rows) => this.run_import(rows, window, cx),
                Err(err) => {
                    this.importing = false;
                    Self::notify_error(window, "Could not read the spreadsheet", &err, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn run_import(
        &mut self,
        rows: Vec<vassl_tools_core::ImportRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_db(
            window,
            cx,
            move |conn| {
                let summary = import_rows(conn, &rows)?;
                Ok((summary, load_inventory(conn)))
            },
            |this, result, window, cx| {
                this.importing = false;
                match result {
                    Ok((summary, Ok(inventory))) => {
                        this.apply_inventory(Ok(inventory), window, cx);
                        this.reload_section(crate::app::Section::Pricebook, window, cx);
                        this.reload_section(crate::app::Section::Suppliers, window, cx);
                        this.refresh_latest_audit(window, cx);
                        notify_import(&summary, window, cx);
                    }
                    Ok((summary, Err(refresh_err))) => {
                        notify_import(&summary, window, cx);
                        Self::notify_error(
                            window,
                            "Spreadsheet imported, but inventory could not refresh",
                            &refresh_err,
                            cx,
                        );
                    }
                    Err(err) => Self::notify_error(window, "Import failed", &err, cx),
                }
            },
        );
    }

    pub(crate) fn back_up_database(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let directory = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let name = format!(
            "VASSL backup {}.sqlite",
            chrono::Local::now().format("%Y-%m-%d %H%M")
        );
        let picked = cx.prompt_for_new_path(&directory, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(dest))) = picked.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let shown = dest.clone();
                this.run_db(
                    window,
                    cx,
                    move |conn| backup_database(conn, &dest),
                    move |this, result, window, cx| match result {
                        Ok(()) => {
                            this.data.last_backup = Some(chrono::Utc::now().to_rfc3339());
                            cx.reveal_path(&shown);
                            window.push_notification(
                                Notification::success(format!("Saved to {}", shown.display()))
                                    .title("Backup complete"),
                                cx,
                            );
                        }
                        Err(err) => Self::notify_error(window, "Backup failed", &err, cx),
                    },
                );
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn choose_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Restore".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.restore.source = paths.into_iter().next();
                if this.restore.source.is_some() {
                    this.restore.state.open_new();
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks before replacing the data with an empty database.
    pub(crate) fn choose_reset(&mut self, cx: &mut Context<Self>) {
        self.restore.source = None;
        self.restore.state.open_new();
        cx.notify();
    }

    fn confirm_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(db_path) = self.db_path.clone() else {
            return;
        };
        let source = self.restore.source.clone();
        if !self.begin_save() {
            return;
        }
        self.run_db(
            window,
            cx,
            move |conn| match source {
                Some(source) => stage_restore(conn, &source, &db_path),
                None => stage_reset(conn, &db_path),
            },
            |this, result, _, cx| {
                this.finish_save();
                match result {
                    // The swap happens before the database opens, so start again.
                    // A relaunch drops the environment, so a development run pointed at a
                    // scratch database would come back on the real one. It only quits.
                    Ok(()) if cfg!(debug_assertions) => cx.quit(),
                    Ok(()) => cx.restart(),
                    Err(err) => this.restore.state.error = Some(format!("{err:#}")),
                }
            },
        );
    }

    pub(crate) fn reveal_data_file(&mut self, cx: &mut Context<Self>) {
        if let Some(path) = &self.db_path {
            cx.reveal_path(path);
        }
    }

    pub(crate) fn render_restore_confirm(
        &self,
        theme: &Theme,
        save: SaveState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resetting = self.restore.source.is_none();
        let source = self.restore.source.as_ref().map_or_else(
            || "Accounts, products, prices, quotations and history.".to_owned(),
            |path| path.display().to_string(),
        );
        form_overlay(
            FormFrame {
                id: "restore-confirm",
                title: if resetting {
                    "Reset all data?"
                } else {
                    "Restore this backup?"
                },
                subtitle: if resetting {
                    "VASSL Tools will restart empty, at first-run setup. The current database \
                     is kept beside it, renamed \"before-restore\"."
                } else {
                    "VASSL Tools will restart and use the backup instead of the current data. \
                     The current database is kept beside it, renamed \"before-restore\", so \
                     nothing is lost."
                },
                save_label: if resetting {
                    "Reset and restart"
                } else {
                    "Restore and restart"
                },
                width: 520.,
            },
            theme,
            (&self.restore.state, save),
            v_flex().gap_2().child(
                div()
                    .p(px(10.))
                    .rounded(px(10.))
                    .debug_selector(|| "restore-source".into())
                    .bg(theme.main_bg)
                    .text_size(crate::text_size(12.))
                    .text_color(theme.foreground)
                    .child(source),
            ),
            Box::new(cx.listener(|this, _, _, cx| {
                this.restore.state.close();
                this.restore.source = None;
                cx.notify();
            })),
            Box::new(cx.listener(|this, _, window, cx| {
                this.confirm_restore(window, cx);
                cx.notify();
            })),
        )
    }
}

fn notify_import(summary: &ImportSummary, window: &mut Window, cx: &mut Context<RootView>) {
    tracing::info!(
        errors = summary.errors.len(),
        "spreadsheet import: {}",
        summary.describe()
    );
    for error in &summary.errors {
        tracing::warn!("spreadsheet import row: {error}");
    }
    let notification = if summary.errors.is_empty() {
        Notification::success(summary.describe())
    } else {
        let shown: Vec<_> = summary.errors.iter().take(5).cloned().collect();
        let more = summary.errors.len().saturating_sub(shown.len());
        let mut text = format!("{}\n\n{}", summary.describe(), shown.join("\n"));
        if more > 0 {
            text.push_str(&format!("\n…and {more} more"));
        }
        Notification::warning(text)
    };
    window.push_notification(notification.title("Spreadsheet imported"), cx);
}
