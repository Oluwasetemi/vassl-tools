//! Windows builds get the app icon and version details embedded in the executable.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    windows_resources();
}

/// Windows compares file versions as four numbers, so a pre-release such as `0.2.0-beta.3`
/// is encoded in the fourth: alpha 1000+N, beta 2000+N, rc 3000+N, stable 4000. Without it
/// every pre-release of a version looks the same and the MSI would not replace older builds.
#[cfg(windows)]
fn windows_resources() {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let (release, pre) = version.split_once('-').unwrap_or((&version, ""));
    let mut parts = release
        .split('.')
        .map(|part| part.parse::<u64>().unwrap_or(0));
    let (major, minor, patch) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let build = if pre.is_empty() {
        4000
    } else {
        let (stage, number) = pre.split_once('.').unwrap_or((pre, "0"));
        let number: u64 = number.parse().unwrap_or(0);
        match stage {
            "alpha" => 1000 + number,
            "beta" => 2000 + number,
            "rc" | "preview" => 3000 + number,
            _ => number,
        }
    };
    let packed = (major << 48) | (minor << 32) | (patch << 16) | build;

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
