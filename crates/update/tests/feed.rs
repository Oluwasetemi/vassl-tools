//! Checks and downloads against a local stand-in for GitHub's release feed.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::thread;

use semver::Version;
use sha2::{Digest as _, Sha256};
use vassl_tools_update::{check, download, platform_asset};

#[test]
fn finds_downloads_and_verifies_a_release() {
    let Some(asset) = platform_asset() else {
        return; // No release archive exists for this platform.
    };
    let archive = b"pretend this is a zipped app".to_vec();
    let digest: String = Sha256::digest(&archive)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let version = format!("99.0.{}", std::process::id());

    let routes = |base: &str| {
        let feed = format!(
            r#"[{{"tag_name":"v{version}","draft":false,"body":"Fixes",
                "assets":[{{"name":"{asset}","browser_download_url":"{base}/a.zip","size":{}}},
                          {{"name":"{asset}.sha256","browser_download_url":"{base}/a.zip.sha256"}}]}}]"#,
            archive.len()
        );
        vec![
            ("/releases".to_owned(), feed.into_bytes()),
            ("/a.zip".to_owned(), archive.clone()),
            (
                "/a.zip.sha256".to_owned(),
                format!("{digest}  {asset}\n").into_bytes(),
            ),
        ]
    };
    let base = serve_with(routes);

    let current = Version::new(0, 1, 0);
    let update = check(&format!("{base}/releases"), &current)
        .unwrap()
        .expect("a newer release");
    assert_eq!(update.version.to_string(), version);

    let seen = std::sync::Mutex::new(Vec::new());
    let downloaded = download(&update, &current, &|percent| {
        seen.lock().unwrap().push(percent)
    })
    .unwrap();
    assert_eq!(std::fs::read(&downloaded.archive).unwrap(), archive);
    assert_eq!(seen.lock().unwrap().last(), Some(&100));
    std::fs::remove_dir_all(downloaded.archive.parent().unwrap()).unwrap();
}

#[test]
fn rejects_a_damaged_download() {
    let Some(asset) = platform_asset() else {
        return;
    };
    let version = format!("98.0.{}", std::process::id());
    let base = serve_with(|base: &str| {
        let feed = format!(
            r#"[{{"tag_name":"v{version}","assets":[
                {{"name":"{asset}","browser_download_url":"{base}/a.zip"}},
                {{"name":"{asset}.sha256","browser_download_url":"{base}/a.zip.sha256"}}]}}]"#
        );
        vec![
            ("/releases".to_owned(), feed.into_bytes()),
            ("/a.zip".to_owned(), b"tampered".to_vec()),
            ("/a.zip.sha256".to_owned(), "0".repeat(64).into_bytes()),
        ]
    });
    let current = Version::new(0, 1, 0);
    let update = check(&format!("{base}/releases"), &current)
        .unwrap()
        .unwrap();
    let err = download(&update, &current, &|_| {}).unwrap_err();
    assert!(err.to_string().contains("checksum"));
    let folder = dirs::cache_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("VASSL/updates")
        .join(&version);
    let _ = std::fs::remove_dir_all(folder);
}

/// Serves `routes` (path → body) on a local port until the test ends and returns the base
/// URL. Bodies are built from that URL, since the feed links to the server's own files.
fn serve_with(routes: impl FnOnce(&str) -> Vec<(String, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes = routes(&base);
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            let path = request.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let (status, body) = routes
                .iter()
                .find(|(route, _)| *route == path)
                .map_or(("404 Not Found", Vec::new()), |(_, body)| {
                    ("200 OK", body.clone())
                });
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(&body).unwrap();
        }
    });
    base
}
