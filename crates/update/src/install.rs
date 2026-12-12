use std::fs::{self, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context as _, Result};
use semver::Version;
use sha2::{Digest as _, Sha256};

use crate::Update;

pub const EXPECTED_BUNDLE_ID: &str = "dev.oluwasetemi.vassl-tools";
const DOWNLOAD_SIZE_MARGIN: u64 = 16 * 1024 * 1024;
const DEFAULT_MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;
const MAX_DOWNLOAD_DURATION: Duration = Duration::from_secs(300);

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
/// checks it against the mandatory published SHA-256 checksum.
pub fn download(update: &Update, current: &Version, progress: &dyn Fn(u8)) -> Result<Download> {
    let dir = cache_dir().join(update.version.to_string());
    fs::create_dir_all(&dir).with_context(|| format!("Could not create {}", dir.display()))?;
    let archive = dir.join(&update.asset_name);
    let agent = crate::agent(current);
    let max_bytes = if update.size > 0 {
        update.size.saturating_add(DOWNLOAD_SIZE_MARGIN)
    } else {
        DEFAULT_MAX_DOWNLOAD_BYTES
    };

    let response = agent
        .get(&update.download_url)
        .call()
        .context("The download could not start")?;
    let total = response
        .header("Content-Length")
        .and_then(|value| value.parse::<u64>().ok())
        .or((update.size > 0).then_some(update.size));
    if let Some(content_len) = total {
        ensure!(
            content_len <= max_bytes,
            "The update download ({content_len} bytes) exceeds the expected size limit ({max_bytes} bytes)"
        );
    }
    let partial = archive.with_extension("part");
    let mut file = fs::File::create(&partial)?;
    let mut hasher = Sha256::new();
    let mut reader = response.into_reader();
    let mut buffer = vec![0; 64 * 1024];
    let mut received = 0u64;
    let started = Instant::now();
    loop {
        if started.elapsed() > MAX_DOWNLOAD_DURATION {
            drop(file);
            let _ = fs::remove_file(&partial);
            bail!("The download timed out");
        }
        let read = match reader.read(&mut buffer) {
            Ok(read) => read,
            Err(err) => {
                drop(file);
                let _ = fs::remove_file(&partial);
                return Err(err).context("The download was interrupted");
            }
        };
        if read == 0 {
            break;
        }
        received = received.saturating_add(read as u64);
        if received > max_bytes {
            drop(file);
            let _ = fs::remove_file(&partial);
            bail!("The update download exceeded its expected size limit");
        }
        file.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
        if let Some(total) = total.filter(|total| *total > 0) {
            progress(percent(received, total));
        }
    }
    file.sync_all()?;
    drop(file);

    let published = match agent.get(&update.checksum_url).call() {
        Ok(resp) => resp.into_string()?,
        Err(err) => {
            let _ = fs::remove_file(&partial);
            return Err(err).context("Could not fetch the update's checksum");
        }
    };
    if let Err(err) = verify_checksum(&published, &hasher.finalize()) {
        let _ = fs::remove_file(&partial);
        return Err(err);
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

/// What the app should do once an update is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installed {
    /// The new build is in place: start it from this path.
    Restart(PathBuf),
    /// Windows Installer is applying the update and starts the app again when it is done; quit
    /// now so it can replace the program.
    HandedOff,
}

/// Installs a downloaded update for `running_exe`.
///
/// A zip is unpacked, its identity, version and signature are checked, and it is swapped in
/// place of the running app. An `.msi` is handed to Windows Installer, which asks for
/// permission to change Program Files and keeps the install's uninstall and repair records
/// correct.
pub fn install(
    archive: &Path,
    running_exe: &Path,
    expected_version: &Version,
) -> Result<Installed> {
    if archive
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("msi"))
    {
        ensure!(
            archive.is_file(),
            "The downloaded installer is missing: {}",
            archive.display()
        );
        run_windows_installer(archive, running_exe)?;
        return Ok(Installed::HandedOff);
    }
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
        replace_app_bundle(&staging, running_exe, expected_version)
    };
    // Unpacked copies are large; the archive can go once it is installed.
    let _ = fs::remove_dir_all(&staging);
    if restart.is_ok() {
        let _ = fs::remove_file(archive);
    }
    restart.map(Installed::Restart)
}

