use std::collections::HashMap;

use anyhow::{bail, Result};
use rusqlite::Connection;

use vassl_tools_core::{license, Permission};

use crate::{audit::log_audit, get_setting, session, set_setting, write};

pub use vassl_tools_core::{AppSettings, SettingsGroup};

/// The same key the previous app used, so an imported database stays licensed.
const LICENSE_KEY: &str = "license.key";

/// Workspace defaults. Any signed-in user may read them (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read.
pub fn load_app_settings(conn: &Connection) -> Result<AppSettings> {
    session::require(conn, &[])?;
    let defaults = AppSettings::default();
    Ok(AppSettings {
        inventory_low_stock_threshold: get_setting(conn, "inventory.low_stock_threshold")?
            .unwrap_or(defaults.inventory_low_stock_threshold),
        inventory_default_unit: get_setting(conn, "inventory.default_unit")?
            .unwrap_or(defaults.inventory_default_unit),
        inventory_sku_auto: get_setting(conn, "inventory.sku_auto_enabled")?
            .unwrap_or(defaults.inventory_sku_auto),
        inventory_sku_fields: get_setting(conn, "inventory.sku_fields")?
            .unwrap_or(defaults.inventory_sku_fields),
        inventory_sku_separator: get_setting(conn, "inventory.sku_separator")?
            .unwrap_or(defaults.inventory_sku_separator),
        pricebook_currency: get_setting(conn, "pricebook.currency")?
            .unwrap_or(defaults.pricebook_currency),
        pricebook_usd_to_jmd_rate: get_setting(conn, "pricebook.usd_to_jmd_rate")?
            .unwrap_or(defaults.pricebook_usd_to_jmd_rate),
        pricebook_default_margin: get_setting(conn, "pricebook.default_margin")?
            .unwrap_or(defaults.pricebook_default_margin),
        quotations_prefix: get_setting(conn, "quotations.prefix")?
            .unwrap_or(defaults.quotations_prefix),
        quotations_tax_rate: get_setting(conn, "quotations.tax_rate")?
            .unwrap_or(defaults.quotations_tax_rate),
        quotations_notes_template: get_setting(conn, "quotations.notes_template")?
            .unwrap_or(defaults.quotations_notes_template),
        quotations_validity_days: get_setting(conn, "quotations.validity_days")?
            .unwrap_or(defaults.quotations_validity_days),
    })
}

/// Saves workspace defaults and records an audit entry. The exchange rate, GCT and quotation
/// defaults shape every future quotation, so only administrators may change them.
///
/// # Errors
///
/// Fails when the user is not an administrator, a value is invalid, or the write fails.
pub fn save_app_settings(conn: &Connection, settings: &AppSettings) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        settings.validate()?;
        let old = load_app_settings(conn)?;
        save_all(conn, settings)?;
        log_audit(conn, "settings", 0, "update", Some(&old), Some(settings))?;
        Ok(())
    })
}

/// Saves only `group`'s fields from `draft`, checking only those; the other saved defaults are
/// left as they are. Returns the defaults as now saved.
///
/// # Errors
///
/// Fails when the user is not an administrator, one of the group's values is invalid, or the
/// write fails.
pub fn save_settings_group(
    conn: &Connection,
    group: SettingsGroup,
    draft: &AppSettings,
) -> Result<AppSettings> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        draft.validate_group(group)?;
        let old = load_app_settings(conn)?;
        let new = old.with_group(group, draft);
        if new != old {
            save_all(conn, &new)?;
            log_audit(conn, "settings", 0, "update", Some(&old), Some(&new))?;
        }
        Ok(new)
    })
}

/// Whether `key` is a display or keyboard preference.
fn is_preference(key: &str) -> bool {
    key.starts_with("appearance.") || key.starts_with("keymap.")
}

/// Appearance and keyboard shortcuts, by setting key. They hold nothing private and shape the
/// sign-in screen too, so they are read without a session.
///
/// # Errors
///
/// Fails when the database cannot be read.
pub fn load_preferences(conn: &Connection) -> Result<HashMap<String, String>> {
    let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
    Ok(rows
        .into_iter()
        .filter(|(key, _)| is_preference(key))
        .collect())
}

/// Saves one appearance or keyboard preference; `None` returns it to the default. Any signed-in
/// user may, and nothing is audited.
///
/// # Errors
///
/// Fails when nobody is signed in, `key` is not a preference, or the database cannot be written.
pub fn save_preference(conn: &Connection, key: &str, value: Option<&str>) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[])?;
        if !is_preference(key) {
            bail!("{key} is not a preference.");
        }
        match value {
            Some(value) => set_setting(conn, key, value)?,
            None => {
                conn.execute("DELETE FROM settings WHERE key = ?1", [key])?;
            }
        }
        Ok(())
    })
}

/// Returns several preferences to their defaults, all or none. Any signed-in user may.
///
/// # Errors
///
/// Fails when nobody is signed in, a key is not a preference, or the database cannot be written.
pub fn delete_preferences(conn: &Connection, keys: &[String]) -> Result<()> {
    write(conn, |conn| {
        for key in keys {
            save_preference(conn, key, None)?;
        }
        Ok(())
    })
}

/// The license key saved for this workspace, if any. It is read before anything else is loaded.
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read.
pub fn load_license_key(conn: &Connection) -> Result<Option<String>> {
    session::require(conn, &[])?;
    get_setting(conn, LICENSE_KEY)
}

