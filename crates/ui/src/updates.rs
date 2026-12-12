//! Keeping the app current: a quiet check after launch, and Settings › About to download the
//! newer build and restart into it.

use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};
use std::time::Duration;

use gpui::{Context, Task, Window};
use gpui_component::{notification::Notification, WindowExt as _};
use semver::Version;
use vassl_tools_update::{Download, Update};

use crate::RootView;

/// How long after launch the first check waits, so it never competes with opening the database.
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(8);

/// Where updating stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum UpdateStatus {
    /// Development builds and unsupported platforms do not update themselves.
    Unavailable,
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Update),
    Downloading {
        update: Update,
        percent: u8,
    },
    Ready(Download),
    Installing,
    Failed {
        message: String,
        /// The update to try again with, when the download or install failed.
        update: Option<Update>,
    },
}

/// What the button beside the status does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpdateAction {
    Check,
    Download,
    Restart,
}

impl UpdateStatus {
    /// One line for Settings › About.
    pub fn summary(&self) -> String {
        match self {
            Self::Unavailable => "Updates are installed by hand for this build.".into(),
            Self::Idle => "Not checked yet.".into(),
            Self::Checking => "Checking for updates…".into(),
            Self::UpToDate => "You have the latest version.".into(),
            Self::Available(update) => format!("Version {} is available.", update.version),
            Self::Downloading { update, percent } => {
                format!("Downloading version {}… {percent}%", update.version)
            }
            Self::Ready(download) => {
                format!("Version {} is ready. Restart to finish.", download.version)
            }
            Self::Installing => "Installing the update…".into(),
            Self::Failed { message, .. } => message.clone(),
        }
    }

    /// The button to show, and whether it is the step the user should take next.
    pub fn action(&self) -> Option<(&'static str, UpdateAction)> {
        match self {
            Self::Idle | Self::UpToDate => Some(("Check now", UpdateAction::Check)),
            Self::Available(_) => Some(("Download", UpdateAction::Download)),
            Self::Failed {
                update: Some(_), ..
            } => Some(("Try again", UpdateAction::Download)),
            Self::Failed { update: None, .. } => Some(("Check again", UpdateAction::Check)),
            Self::Ready(_) => Some(("Restart to update", UpdateAction::Restart)),
            Self::Unavailable | Self::Checking | Self::Downloading { .. } | Self::Installing => {
                None
            }
        }
    }

    fn is_busy(&self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Downloading { .. } | Self::Installing
        )
    }
}

/// The updater's state on [`RootView`].
pub(crate) struct Updates {
    pub status: UpdateStatus,
    feed: Option<String>,
    _task: Option<Task<()>>,
}

impl Updates {
    pub fn new() -> Self {
        let feed = vassl_tools_update::feed_url();
        Self {
            status: if feed.is_some() {
                UpdateStatus::Idle
            } else {
                UpdateStatus::Unavailable
            },
            feed,
            _task: None,
        }
    }
}

fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or_else(|_| Version::new(0, 0, 0))
}

