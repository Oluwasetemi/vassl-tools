use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context as _, Result};
use semver::Version;
use sha2::{Digest as _, Sha256};

use crate::Update;

/// A downloaded, verified update archive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub version: Version,
    pub archive: PathBuf,
}

/// The folder downloads and unpacked updates are kept in.
fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("VASSL")
        .join("updates")
}

/// Downloads `update`'s archive, calling `progress` with a percentage as it arrives, and
/// checks it against the published checksum when there is one.
pub fn download(update: &Update, current: &Version, progress: &dyn Fn(u8)) -> Result<Download> {
    let dir = cache_dir().join(update.version.to_string());
    fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let archive = dir.join(&update.asset_name);
    let agent = crate::agent(current);

    let response = agent
        .get(&update.download_url)
        .call()
        .context("The download could not start")?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .or((update.size > 0).then_some(update.size));
    let partial = archive.with_extension("part");
    let mut file = fs::File::create(&partial)?;
    let mut hasher = Sha256::new();
    let mut reader = response.into_reader();
    let mut buffer = vec![0; 64 * 1024];
    let mut received = 0u64;
    loop {
        let read = reader
            .read(&mut buffer)
            .context("The download was interrupted")?;
        if read == 0 {
            break;
        }
        file.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
        received += read as u64;
        if let Some(total) = total.filter(|total| *total > 0) {
            progress(percent(received, total));
        }
    }
    file.sync_all()?;
    drop(file);

    if let Some(url) = &update.checksum_url {
        let published = agent
            .get(url)
            .call()
            .context("Could not fetch the update's checksum")?
            .into_string()?;
        if let Err(err) = verify_checksum(&published, &hasher.finalize()) {
            let _ = fs::remove_file(&partial);
            return Err(err);
        }
    }
    fs::rename(&partial, &archive)?;
    progress(100);
    Ok(Download {
        version: update.version.clone(),
        archive,
    })
}

fn percent(received: u64, total: u64) -> u8 {
    // Hold at 99 until the file is complete and checked.
    u8::try_from((received.saturating_mul(99) / total).min(99)).unwrap_or(99)
}

/// Compares a `sha256sum`-style line (`<hex>  <file>`, or the bare hex) with `actual`.
fn verify_checksum(published: &str, actual: &[u8]) -> Result<()> {
    let expected = published
        .split_whitespace()
        .next()
        .context("The published checksum is empty")?
        .to_ascii_lowercase();
    let actual: String = actual.iter().map(|byte| format!("{byte:02x}")).collect();
    ensure!(
        expected == actual,
        "The download is damaged (checksum mismatch); try again"
    );
    Ok(())
}

/// Unpacks `archive` and puts it in place of the running app, `running_exe`.
/// Returns the path to start again with.
pub fn install(archive: &Path, running_exe: &Path) -> Result<PathBuf> {
    let staging = archive
        .parent()
        .context("The update has no folder")?
        .join("unpacked");
    if staging.exists() {
        fs::remove_dir_all(&staging)?;
    }
    fs::create_dir_all(&staging)?;
    let file = fs::File::open(archive)?;
    zip::ZipArchive::new(file)
        .context("The update archive is not a zip file")?
        .extract(&staging)
        .context("Could not unpack the update")?;

    let restart = if cfg!(target_os = "windows") {
        replace_executable(&staging, running_exe)
    } else {
        replace_app_bundle(&staging, running_exe)
    };
    // Unpacked copies are large; the archive can go once it is installed.
    let _ = fs::remove_dir_all(&staging);
    if restart.is_ok() {
        let _ = fs::remove_file(archive);
    }
    restart
}

/// Swaps the `.app` bundle that holds `running_exe` for the one in `unpacked`.
///
/// The new bundle is copied next to the old one first, so the final step is two renames on
/// the same volume, and a failure before then leaves the installed app untouched.
fn replace_app_bundle(unpacked: &Path, running_exe: &Path) -> Result<PathBuf> {
    let installed = running_exe
        .ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .context("Updates install only into an app bundle; this build is not running from one")?
        .to_path_buf();
    let new_app = fs::read_dir(unpacked)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .context("The update does not contain an app")?;

    let incoming = sibling(&installed, "new");
    let outgoing = sibling(&installed, "old");
    for leftover in [&incoming, &outgoing] {
        if leftover.exists() {
            fs::remove_dir_all(leftover)?;
        }
    }
    copy_tree(&new_app, &incoming)
        .with_context(|| format!("Could not copy the update next to {}", installed.display()))?;
    fs::rename(&installed, &outgoing)?;
    if let Err(err) = fs::rename(&incoming, &installed) {
        // Put the old app back so there is still something to open.
        fs::rename(&outgoing, &installed)?;
        return Err(err).context("Could not move the update into place");
    }
    let _ = fs::remove_dir_all(&outgoing);
    Ok(installed)
}