/// Saves the license key, which the caller has already checked. Any signed-in user may enter
/// one. The audit log records it with all but the last group hidden.
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be written.
pub fn save_license_key(conn: &Connection, key: &str) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[])?;
        let key = key.trim().to_uppercase();
        set_setting(conn, LICENSE_KEY, &key)?;
        let shown = serde_json::json!({ "license_key": license::mask_key(&key) });
        log_audit(
            conn,
            "settings",
            0,
            "update",
            Option::<&serde_json::Value>::None,
            Some(&shown),
        )?;
        Ok(())
    })
}

fn save_all(conn: &Connection, settings: &AppSettings) -> Result<()> {
    set_setting(
        conn,
        "inventory.low_stock_threshold",
        &settings.inventory_low_stock_threshold,
    )?;
    set_setting(
        conn,
        "inventory.default_unit",
        &settings.inventory_default_unit,
    )?;
    set_setting(
        conn,
        "inventory.sku_auto_enabled",
        &settings.inventory_sku_auto,
    )?;
    set_setting(conn, "inventory.sku_fields", &settings.inventory_sku_fields)?;
    set_setting(
        conn,
        "inventory.sku_separator",
        &settings.inventory_sku_separator,
    )?;
    set_setting(conn, "pricebook.currency", &settings.pricebook_currency)?;
    set_setting(
        conn,
        "pricebook.usd_to_jmd_rate",
        &settings.pricebook_usd_to_jmd_rate,
    )?;
    set_setting(
        conn,
        "pricebook.default_margin",
        &settings.pricebook_default_margin,
    )?;
    set_setting(conn, "quotations.prefix", &settings.quotations_prefix)?;
    set_setting(conn, "quotations.tax_rate", &settings.quotations_tax_rate)?;
    set_setting(
        conn,
        "quotations.notes_template",
        &settings.quotations_notes_template,
    )?;
    set_setting(
        conn,
        "quotations.validity_days",
        &settings.quotations_validity_days,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::signed_in_conn;

    #[test]
    fn administrators_save_defaults_and_the_change_is_audited() {
        let conn = signed_in_conn();
        let mut settings = load_app_settings(&conn).unwrap();
        settings.pricebook_usd_to_jmd_rate = "160".into();
        save_app_settings(&conn, &settings).unwrap();
        assert_eq!(
            load_app_settings(&conn).unwrap().pricebook_usd_to_jmd_rate,
            "160"
        );
        let audited: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_log WHERE table_name = 'settings'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audited, 1);
    }

    #[test]
    fn the_license_key_is_kept_and_audited_without_revealing_it() {
        let conn = signed_in_conn();
        assert_eq!(load_license_key(&conn).unwrap(), None);
        save_license_key(&conn, " vassl-aaaaa-bbbbb-ccccc-ddddd ").unwrap();
        assert_eq!(
            load_license_key(&conn).unwrap().as_deref(),
            Some("VASSL-AAAAA-BBBBB-CCCCC-DDDDD")
        );
        let audited: String = conn
            .query_row(
                "SELECT new_value FROM audit_log WHERE table_name = 'settings'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(
            audited.contains("DDDDD") && !audited.contains("AAAAA"),
            "{audited}"
        );

        crate::sign_out(&conn).unwrap();
        assert!(load_license_key(&conn).is_err());
    }

    #[test]
    fn a_page_saves_only_its_own_fields() {
        let conn = signed_in_conn();
        let mut draft = load_app_settings(&conn).unwrap();
        // Unfinished on the Price book page, and not saved with Quotations.
        draft.pricebook_usd_to_jmd_rate = "not yet".into();
        draft.quotations_tax_rate = "16".into();
        let saved = save_settings_group(&conn, SettingsGroup::Quotations, &draft).unwrap();
        assert_eq!(saved.quotations_tax_rate, "16");
        assert_eq!(
            saved.pricebook_usd_to_jmd_rate,
            AppSettings::default().pricebook_usd_to_jmd_rate
        );
        assert!(save_settings_group(&conn, SettingsGroup::PriceBook, &draft).is_err());
        assert_eq!(load_app_settings(&conn).unwrap(), saved);
    }

    #[test]
    fn staff_cannot_change_shared_defaults() {
        let conn = signed_in_conn();
        crate::create_user(
            &conn,
            &crate::NewUser {
                username: "clerk".into(),
                password: "password1".into(),
                is_admin: false,
                permissions: vassl_tools_core::Permissions {
                    quotations: true,
                    pricebook: true,
                    ..Default::default()
                },
            },
        )
        .unwrap();
        crate::sign_in(&conn, "clerk", "password1")
            .unwrap()
            .unwrap();
        crate::change_own_password(&conn, "password1", "clerkpass1").unwrap();

        let mut settings = load_app_settings(&conn).unwrap();
        let before = settings.pricebook_usd_to_jmd_rate.clone();
        settings.pricebook_usd_to_jmd_rate = "1".into();
        let err = save_app_settings(&conn, &settings).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<crate::AccessError>(),
                Some(crate::AccessError::Denied(Permission::Admin))
            ),
            "{err:#}"
        );
        assert_eq!(
            load_app_settings(&conn).unwrap().pricebook_usd_to_jmd_rate,
            before
        );

        crate::sign_out(&conn).unwrap();
        assert!(load_app_settings(&conn).is_err());
    }
}
