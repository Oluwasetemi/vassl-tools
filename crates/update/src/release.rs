use anyhow::{Context as _, Result};
use semver::Version;
use serde::Deserialize;

/// A release as GitHub's API describes it; unknown fields are ignored.
#[derive(Clone, Debug, Deserialize)]
pub struct Release {
    pub tag_name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub html_url: Option<String>,
    #[serde(default)]
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// A newer build for this platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    pub asset_name: String,
    pub download_url: String,
    pub size: u64,
    /// Where the archive's SHA-256 checksum is published; required before any install.
    pub checksum_url: String,
    /// The release notes, as written on GitHub.
    pub notes: String,
    pub page_url: Option<String>,
}

/// The archive this platform installs from, as named by the release workflow.
pub fn platform_asset() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("VASSL-macos-arm64.zip")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("VASSL-macos-x86_64.zip")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        // The MSI installs per machine under Program Files, which the app itself cannot write
        // to, so Windows updates run the release's installer instead of swapping files.
        Some("VASSL-windows-x86_64.msi")
    } else {
        None
    }
}

/// Asks `feed` for releases and returns the newest one this build should move to.
pub fn check(feed: &str, current: &Version) -> Result<Option<Update>> {
    let Some(asset) = platform_asset() else {
        return Ok(None);
    };
    let reply = crate::agent(current)
        .get(feed)
        .set("Accept", "application/vnd.github+json")
        .call()
        .context("Could not reach the update server")?
        .into_string()?;
    let releases: Vec<Release> =
        serde_json::from_str(&reply).context("The update server sent an unexpected reply")?;
    Ok(select_update(&releases, current, asset))
}

/// The newest release that is newer than `current`, on its channel, and has both `asset` and
/// its `.sha256` checksum asset.
///
/// Stable builds only move to stable releases. A pre-release build (`1.2.0-beta.3`) also takes
/// pre-releases of its own kind (`beta`), and any newer stable release.
pub fn select_update(releases: &[Release], current: &Version, asset: &str) -> Option<Update> {
    let checksum_name = format!("{asset}.sha256");
    releases
        .iter()
        .filter(|release| !release.draft)
        .filter_map(|release| {
            let tag = release.tag_name.trim_start_matches('v');
            let version = Version::parse(tag).ok()?;
            let file = release.assets.iter().find(|a| a.name == asset)?;
            let checksum = release.assets.iter().find(|a| a.name == checksum_name)?;
            (version > *current && on_channel(current, &version))
                .then_some((version, release, file, checksum))
        })
        .max_by(|(a, ..), (b, ..)| a.cmp(b))
        .map(|(version, release, file, checksum)| Update {
            version,
            asset_name: file.name.clone(),
            download_url: file.browser_download_url.clone(),
            size: file.size,
            checksum_url: checksum.browser_download_url.clone(),
            notes: release.body.clone().unwrap_or_default(),
            page_url: release.html_url.clone(),
        })
}

fn on_channel(current: &Version, candidate: &Version) -> bool {
    candidate.pre.is_empty()
        || channel(current).is_some_and(|ours| channel(candidate) == Some(ours))
}

/// `beta` for `1.2.0-beta.3`; `None` for a stable version.
fn channel(version: &Version) -> Option<&str> {
    (!version.pre.is_empty()).then(|| version.pre.as_str().split('.').next().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASSET: &str = "VASSL-macos-arm64.zip";

    fn release(tag: &str, assets: &[&str]) -> Release {
        Release {
            tag_name: tag.into(),
            draft: false,
            body: Some(format!("Notes for {tag}")),
            html_url: None,
            assets: assets
                .iter()
                .map(|name| ReleaseAsset {
                    name: (*name).into(),
                    browser_download_url: format!("https://example.test/{tag}/{name}"),
                    size: 10,
                })
                .collect(),
        }
    }

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    fn with_checksum(tag: &str) -> Release {
        release(tag, &[ASSET, "VASSL-macos-arm64.zip.sha256"])
    }

    #[test]
    fn picks_the_newest_release_with_this_platforms_archive() {
        let releases = [
            with_checksum("v0.2.0"),
            release(
                "v0.4.0",
                &[
                    "VASSL-windows-x86_64.zip",
                    "VASSL-windows-x86_64.zip.sha256",
                ],
            ),
            with_checksum("v0.3.0"),
        ];
        let update = select_update(&releases, &v("0.1.0"), ASSET).unwrap();
        assert_eq!(update.version, v("0.3.0"));
        assert_eq!(update.notes, "Notes for v0.3.0");
        assert_eq!(
            update.checksum_url,
            "https://example.test/v0.3.0/VASSL-macos-arm64.zip.sha256"
        );
    }

    #[test]
    fn nothing_when_already_current() {
        let releases = [with_checksum("v0.1.0"), with_checksum("v0.0.9")];
        assert_eq!(select_update(&releases, &v("0.1.0"), ASSET), None);
    }

    #[test]
    fn skips_drafts_and_unparsable_tags() {
        let mut draft = with_checksum("v9.0.0");
        draft.draft = true;
        let releases = [draft, with_checksum("nightly")];
        assert_eq!(select_update(&releases, &v("0.1.0"), ASSET), None);
    }

    #[test]
    fn stable_builds_ignore_pre_releases() {
        let releases = [with_checksum("v0.3.0-beta.1"), with_checksum("v0.2.0")];
        let update = select_update(&releases, &v("0.1.0"), ASSET).unwrap();
        assert_eq!(update.version, v("0.2.0"));
    }

    #[test]
    fn pre_release_builds_follow_their_channel_and_stable() {
        let releases = [
            with_checksum("v0.3.0-alpha.1"),
            with_checksum("v0.2.0-beta.4"),
        ];
        let current = v("0.2.0-beta.2");
        assert_eq!(
            select_update(&releases, &current, ASSET).unwrap().version,
            v("0.2.0-beta.4")
        );
        let with_stable = [with_checksum("v0.2.0"), with_checksum("v0.2.0-beta.4")];
        assert_eq!(
            select_update(&with_stable, &current, ASSET)
                .unwrap()
                .version,
            v("0.2.0")
        );
    }

    #[test]
    fn ignores_releases_without_a_checksum_asset_including_legacy_v1() {
        // Real predecessor release shape (v1.0.0) ships platform zips without .sha256 assets.
        let legacy_json = r#"[{"tag_name":"v1.0.0","draft":false,"prerelease":false,"body":null,
            "assets":[{"name":"VASSL-macos-arm64.zip","browser_download_url":"https://x/a.zip",
            "size":11034992,"content_type":"application/zip"}]}]"#;
        let releases: Vec<Release> = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(select_update(&releases, &v("0.1.0"), ASSET), None);
    }

    #[test]
    fn reads_githubs_release_json() {
        let json = r#"[{"tag_name":"v1.0.0","draft":false,"prerelease":false,"body":null,
            "assets":[
                {"name":"VASSL-macos-arm64.zip","browser_download_url":"https://x/a.zip",
                 "size":42,"content_type":"application/zip"},
                {"name":"VASSL-macos-arm64.zip.sha256","browser_download_url":"https://x/a.zip.sha256",
                 "size":84,"content_type":"text/plain"}
            ]}]"#;
        let releases: Vec<Release> = serde_json::from_str(json).unwrap();
        let update = select_update(&releases, &v("0.1.0"), ASSET).unwrap();
        assert_eq!(update.size, 42);
        assert_eq!(update.notes, "");
    }
}
