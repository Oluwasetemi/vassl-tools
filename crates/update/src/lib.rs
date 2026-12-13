//! Updates from GitHub releases: finding a newer build for this platform, downloading and
//! checking it, and swapping it in place of the running app.
//!
//! Everything here blocks; callers run it off the UI thread.

mod install;
mod release;

pub use install::{download, install, Download, Installed};
pub use release::{check, platform_asset, select_update, Release, ReleaseAsset, Update};

/// The GitHub repository releases are published to.
pub const REPOSITORY: &str = "Oluwasetemi/vassl-tools";

/// Points update checks at another release feed (a URL returning GitHub's releases JSON).
/// Debug builds only check for updates when this is set, so a developer's build never
/// replaces itself.
pub const FEED_ENV: &str = "VASSL_UPDATE_FEED";

/// Where update checks look, or `None` when this build should not update itself.
pub fn feed_url() -> Option<String> {
    if cfg!(debug_assertions) {
        if let Some(feed) = std::env::var_os(FEED_ENV).filter(|value| !value.is_empty()) {
            return Some(feed.to_string_lossy().into_owned());
        }
        return None;
    }
    platform_asset()?;
    Some(format!(
        "https://api.github.com/repos/{REPOSITORY}/releases?per_page=30"
    ))
}

fn agent(current: &semver::Version) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(&format!("VASSL-Tools-Updater/{current}"))
        .timeout_connect(std::time::Duration::from_secs(15))
        .timeout_read(std::time::Duration::from_secs(30))
        .timeout_write(std::time::Duration::from_secs(30))
        .build()
}
