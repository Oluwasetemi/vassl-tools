//! Windows builds get the app icon and version details embedded in the executable.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Fail the build early, on every platform, if the scheme ever stops ordering releases.
    assert!(windows_version("0.2.0-beta.3") > windows_version("0.2.0-beta.2"));
    assert!(windows_version("0.2.0") > windows_version("0.2.0-rc.1"));
    assert!(windows_version("0.2.1-alpha.1") > windows_version("0.2.0"));
    assert_eq!(
        windows_version("0.2.0+build.1"),
        windows_version("0.2.0")
    );
    #[cfg(windows)]
    windows_resources();
}

/// The Windows version for a Cargo version, as `(major, minor, build, 0)`.
///
/// Windows Installer compares only the first three numbers, so the pre-release stage must live in
/// the third or one beta could silently replace a newer one, or a beta replace the stable
/// release. The third number is `patch × 1000 + stage`: alpha 100+N, beta 400+N, rc 700+N,
/// stable 999 (N up to 299). That keeps every release ordered, for patch versions up to 64
/// (the MSI limit is 65535).
#[cfg_attr(not(windows), allow(dead_code))]
fn windows_version(version: &str) -> (u64, u64, u64) {
    let version = version.split_once('+').map_or(version, |(core, _)| core);
    let (release, pre) = version.split_once('-').unwrap_or((version, ""));
    let mut parts = release
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0));
    let (major, minor, patch) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let stage = if pre.is_empty() {
        999
    } else {
        let (stage, number) = pre.split_once('.').unwrap_or((pre, "0"));
        let number = number.parse::<u64>().unwrap_or(0).min(299);
        match stage {
            "alpha" => 100 + number,
            "beta" => 400 + number,
            "rc" | "preview" => 700 + number,
            _ => number.min(99),
        }
    };
    assert!(
        patch <= 64,
        "patch {patch} does not fit the Windows Installer version scheme"
    );
    (major, minor, patch * 1000 + stage)
}

#[cfg(windows)]
fn windows_resources() {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let (major, minor, build) = windows_version(&version);
    // The MSI's ProductVersion is bound to this file version (see wix/main.wxs).
    let packed = (major << 48) | (minor << 32) | (build << 16);

    let mut resource = winres::WindowsResource::new();
    resource
        .set_icon("assets/icons/vassl-tools.ico")
        .set("ProductName", "VASSL Tools")
        .set("FileDescription", "VASSL Tools")
        .set("CompanyName", "Video Access Security Solutions Ltd.")
        .set(
            "LegalCopyright",
            "Copyright \u{a9} 2026 Video Access Security Solutions Ltd.",
        )
        .set_version_info(winres::VersionInfo::FILEVERSION, packed)
        .set_version_info(winres::VersionInfo::PRODUCTVERSION, packed);
    resource
        .compile()
        .expect("failed to embed Windows resources");
    println!("cargo:rerun-if-changed=assets/icons/vassl-tools.ico");
}