impl RootView {
    /// Checks once, shortly after launch; says something only when there is an update.
    pub(crate) fn schedule_update_check(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.updates.feed.is_none() {
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(FIRST_CHECK_DELAY).await;
            this.update_in(cx, |this, window, cx| {
                this.check_for_updates(false, window, cx)
            })
            .ok();
        });
        self.updates._task = Some(task);
    }

    /// Asks for the newest release. `manual` checks also report "up to date" and errors.
    pub(crate) fn check_for_updates(
        &mut self,
        manual: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(feed) = self.updates.feed.clone() else {
            if manual {
                window.push_notification(
                    Notification::info(UpdateStatus::Unavailable.summary())
                        .title("Check for updates"),
                    cx,
                );
            }
            return;
        };
        if self.updates.status.is_busy() {
            return;
        }
        self.updates.status = UpdateStatus::Checking;
        cx.notify();
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { vassl_tools_update::check(&feed, &current_version()) })
                .await;
            this.update_in(cx, |this, window, cx| {
                this.updates.status = match result {
                    Ok(Some(update)) => {
                        tracing::info!(version = %update.version, "update available");
                        window.push_notification(
                            Notification::info(format!(
                                "Version {} is ready to download from Settings › About.",
                                update.version
                            ))
                            .title("Update available"),
                            cx,
                        );
                        UpdateStatus::Available(update)
                    }
                    Ok(None) => {
                        if manual {
                            window.push_notification(
                                Notification::success(format!(
                                    "VASSL Tools {} is the newest version.",
                                    env!("CARGO_PKG_VERSION")
                                ))
                                .title("Up to date"),
                                cx,
                            );
                        }
                        UpdateStatus::UpToDate
                    }
                    Err(err) => {
                        if manual {
                            Self::notify_error(window, "Could not check for updates", &err, cx);
                        } else {
                            tracing::warn!("background update check failed: {err:#}");
                        }
                        UpdateStatus::Failed {
                            message: format!("{err:#}"),
                            update: None,
                        }
                    }
                };
                cx.notify();
            })
            .ok();
        });
        self.updates._task = Some(task);
    }

    pub(crate) fn run_update_action(
        &mut self,
        action: UpdateAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            UpdateAction::Check => self.check_for_updates(true, window, cx),
            UpdateAction::Download => self.download_update(window, cx),
            UpdateAction::Restart => self.install_update(window, cx),
        }
    }

    fn download_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let update = match &self.updates.status {
            UpdateStatus::Available(update)
            | UpdateStatus::Failed {
                update: Some(update),
                ..
            } => update.clone(),
            _ => return,
        };
        self.updates.status = UpdateStatus::Downloading {
            update: update.clone(),
            percent: 0,
        };
        cx.notify();

        let progress = Arc::new(AtomicU8::new(0));
        let task = cx.spawn_in(window, async move |this, cx| {
            let job = cx.background_executor().spawn({
                let update = update.clone();
                let progress = progress.clone();
                async move {
                    vassl_tools_update::download(&update, &current_version(), &|percent| {
                        progress.store(percent, Ordering::Relaxed);
                    })
                }
            });
            // Redraw the percentage while the download runs.
            let ticker = async {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    let percent = progress.load(Ordering::Relaxed);
                    let still_downloading = this
                        .update(cx, |this, cx| {
                            if let UpdateStatus::Downloading { percent: shown, .. } =
                                &mut this.updates.status
                            {
                                *shown = percent;
                                cx.notify();
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);
                    if !still_downloading {
                        break;
                    }
                }
            };
            let result = while_running(job, ticker).await;
            this.update_in(cx, |this, window, cx| {
                this.updates.status = match result {
                    Ok(download) => {
                        tracing::info!(version = %download.version, "update downloaded and verified");
                        UpdateStatus::Ready(download)
                    }
                    Err(err) => {
                        Self::notify_error(window, "The update did not download", &err, cx);
                        UpdateStatus::Failed {
                            message: format!("{err:#}"),
                            update: Some(update),
                        }
                    }
                };
                cx.notify();
            })
            .ok();
        });
        self.updates._task = Some(task);
    }

    fn install_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let UpdateStatus::Ready(download) = &self.updates.status else {
            return;
        };
        let download = download.clone();
        self.updates.status = UpdateStatus::Installing;
        cx.notify();
        let task = cx.spawn_in(window, async move |this, cx| {
            let archive = download.archive.clone();
            let version = download.version.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let running = std::env::current_exe()?;
                    vassl_tools_update::install(&archive, &running, &version)
                })
                .await;
            this.update_in(cx, |this, window, cx| match result {
                Ok(vassl_tools_update::Installed::Restart(restart_path)) => {
                    tracing::info!(path = %restart_path.display(), "update installed; restarting");
                    cx.set_restart_path(restart_path);
                    cx.restart();
                }
                // Windows Installer takes over and starts the app again when it is done.
                Ok(vassl_tools_update::Installed::HandedOff) => {
                    tracing::info!("update handed to Windows Installer; quitting");
                    cx.quit();
                }
                Err(err) => {
                    Self::notify_error(window, "The update could not be installed", &err, cx);
                    this.updates.status = UpdateStatus::Failed {
                        message: format!("{err:#}"),
                        update: None,
                    };
                    cx.notify();
                }
            })
            .ok();
        });
        self.updates._task = Some(task);
    }
}

/// Runs `job` to completion while `side` runs alongside it; `side` is dropped when `job` ends.
async fn while_running<T>(
    job: impl std::future::Future<Output = T>,
    side: impl std::future::Future<Output = ()>,
) -> T {
    use futures_util::future::{select, Either};
    let job = std::pin::pin!(job);
    let side = std::pin::pin!(side);
    match select(job, side).await {
        Either::Left((value, _)) => value,
        Either::Right(((), job)) => job.await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update() -> Update {
        Update {
            version: Version::new(0, 2, 0),
            asset_name: "VASSL-macos-arm64.zip".into(),
            download_url: "https://example.test/a.zip".into(),
            size: 1,
            checksum_url: "https://example.test/a.zip.sha256".into(),
            notes: String::new(),
            page_url: None,
        }
    }

    #[test]
    fn each_status_offers_the_next_step() {
        assert_eq!(
            UpdateStatus::Idle.action().map(|(_, a)| a),
            Some(UpdateAction::Check)
        );
        assert_eq!(
            UpdateStatus::Available(update()).action().map(|(_, a)| a),
            Some(UpdateAction::Download)
        );
        let ready = UpdateStatus::Ready(Download {
            version: Version::new(0, 2, 0),
            archive: "a.zip".into(),
        });
        assert_eq!(ready.action().map(|(_, a)| a), Some(UpdateAction::Restart));
        assert_eq!(UpdateStatus::Checking.action(), None);
        assert_eq!(UpdateStatus::Unavailable.action(), None);
    }

    #[test]
    fn failed_downloads_retry_the_same_update() {
        let failed = UpdateStatus::Failed {
            message: "offline".into(),
            update: Some(update()),
        };
        assert_eq!(failed.action(), Some(("Try again", UpdateAction::Download)));
        assert_eq!(failed.summary(), "offline");
    }

    #[test]
    fn summary_shows_download_progress() {
        let status = UpdateStatus::Downloading {
            update: update(),
            percent: 42,
        };
        assert_eq!(status.summary(), "Downloading version 0.2.0… 42%");
        assert!(status.is_busy());
    }
}
