//! License keys and timed builds, in the previous app's format so its keys keep working.
//!
//! A key is `VASSL-XXXXX-XXXXX-XXXXX-XXXXX`: base32 of an edition byte, a three-byte expiry day
//! and the first eight bytes of their HMAC-SHA256 under the signing secret. Checking is offline.
//!
//! Both checks are switched on by the build, never at run time: a release build compiled with
//! `VASSL_SIGNING_SECRET` asks for a key, and one compiled with `VASSL_BUILD_EXPIRES` stops
//! working after that day. Debug builds and builds without the variables do neither, so local
//! work and tests are never held up.

use chrono::{Duration, NaiveDate};
use sha2::{Digest, Sha256};
use thiserror::Error;

/// The signing secret: 32 bytes, written as 64 hex digits.
pub type Secret = [u8; 32];

/// The expiry field of a key that never expires.
const NEVER: u32 = 0x00FF_FFFF;
const MAC_BYTES: usize = 8;
const KEY_BYTES: usize = 4 + MAC_BYTES;
/// Base32 characters in a key, without the prefix and dashes.
const KEY_CHARS: usize = 20;
const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Alpha,
    Beta,
    Pro,
}

impl Edition {
    const ALL: [Self; 3] = [Self::Alpha, Self::Beta, Self::Pro];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Alpha => "Alpha",
            Self::Beta => "Beta",
            Self::Pro => "Pro",
        }
    }

    fn byte(self) -> u8 {
        match self {
            Self::Alpha => 0,
            Self::Beta => 1,
            Self::Pro => 2,
        }
    }
}

/// What a valid key grants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct License {
    pub edition: Edition,
    /// The last day the key works, or `None` if it never expires.
    pub expires: Option<NaiveDate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum LicenseError {
    #[error("That is not a license key. It looks like VASSL-XXXXX-XXXXX-XXXXX-XXXXX.")]
    InvalidFormat,
    #[error("That license key is not valid for this app.")]
    InvalidSignature,
    #[error("That license key expired on {0}.")]
    Expired(NaiveDate),
}

/// The secret this build checks keys against, or `None` when it does not ask for one.
#[must_use]
pub fn enforced_secret() -> Option<Secret> {
    if cfg!(debug_assertions) {
        return None;
    }
    option_env!("VASSL_SIGNING_SECRET").and_then(parse_secret)
}

/// The last day this build works, or `None` when it does not expire.
#[must_use]
pub fn build_expiry() -> Option<NaiveDate> {
    if cfg!(debug_assertions) {
        return None;
    }
    option_env!("VASSL_BUILD_EXPIRES")
        .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
}

/// Reads a secret written as 64 hex digits. All zeros counts as unset.
#[must_use]
pub fn parse_secret(hex: &str) -> Option<Secret> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut secret = [0u8; 32];
    for (at, byte) in secret.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[at * 2..at * 2 + 2], 16).ok()?;
    }
    (secret != [0u8; 32]).then_some(secret)
}

/// Checks `key` against `secret` as of `today`.
///
/// # Errors
///
/// Fails when the key is not in the expected shape, was not signed with `secret`, or expired
/// before `today`.
pub fn validate_key(key: &str, secret: &Secret, today: NaiveDate) -> Result<License, LicenseError> {
    let key = key.trim().to_ascii_uppercase();
    let compact: String = key
        .strip_prefix("VASSL-")
        .unwrap_or(&key)
        .chars()
        .filter(|c| *c != '-')
        .collect();
    if compact.len() != KEY_CHARS {
        return Err(LicenseError::InvalidFormat);
    }
    let bytes = base32_decode(&compact).ok_or(LicenseError::InvalidFormat)?;
    let (payload, signature) = bytes
        .get(..KEY_BYTES)
        .ok_or(LicenseError::InvalidFormat)?
        .split_at(4);
    if !same(&hmac_sha256(secret, payload)[..MAC_BYTES], signature) {
        return Err(LicenseError::InvalidSignature);
    }

    let edition = Edition::ALL
        .into_iter()
        .find(|edition| edition.byte() == payload[0])
        .ok_or(LicenseError::InvalidFormat)?;
    let days = u32::from_be_bytes([0, payload[1], payload[2], payload[3]]);
    let expires = if days == NEVER {
        None
    } else {
        Some(
            epoch()
                .checked_add_signed(Duration::days(days.into()))
                .ok_or(LicenseError::InvalidFormat)?,
        )
    };
    match expires {
        Some(last) if today > last => Err(LicenseError::Expired(last)),
        _ => Ok(License { edition, expires }),
    }
}

/// Makes a key. Used by the `keygen` example, which only the people issuing keys run.
#[must_use]
pub fn generate_key(edition: Edition, expires: Option<NaiveDate>, secret: &Secret) -> String {
    let days = expires.map_or(NEVER, |date| {
        u32::try_from((date - epoch()).num_days())
            .unwrap_or(0)
            .min(NEVER - 1)
    });
    let mut bytes = days.to_be_bytes();
    bytes[0] = edition.byte();
    let mut key = bytes.to_vec();
    key.extend_from_slice(&hmac_sha256(secret, &bytes)[..MAC_BYTES]);

    let encoded = base32_encode(&key);
    let groups: Vec<&str> = (0..encoded.len())
        .step_by(5)
        .map(|at| &encoded[at..encoded.len().min(at + 5)])
        .collect();
    format!("VASSL-{}", groups.join("-"))
}