/// PowerShell helper that waits for the running app PID to exit (aborting if it never exited
/// so `msiexec` never races with a held database lock), runs `msiexec` quietly, deletes the
/// downloaded `.msi` only on success (0 or 3010 reboot-required), and restarts the app even if the
/// installer was cancelled or failed. Paths and PID travel through environment variables so special
/// characters or `%VAR%` sequences in Windows paths are never re-interpreted by a shell.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
const WINDOWS_INSTALLER_SCRIPT: &str = "\
$pidVal = [int]$env:VASSL_UPDATE_PID; \
if ($pidVal -gt 0) { \
    Wait-Process -Id $pidVal -Timeout 30 -ErrorAction SilentlyContinue; \
    if (Get-Process -Id $pidVal -ErrorAction SilentlyContinue) { exit 1 } \
}; \
$msi = $env:VASSL_UPDATE_MSI; \
$exe = $env:VASSL_UPDATE_EXE; \
$p = $null; \
try { \
    $p = Start-Process -FilePath 'msiexec.exe' -ArgumentList ('/i \"' + $msi + '\" /passive /norestart') -Wait -PassThru \
} catch { $p = $null }; \
if ($p -and ($p.ExitCode -eq 0 -or $p.ExitCode -eq 3010)) { \
    Remove-Item -LiteralPath $msi -Force -ErrorAction SilentlyContinue \
}; \
if (Test-Path -LiteralPath $exe) { Start-Process -FilePath $exe }";

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn powershell_executable(system_root: Option<&std::ffi::OsStr>) -> PathBuf {
    match system_root.filter(|root| !root.is_empty()) {
        Some(root) => PathBuf::from(root)
            .join("System32")
            .join("WindowsPowerShell")
            .join("v1.0")
            .join("powershell.exe"),
        None => PathBuf::from("powershell.exe"),
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn windows_installer_command(msi: &Path, exe: &Path, pid: u32) -> std::process::Command {
    windows_installer_command_with_root(msi, exe, pid, std::env::var_os("SystemRoot").as_deref())
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn windows_installer_command_with_root(
    msi: &Path,
    exe: &Path,
    pid: u32,
    system_root: Option<&std::ffi::OsStr>,
) -> std::process::Command {
    let mut cmd = std::process::Command::new(powershell_executable(system_root));
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-Command",
        WINDOWS_INSTALLER_SCRIPT,
    ])
    .env("VASSL_UPDATE_PID", pid.to_string())
    .env("VASSL_UPDATE_MSI", msi)
    .env("VASSL_UPDATE_EXE", exe);
    cmd
}

#[cfg(target_os = "windows")]
fn run_windows_installer(msi: &Path, running_exe: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    windows_installer_command(msi, running_exe, std::process::id())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .context("Could not start Windows Installer")?;
    Ok(())
}

#[cfg(not(target_os = "windows"))]
fn run_windows_installer(_msi: &Path, _running_exe: &Path) -> Result<()> {
    bail!("Windows installer updates can only be applied on Windows")
}

/// Swaps the `.app` bundle that holds `running_exe` for the one in `unpacked`.
///
/// The new bundle is validated and copied next to the old one first, so the final step is two
/// renames on the same volume, and a failure before then leaves the installed app untouched.
fn replace_app_bundle(
    unpacked: &Path,
    running_exe: &Path,
    expected_version: &Version,
) -> Result<PathBuf> {
    let installed = running_exe
        .ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .context("Updates install only into an app bundle; this build is not running from one")?
        .to_path_buf();
    check_install_location_writable(&installed)?;

    let new_app = fs::read_dir(unpacked)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .context("The update does not contain an app")?;
    validate_staged_bundle(&installed, &new_app, expected_version)?;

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

fn check_install_location_writable(installed: &Path) -> Result<()> {
    let text = installed.to_string_lossy();
    if text.contains("/AppTranslocation/") || text.starts_with("/Volumes/") {
        bail!(
            "VASSL Tools is running from a read-only or translocated location ({}). \
             Move VASSL Tools.app to /Applications before updating.",
            installed.display()
        );
    }
    let parent = installed
        .parent()
        .context("The app bundle has no parent folder")?;
    let probe = parent.join(format!(".vassl-update-check-{}", std::process::id()));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(_) => {
            let _ = fs::remove_file(&probe);
            Ok(())
        }
        Err(_) => bail!(
            "Cannot write to {} (move VASSL Tools.app to /Applications or check permissions before updating).",
            parent.display()
        ),
    }
}

fn validate_staged_bundle(
    installed: &Path,
    new_app: &Path,
    expected_version: &Version,
) -> Result<()> {
    let exe = new_app.join("Contents/MacOS/vassl-tools");
    ensure!(
        exe.is_file(),
        "The update bundle does not contain the VASSL Tools executable"
    );

    let plist_path = new_app.join("Contents/Info.plist");
    let plist = read_plist_text(&plist_path)?;
    let bundle_id = plist_string(&plist, "CFBundleIdentifier")
        .context("The update bundle is missing CFBundleIdentifier")?;
    ensure!(
        bundle_id == EXPECTED_BUNDLE_ID,
        "Refusing update with unexpected bundle identifier \"{bundle_id}\" (expected \"{EXPECTED_BUNDLE_ID}\")"
    );

    if let Some(full) = plist_string(&plist, "VASSLFullVersion") {
        let parsed = Version::parse(&full)
            .with_context(|| format!("Invalid VASSLFullVersion \"{full}\" in update bundle"))?;
        ensure!(
            parsed == *expected_version,
            "Refusing update: bundle version {parsed} does not match expected version {expected_version}"
        );
    } else {
        let short = plist_string(&plist, "CFBundleShortVersionString")
            .context("The update bundle is missing CFBundleShortVersionString")?;
        let expected_base = format!(
            "{}.{}.{}",
            expected_version.major, expected_version.minor, expected_version.patch
        );
        let matches = short == expected_version.to_string()
            || (!expected_version.pre.is_empty() && short == expected_base);
        ensure!(
            matches,
            "Refusing update: bundle version \"{short}\" does not match expected version {expected_version}"
        );
    }

    verify_macos_code_signature(installed, new_app)?;
    Ok(())
}

fn read_plist_text(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(_) => {
            #[cfg(target_os = "macos")]
            {
                let output = std::process::Command::new("plutil")
                    .args(["-convert", "xml1", "-o", "-"])
                    .arg(path)
                    .output()
                    .with_context(|| format!("Could not read {}", path.display()))?;
                ensure!(
                    output.status.success(),
                    "Could not parse {}",
                    path.display()
                );
                String::from_utf8(output.stdout).context("Info.plist is not UTF-8 XML")
            }
            #[cfg(not(target_os = "macos"))]
            {
                fs::read_to_string(path)
                    .with_context(|| format!("Could not read {}", path.display()))
            }
        }
    }
}

