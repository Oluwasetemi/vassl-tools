use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use vassl_tools_core::Permission;

use crate::{audit::log_audit, get_setting, session, set_setting, write};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub pricebook_currency: String,
    pub pricebook_usd_to_jmd_rate: String,
    pub pricebook_default_margin: String,
    pub quotations_prefix: String,
    pub quotations_tax_rate: String,
    pub quotations_notes_template: String,
    pub quotations_validity_days: String,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            pricebook_currency: "USD".into(),
            pricebook_usd_to_jmd_rate: "157.50".into(),
            pricebook_default_margin: "30".into(),
            quotations_prefix: "VASSL".into(),
            quotations_tax_rate: "15.0".into(),
            quotations_notes_template: String::new(),
            quotations_validity_days: "30".into(),
        }
    }
}

pub fn load_app_settings(conn: &Connection) -> Result<AppSettings> {
    let defaults = AppSettings::default();
    Ok(AppSettings {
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
pub fn save_app_settings(conn: &Connection, settings: &AppSettings) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        let old = load_app_settings(conn)?;
        save_all(conn, settings)?;
        log_audit(conn, "settings", 0, "update", Some(&old), Some(settings))?;
        Ok(())
    })
}

fn save_all(conn: &Connection, settings: &AppSettings) -> Result<()> {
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
    }
}