/// The key with all but its last group hidden, for showing on screen.
#[must_use]
pub fn mask_key(key: &str) -> String {
    let last = key.trim().rsplit('-').next().unwrap_or_default();
    format!("VASSL-•••••-•••••-•••••-{}", last.to_ascii_uppercase())
}

/// Day zero of the expiry field.
fn epoch() -> NaiveDate {
    NaiveDate::from_ymd_opt(2020, 1, 1).unwrap_or_default()
}

fn hmac_sha256(secret: &Secret, data: &[u8]) -> [u8; 32] {
    let mut inner_pad = [0x36u8; 64];
    let mut outer_pad = [0x5cu8; 64];
    for (at, byte) in secret.iter().enumerate() {
        inner_pad[at] ^= byte;
        outer_pad[at] ^= byte;
    }
    let inner = Sha256::new()
        .chain_update(inner_pad)
        .chain_update(data)
        .finalize();
    Sha256::new()
        .chain_update(outer_pad)
        .chain_update(inner)
        .finalize()
        .into()
}

/// Compares without stopping at the first difference.
fn same(left: &[u8], right: &[u8]) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let (mut buffer, mut bits) = (0u64, 0u32);
    for &byte in data {
        buffer = (buffer << 8) | u64::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(char::from(ALPHABET[((buffer >> bits) & 0x1f) as usize]));
        }
    }
    if bits > 0 {
        out.push(char::from(
            ALPHABET[((buffer << (5 - bits)) & 0x1f) as usize],
        ));
    }
    out
}

fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0u64, 0u32);
    for ch in text.bytes() {
        let value = ALPHABET.iter().position(|&letter| letter == ch)?;
        buffer = (buffer << 5) | value as u64;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret() -> Secret {
        let mut secret = [0u8; 32];
        for (at, byte) in secret.iter_mut().enumerate() {
            *byte = at as u8;
        }
        secret
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    /// Worked out outside this module (HMAC and base32 from Python's standard library), so a
    /// change that would reject keys already issued fails here.
    #[test]
    fn keys_keep_the_issued_format() {
        let expected = [
            (Edition::Pro, None, "VASSL-AL777-77FBJ-5BW4B-GI3GQ"),
            (
                Edition::Beta,
                Some(date(2027, 6, 10)),
                "VASSL-AEAAV-HMFSI-4R7QV-VAKXA",
            ),
        ];
        for (edition, expires, key) in expected {
            assert_eq!(generate_key(edition, expires, &secret()), key);
            assert_eq!(
                validate_key(key, &secret(), date(2026, 1, 1)),
                Ok(License { edition, expires })
            );
        }
    }

    #[test]
    fn a_key_works_through_its_last_day() {
        let last = date(2027, 1, 31);
        let key = generate_key(Edition::Alpha, Some(last), &secret());
        assert!(validate_key(&key.to_lowercase(), &secret(), last).is_ok());
        assert_eq!(
            validate_key(&key, &secret(), date(2027, 2, 1)),
            Err(LicenseError::Expired(last))
        );
    }

    #[test]
    fn altered_foreign_and_malformed_keys_are_refused() {
        let today = date(2026, 1, 1);
        let key = generate_key(Edition::Pro, None, &secret());
        let other: Secret = [7; 32];
        assert_eq!(
            validate_key(&key, &other, today),
            Err(LicenseError::InvalidSignature)
        );
        // The first letter after the prefix carries the edition.
        let mut altered = key.clone();
        altered.replace_range(6..7, if &key[6..7] == "A" { "B" } else { "A" });
        assert_eq!(
            validate_key(&altered, &secret(), today),
            Err(LicenseError::InvalidSignature)
        );
        for bad in ["", "VASSL-ABCDE", "VASSL-11111-11111-11111-11111"] {
            assert_eq!(
                validate_key(bad, &secret(), today),
                Err(LicenseError::InvalidFormat),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn only_a_full_hex_secret_is_accepted() {
        assert_eq!(parse_secret(&"ab".repeat(32)), Some([0xab; 32]));
        assert_eq!(parse_secret(&"00".repeat(32)), None);
        assert_eq!(parse_secret("abcd"), None);
        assert_eq!(parse_secret(&"zz".repeat(32)), None);
    }

    #[test]
    fn debug_builds_never_ask_for_a_key_or_expire() {
        assert_eq!(enforced_secret(), None);
        assert_eq!(build_expiry(), None);
    }

    #[test]
    fn a_masked_key_shows_only_its_last_group() {
        assert_eq!(
            mask_key(" vassl-aaaaa-bbbbb-ccccc-dd2ee "),
            "VASSL-•••••-•••••-•••••-DD2EE"
        );
    }
}