fn plist_string(xml: &str, key: &str) -> Option<String> {
    let needle = format!("<key>{key}</key>");
    let start = xml.find(&needle)? + needle.len();
    let rest = xml[start..].trim_start();
    let after_open = rest.strip_prefix("<string>")?;
    let end = after_open.find("</string>")?;
    Some(after_open[..end].trim().to_owned())
}

#[cfg(target_os = "macos")]
fn verify_macos_code_signature(installed: &Path, new_app: &Path) -> Result<()> {
    use std::process::Command;

    let installed_signed = Command::new("codesign")
        .arg("--verify")
        .arg(installed)
        .output()
        .is_ok_and(|output| output.status.success());
    if !installed_signed {
        return Ok(());
    }
    let verify_new = Command::new("codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(new_app)
        .output()
        .context("Could not run codesign verification")?;
    ensure!(
        verify_new.status.success(),
        "Update code signature verification failed: {}",
        String::from_utf8_lossy(&verify_new.stderr).trim()
    );

    let installed_team = codesign_team_id(installed)?;
    let new_team = codesign_team_id(new_app)?;
    if installed_team != "not set" {
        ensure!(
            installed_team == new_team,
            "Update Team ID \"{new_team}\" does not match installed Team ID \"{installed_team}\""
        );
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn codesign_team_id(bundle: &Path) -> Result<String> {
    let output = std::process::Command::new("codesign")
        .args(["-dvv"])
        .arg(bundle)
        .output()
        .with_context(|| format!("Could not inspect signature of {}", bundle.display()))?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    stderr
        .lines()
        .find_map(|line| line.strip_prefix("TeamIdentifier="))
        .map(|id| id.trim().to_owned())
        .with_context(|| {
            format!(
                "Missing TeamIdentifier in signature of {}",
                bundle.display()
            )
        })
}

#[cfg(not(target_os = "macos"))]
fn verify_macos_code_signature(_installed: &Path, _new_app: &Path) -> Result<()> {
    Ok(())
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
    fn windows_installer_command_installs_quietly_then_restarts() {
        let msi = Path::new(
            r"C:\Users\Ana %TEMP% & Co\AppData\Local\VASSL\updates\0.2.0\VASSL-windows-x86_64.msi",
        );
        let exe = Path::new(r"C:\Program Files\VASSL Tools\vassl-tools.exe");
        let cmd = windows_installer_command_with_root(
            msi,
            exe,
            4242,
            Some(std::ffi::OsStr::new(r"C:\Windows")),
        );
        assert_eq!(
            cmd.get_program(),
            Path::new(r"C:\Windows")
                .join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe")
                .as_os_str()
        );
        assert_eq!(
            powershell_executable(None),
            PathBuf::from("powershell.exe")
        );
        let args: Vec<_> = cmd
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            vec![
                "-NoProfile",
                "-NonInteractive",
                "-WindowStyle",
                "Hidden",
                "-Command",
                WINDOWS_INSTALLER_SCRIPT,
            ]
        );
        assert!(WINDOWS_INSTALLER_SCRIPT.contains("Wait-Process"));
        assert!(WINDOWS_INSTALLER_SCRIPT.contains("Get-Process -Id $pidVal"));
        assert!(WINDOWS_INSTALLER_SCRIPT.contains("try {"));
        assert!(WINDOWS_INSTALLER_SCRIPT.contains("msiexec.exe"));
        assert!(WINDOWS_INSTALLER_SCRIPT.contains("3010"));
        assert!(WINDOWS_INSTALLER_SCRIPT.contains("Remove-Item"));
        // Restart runs after the exit-code check so declined UAC/failed installs still relaunch.
        assert!(
            WINDOWS_INSTALLER_SCRIPT.find("Remove-Item").unwrap()
                < WINDOWS_INSTALLER_SCRIPT
                    .find("Start-Process -FilePath $exe")
                    .unwrap()
        );
        let envs: std::collections::HashMap<_, _> = cmd
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_os_string(), v?.to_os_string())))
            .collect();
        assert_eq!(
            envs.get(std::ffi::OsStr::new("VASSL_UPDATE_PID"))
                .map(|v| v.as_os_str()),
            Some(std::ffi::OsStr::new("4242"))
        );
        assert_eq!(
            envs.get(std::ffi::OsStr::new("VASSL_UPDATE_MSI"))
                .map(|v| v.as_os_str()),
            Some(msi.as_os_str())
        );
        assert_eq!(
            envs.get(std::ffi::OsStr::new("VASSL_UPDATE_EXE"))
                .map(|v| v.as_os_str()),
            Some(exe.as_os_str())
        );
    }

    #[test]
    fn install_rejects_missing_msi() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing.msi");
        let err = install(
            &missing,
            &dir.path().join("vassl-tools.exe"),
            &Version::new(0, 2, 0),
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("missing"), "{err:#}");
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn an_msi_is_only_installed_on_windows() {
        let dir = tempfile::tempdir().unwrap();
        let msi = dir.path().join("VASSL-windows-x86_64.msi");
        fs::write(&msi, b"not really an msi").unwrap();
        let err = install(
            &msi,
            &dir.path().join("vassl-tools"),
            &Version::new(0, 2, 0),
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("only be applied on Windows"));
        assert!(msi.exists(), "a refused installer is left alone");
    }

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
        write_app_with(root, marker, EXPECTED_BUNDLE_ID, "0.2.0")
    }

    fn write_app_with(root: &Path, marker: &str, bundle_id: &str, version: &str) -> PathBuf {
        let app = root.join("VASSL Tools.app");
        let macos = app.join("Contents/MacOS");
        fs::create_dir_all(&macos).unwrap();
        fs::write(macos.join("vassl-tools"), marker).unwrap();
        let short = version.split('-').next().unwrap_or(version);
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <plist version=\"1.0\"><dict>\n\
             <key>CFBundleIdentifier</key><string>{bundle_id}</string>\n\
             <key>CFBundleShortVersionString</key><string>{short}</string>\n\
             <key>VASSLFullVersion</key><string>{version}</string>\n\
             </dict></plist>\n"
        );
        fs::write(app.join("Contents/Info.plist"), plist).unwrap();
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

        let restart = install(&archive, &running, &Version::new(0, 2, 0)).unwrap();
        assert_eq!(restart, Installed::Restart(installed.clone()));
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
        let err = replace_app_bundle(
            &unpacked,
            &dir.path().join("target/debug/vassl-tools"),
            &Version::new(0, 2, 0),
        )
        .unwrap_err();
        assert!(err.to_string().contains("app bundle"));
    }

    #[test]
    fn rejects_bundle_with_wrong_identifier() {
        let dir = tempfile::tempdir().unwrap();
        let installed = write_app(&dir.path().join("Applications"), "old");
        let running = installed.join("Contents/MacOS/vassl-tools");
        let unpacked = dir.path().join("unpacked");
        write_app_with(&unpacked, "legacy", "com.kamalu.vassl", "1.0.0");

        let err = replace_app_bundle(&unpacked, &running, &Version::new(1, 0, 0)).unwrap_err();
        assert!(err.to_string().contains("bundle identifier"), "{err:#}");
        assert_eq!(fs::read_to_string(&running).unwrap(), "old");
    }

    #[test]
    fn rejects_bundle_with_mismatched_version() {
        let dir = tempfile::tempdir().unwrap();
        let installed = write_app(&dir.path().join("Applications"), "old");
        let running = installed.join("Contents/MacOS/vassl-tools");
        let unpacked = dir.path().join("unpacked");
        write_app_with(&unpacked, "new", EXPECTED_BUNDLE_ID, "0.1.0");

        let err = replace_app_bundle(&unpacked, &running, &Version::new(0, 2, 0)).unwrap_err();
        assert!(err.to_string().contains("version"), "{err:#}");
        assert_eq!(fs::read_to_string(&running).unwrap(), "old");
    }

    #[test]
    fn rejects_translocated_install_path_with_clear_message() {
        let dir = tempfile::tempdir().unwrap();
        let unpacked = dir.path().join("unpacked");
        write_app(&unpacked, "new");
        let translocated = PathBuf::from(
            "/private/var/folders/xx/AppTranslocation/1234/d/VASSL Tools.app/Contents/MacOS/vassl-tools",
        );
        let err = replace_app_bundle(&unpacked, &translocated, &Version::new(0, 2, 0)).unwrap_err();
        assert!(err.to_string().contains("/Applications"), "{err:#}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn rejects_unsigned_update_over_signed_installed_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let installed = write_app(&dir.path().join("Applications"), "old");
        fs::copy(
            std::env::current_exe().unwrap(),
            installed.join("Contents/MacOS/vassl-tools"),
        )
        .unwrap();
        let sign = std::process::Command::new("codesign")
            .args(["--force", "--sign", "-"])
            .arg(&installed)
            .output()
            .unwrap();
        assert!(
            sign.status.success(),
            "codesign failed: {}",
            String::from_utf8_lossy(&sign.stderr)
        );

        let running = installed.join("Contents/MacOS/vassl-tools");
        let unpacked = dir.path().join("unpacked");
        write_app(&unpacked, "unsigned-new");

        let err = replace_app_bundle(&unpacked, &running, &Version::new(0, 2, 0)).unwrap_err();
        assert!(err.to_string().contains("signature"), "{err:#}");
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
