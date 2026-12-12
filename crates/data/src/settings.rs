use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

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

/// Saves workspace defaults and records an audit entry. Any signed-in user may change them.
pub fn save_app_settings(conn: &Connection, settings: &AppSettings) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[])?;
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