/// Swaps `running_exe` for the executable in `unpacked` (Windows lets a running program be
/// renamed, not overwritten).
fn replace_executable(unpacked: &Path, running_exe: &Path) -> Result<PathBuf> {
    let name = running_exe
        .file_name()
        .context("The running program has no file name")?;
    let new_exe = [unpacked.join(name), unpacked.join("vassl-tools.exe")]
        .into_iter()
        .find(|path| path.is_file())
        .context("The update does not contain the program")?;
    let incoming = running_exe.with_extension("exe.new");
    let outgoing = running_exe.with_extension("exe.old");
    let _ = fs::remove_file(&incoming);
    let _ = fs::remove_file(&outgoing);
    fs::copy(&new_exe, &incoming)?;
    fs::rename(running_exe, &outgoing)?;
    if let Err(err) = fs::rename(&incoming, running_exe) {
        fs::rename(&outgoing, running_exe)?;
        return Err(err).context("Could not move the update into place");
    }
    Ok(running_exe.to_path_buf())
}

/// `VASSL Tools.app` → `VASSL Tools.app.<suffix>` in the same folder.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".");
    name.push(suffix);
    path.with_file_name(name)
}

/// Copies a directory tree, keeping symbolic links as links (app bundles rely on them).
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            copy_link(&entry.path(), &target)?;
        } else if kind.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

#[cfg(not(unix))]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_accepts_sha256sum_lines_and_rejects_others() {
        let digest = Sha256::digest(b"hello");
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        verify_checksum(&format!("{hex}  VASSL.zip\n"), &digest).unwrap();
        verify_checksum(&hex.to_uppercase(), &digest).unwrap();
        assert!(verify_checksum(&"0".repeat(64), &digest).is_err());
        assert!(verify_checksum("", &digest).is_err());
    }

    #[test]
    fn progress_holds_below_complete() {
        assert_eq!(percent(0, 100), 0);
        assert_eq!(percent(50, 100), 49);
        assert_eq!(percent(100, 100), 99);
        assert_eq!(percent(500, 100), 99);
    }

    fn write_app(root: &Path, marker: &str) -> PathBuf {
        let app = root.join("VASSL Tools.app");
        let macos = app.join("Contents/MacOS");
        fs::create_dir_all(&macos).unwrap();
        fs::write(macos.join("vassl-tools"), marker).unwrap();
        app
    }

    #[cfg(unix)]
    #[test]
    fn installs_a_zipped_app_over_the_running_one() {
        let dir = tempfile::tempdir().unwrap();

        // The app as installed, with the program that is "running".
        let installed_root = dir.path().join("Applications");
        let installed = write_app(&installed_root, "old");
        let running = installed.join("Contents/MacOS/vassl-tools");

        // A release archive holding a newer app with a symlink inside.
        let build = dir.path().join("build");
        let new_app = write_app(&build, "new");
        std::os::unix::fs::symlink("MacOS", new_app.join("Contents/Current")).unwrap();
        let archive = dir.path().join("cache/VASSL-macos-arm64.zip");
        fs::create_dir_all(archive.parent().unwrap()).unwrap();
        zip_tree(&build, &archive);

        let restart = install(&archive, &running).unwrap();
        assert_eq!(restart, installed);
        assert_eq!(fs::read_to_string(&running).unwrap(), "new");
        assert!(fs::symlink_metadata(installed.join("Contents/Current"))
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(!sibling(&installed, "old").exists());
        assert!(!archive.exists());
    }

    #[test]
    fn refuses_to_install_outside_an_app_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let unpacked = dir.path().join("unpacked");
        write_app(&unpacked, "new");
        let err = replace_app_bundle(&unpacked, &dir.path().join("target/debug/vassl-tools"))
            .unwrap_err();
        assert!(err.to_string().contains("app bundle"));
    }

    #[test]
    fn replaces_a_plain_executable() {
        let dir = tempfile::tempdir().unwrap();
        let unpacked = dir.path().join("unpacked");
        fs::create_dir_all(&unpacked).unwrap();
        fs::write(unpacked.join("vassl-tools.exe"), "new").unwrap();
        let running = dir.path().join("vassl-tools.exe");
        fs::write(&running, "old").unwrap();

        assert_eq!(replace_executable(&unpacked, &running).unwrap(), running);
        assert_eq!(fs::read_to_string(&running).unwrap(), "new");
        assert_eq!(
            fs::read_to_string(running.with_extension("exe.old")).unwrap(),
            "old"
        );
    }

    #[cfg(unix)]
    fn zip_tree(root: &Path, archive: &Path) {
        use zip::write::SimpleFileOptions;

        fn add(writer: &mut zip::ZipWriter<fs::File>, root: &Path, dir: &Path) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let name = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                let meta = fs::symlink_metadata(&path).unwrap();
                let options = SimpleFileOptions::default();
                if meta.file_type().is_symlink() {
                    let target = fs::read_link(&path).unwrap();
                    writer
                        .add_symlink(name, target.to_string_lossy(), options)
                        .unwrap();
                } else if meta.is_dir() {
                    writer.add_directory(format!("{name}/"), options).unwrap();
                    add(writer, root, &path);
                } else {
                    writer.start_file(name, options).unwrap();
                    writer.write_all(&fs::read(&path).unwrap()).unwrap();
                }
            }
        }

        let mut writer = zip::ZipWriter::new(fs::File::create(archive).unwrap());
        add(&mut writer, root, root);
        writer.finish().unwrap();
    }
}
