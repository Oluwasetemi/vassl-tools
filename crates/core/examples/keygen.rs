//! Makes license keys. An example, so it is never part of the app or its installers.
//!
//! `VASSL_SIGNING_SECRET` must hold the 64 hex digits the release builds are made with:
//!
//! ```sh
//! cargo run -p vassl-tools-core --example keygen -- pro never
//! cargo run -p vassl-tools-core --example keygen -- beta 2027-06-10
//! ```

use std::process::ExitCode;

use chrono::NaiveDate;
use vassl_tools_core::license::{generate_key, parse_secret, Edition};

const USAGE: &str = "Usage: keygen <alpha|beta|pro> <YYYY-MM-DD|never>";

fn run() -> Result<String, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [edition, expires] = args.as_slice() else {
        return Err(USAGE.into());
    };
    let edition = match edition.as_str() {
        "alpha" => Edition::Alpha,
        "beta" => Edition::Beta,
        "pro" => Edition::Pro,
        _ => return Err(USAGE.into()),
    };
    let expires = match expires.as_str() {
        "never" => None,
        date => Some(NaiveDate::parse_from_str(date, "%Y-%m-%d").map_err(|_| USAGE)?),
    };
    let secret = std::env::var("VASSL_SIGNING_SECRET")
        .ok()
        .and_then(|hex| parse_secret(&hex))
        .ok_or("Set VASSL_SIGNING_SECRET to the 64 hex digit signing secret.")?;
    Ok(generate_key(edition, expires, &secret))
}

fn main() -> ExitCode {
    match run() {
        Ok(key) => {
            println!("{key}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
