//! Workspace defaults shared by everyone: the low-stock level, the price book's currency, rate and
//! markup, and what new quotations start with. Stored as text, as typed, and checked here before saving.

use serde::{Deserialize, Serialize};

use crate::InputError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    /// Minimum stock for products that set none of their own; 0 or blank means no minimum.
    pub inventory_low_stock_threshold: String,
    /// Unit given to new products; blank means "pcs".
    pub inventory_default_unit: String,
    /// "true" makes a blank SKU out of the product's fields; see [`AppSettings::sku_for`].
    pub inventory_sku_auto: String,
    /// Comma-separated product fields joined into a SKU, from [`SKU_FIELDS`].
    pub inventory_sku_fields: String,
    pub inventory_sku_separator: String,
    pub pricebook_currency: String,
    pub pricebook_usd_to_jmd_rate: String,
    pub pricebook_default_margin: String,
    pub quotations_prefix: String,
    pub quotations_tax_rate: String,
    pub quotations_notes_template: String,
    pub quotations_validity_days: String,
}

/// USD→JMD rate used until an administrator sets one. The previous app's schema defaulted to
/// 156, which it also used to mean "use the configured rate"; imports translate that sentinel.
pub const DEFAULT_EXCHANGE_RATE_JMD: f64 = 157.5;
/// GCT, in percent, until one is set.
pub const DEFAULT_GCT_PERCENT: f64 = 15.0;
/// How many days a quotation stays valid, until a default is set.
pub const DEFAULT_VALIDITY_DAYS: i64 = 30;

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            inventory_low_stock_threshold: "0".into(),
            inventory_default_unit: "pcs".into(),
            inventory_sku_auto: "false".into(),
            inventory_sku_fields: "model_number,part_number".into(),
            inventory_sku_separator: "-".into(),
            pricebook_currency: "USD".into(),
            pricebook_usd_to_jmd_rate: format!("{DEFAULT_EXCHANGE_RATE_JMD:.2}"),
            pricebook_default_margin: "30".into(),
            quotations_prefix: "VASSL".into(),
            quotations_tax_rate: format!("{DEFAULT_GCT_PERCENT:.1}"),
            quotations_notes_template: String::new(),
            quotations_validity_days: DEFAULT_VALIDITY_DAYS.to_string(),
        }
    }
}

/// Product fields a SKU can be made from.
pub const SKU_FIELDS: [&str; 4] = ["name", "category", "model_number", "part_number"];

/// The Settings pages that edit shared defaults. Each saves only its own fields, so a half-typed
/// value on one page never blocks, or slips in with, a save on another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsGroup {
    Inventory,
    PriceBook,
    Quotations,
}

impl AppSettings {
    /// The minimum stock for products with none of their own; 0 when none is saved.
    #[must_use]
    pub fn low_stock_threshold(&self) -> f64 {
        parse_number(&self.inventory_low_stock_threshold)
            .filter(|level| *level > 0.0)
            .unwrap_or(0.0)
    }

    /// The unit new products start with.
    #[must_use]
    pub fn default_unit(&self) -> String {
        match self.inventory_default_unit.trim() {
            "" => "pcs".into(),
            unit => unit.into(),
        }
    }

    /// Whether a blank SKU follows the saved format.
    #[must_use]
    pub fn sku_auto(&self) -> bool {
        self.inventory_sku_auto.trim() == "true"
    }

    /// The SKU the saved format makes from a product's fields, or `None` when the format is off
    /// or every field it names is blank.
    #[must_use]
    pub fn sku_for(&self, name: &str, category: &str, model: &str, part: &str) -> Option<String> {
        if !self.sku_auto() {
            return None;
        }
        let parts: Vec<&str> = self
            .inventory_sku_fields
            .split(',')
            .filter_map(|field| match field.trim() {
                "name" => Some(name),
                "category" => Some(category),
                "model_number" => Some(model),
                "part_number" => Some(part),
                _ => None,
            })
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .collect();
        (!parts.is_empty()).then(|| parts.join(self.inventory_sku_separator.trim()))
    }

    /// The saved exchange rate, or [`DEFAULT_EXCHANGE_RATE_JMD`] if it is not a positive number.
    #[must_use]
    pub fn exchange_rate_jmd(&self) -> f64 {
        parse_number(&self.pricebook_usd_to_jmd_rate)
            .filter(|rate| *rate > 0.0)
            .unwrap_or(DEFAULT_EXCHANGE_RATE_JMD)
    }

    /// The saved GCT percentage, or [`DEFAULT_GCT_PERCENT`] if it is unreadable or negative.
    #[must_use]
    pub fn gct_percent(&self) -> f64 {
        parse_number(&self.quotations_tax_rate)
            .filter(|gct| *gct >= 0.0)
            .unwrap_or(DEFAULT_GCT_PERCENT)
    }

    /// The saved validity in days, or [`DEFAULT_VALIDITY_DAYS`] if it is not a positive number.
    #[must_use]
    pub fn validity_days(&self) -> i64 {
        self.quotations_validity_days
            .trim()
            .parse()
            .ok()
            .filter(|days| *days > 0)
            .unwrap_or(DEFAULT_VALIDITY_DAYS)
    }

    /// `self` with `group`'s fields taken from `from`; every other field is kept.
    #[must_use]
    pub fn with_group(&self, group: SettingsGroup, from: &AppSettings) -> AppSettings {
        let mut merged = self.clone();
        match group {
            SettingsGroup::Inventory => {
                merged.inventory_low_stock_threshold = from.inventory_low_stock_threshold.clone();
                merged.inventory_default_unit = from.inventory_default_unit.clone();
                merged.inventory_sku_auto = from.inventory_sku_auto.clone();
                merged.inventory_sku_fields = from.inventory_sku_fields.clone();
                merged.inventory_sku_separator = from.inventory_sku_separator.clone();
            }
            SettingsGroup::PriceBook => {
                merged.pricebook_currency = from.pricebook_currency.clone();
                merged.pricebook_usd_to_jmd_rate = from.pricebook_usd_to_jmd_rate.clone();
                merged.pricebook_default_margin = from.pricebook_default_margin.clone();
            }
            SettingsGroup::Quotations => {
                merged.quotations_prefix = from.quotations_prefix.clone();
                merged.quotations_tax_rate = from.quotations_tax_rate.clone();
                merged.quotations_notes_template = from.quotations_notes_template.clone();
                merged.quotations_validity_days = from.quotations_validity_days.clone();
            }
        }
        merged
    }

    /// Whether `group`'s fields are the same in both.
    #[must_use]
    pub fn group_eq(&self, group: SettingsGroup, other: &AppSettings) -> bool {
        self.with_group(group, other) == *self
    }

    /// Checks only `group`'s fields.
    ///
    /// # Errors
    ///
    /// Fails when one of the group's values is missing, out of range or not finite.
    pub fn validate_group(&self, group: SettingsGroup) -> Result<(), InputError> {
        // Validate a copy whose other fields are the built-in defaults, which always pass.
        AppSettings::default().with_group(group, self).validate()
    }

    /// Checks every default the way the forms that use them would.
    ///
    /// # Errors
    ///
    /// Fails when a value is missing, out of range or not finite.
    pub fn validate(&self) -> Result<(), InputError> {
        let number = |text: &str| text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
        let threshold = self.inventory_low_stock_threshold.trim();
        if !threshold.is_empty() && !number(threshold).is_some_and(|level| level >= 0.0) {
            return Err(InputError("The low stock level must be 0 or more."));
        }
        let fields = self.inventory_sku_fields.split(',').map(str::trim);
        if self.sku_auto() && !fields.clone().all(|field| SKU_FIELDS.contains(&field)) {
            return Err(InputError(
                "SKU fields are name, category, model_number and part_number, separated by commas.",
            ));
        }
        if self.pricebook_currency.trim().is_empty() {
            return Err(InputError("Enter a currency."));
        }
        if !number(&self.pricebook_usd_to_jmd_rate).is_some_and(|rate| rate > 0.0) {
            return Err(InputError(
                "The exchange rate must be a number greater than 0.",
            ));
        }
        // The price book refuses a markup of 0, so the default must not offer one.
        if !number(&self.pricebook_default_margin).is_some_and(|margin| margin > 0.0) {
            return Err(InputError(
                "The default markup must be a number greater than 0.",
            ));
        }
        if !number(&self.quotations_tax_rate).is_some_and(|gct| gct >= 0.0) {
            return Err(InputError("GCT must be a number of 0 or more."));
        }
        if !self
            .quotations_validity_days
            .trim()
            .parse::<i64>()
            .is_ok_and(|days| days > 0)
        {
            return Err(InputError(
                "Validity must be a whole number of days greater than 0.",
            ));
        }
        if self.quotations_prefix.trim().is_empty() {
            return Err(InputError("Enter a quotation number prefix."));
        }
        Ok(())
    }
}

fn parse_number(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_is_checked_and_merged_without_the_other() {
        let draft = AppSettings {
            pricebook_usd_to_jmd_rate: "abc".into(),
            quotations_tax_rate: "16".into(),
            ..AppSettings::default()
        };
        assert!(draft.validate_group(SettingsGroup::PriceBook).is_err());
        assert_eq!(draft.validate_group(SettingsGroup::Quotations), Ok(()));

        let saved = AppSettings::default();
        let merged = saved.with_group(SettingsGroup::Quotations, &draft);
        assert_eq!(merged.quotations_tax_rate, "16");
        assert_eq!(
            merged.pricebook_usd_to_jmd_rate,
            saved.pricebook_usd_to_jmd_rate
        );
        assert!(merged.group_eq(SettingsGroup::PriceBook, &saved));
        assert!(!merged.group_eq(SettingsGroup::Quotations, &saved));
    }

    #[test]
    fn a_blank_or_unreadable_low_stock_level_means_no_minimum() {
        let with = |text: &str| AppSettings {
            inventory_low_stock_threshold: text.into(),
            ..AppSettings::default()
        };
        assert_eq!(with("5").low_stock_threshold(), 5.0);
        assert_eq!(with("").low_stock_threshold(), 0.0);
        assert_eq!(with("-2").low_stock_threshold(), 0.0);
        assert_eq!(with("").validate(), Ok(()));
        assert!(with("-2").validate().is_err());
        assert!(with("lots").validate().is_err());
    }

    #[test]
    fn a_sku_format_joins_the_filled_fields_only_when_on() {
        let mut settings = AppSettings::default();
        assert_eq!(settings.sku_for("Dome", "", "M1", "P9"), None);
        settings.inventory_sku_auto = "true".into();
        assert_eq!(
            settings.sku_for("Dome", "", "M1", "P9"),
            Some("M1-P9".into())
        );
        assert_eq!(settings.sku_for("Dome", "", "", "P9"), Some("P9".into()));
        assert_eq!(settings.sku_for("Dome", "", "", ""), None);
        settings.inventory_sku_fields = "category, name".into();
        settings.inventory_sku_separator = "/".into();
        assert_eq!(
            settings.sku_for("Dome", "CCTV", "", ""),
            Some("CCTV/Dome".into())
        );
        settings.inventory_sku_fields = "colour".into();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn defaults_are_valid() {
        assert_eq!(AppSettings::default().validate(), Ok(()));
        assert_eq!(AppSettings::default().pricebook_usd_to_jmd_rate, "157.50");
        let unreadable = AppSettings {
            pricebook_usd_to_jmd_rate: "0".into(),
            quotations_tax_rate: "inf".into(),
            quotations_validity_days: "-3".into(),
            ..AppSettings::default()
        };
        assert_eq!(unreadable.exchange_rate_jmd(), DEFAULT_EXCHANGE_RATE_JMD);
        assert_eq!(unreadable.gct_percent(), DEFAULT_GCT_PERCENT);
        assert_eq!(unreadable.validity_days(), DEFAULT_VALIDITY_DAYS);
    }

    #[test]
    fn refuses_zero_markup_infinite_rates_and_bad_validity() {
        let with = |change: fn(&mut AppSettings)| {
            let mut settings = AppSettings::default();
            change(&mut settings);
            settings.validate()
        };
        assert!(with(|s| s.pricebook_default_margin = "0".into()).is_err());
        assert!(with(|s| s.pricebook_usd_to_jmd_rate = "inf".into()).is_err());
        assert!(with(|s| s.pricebook_usd_to_jmd_rate = "NaN".into()).is_err());
        assert!(with(|s| s.quotations_tax_rate = "-1".into()).is_err());
        assert!(with(|s| s.quotations_validity_days = "2.5".into()).is_err());
        assert!(with(|s| s.quotations_prefix = " ".into()).is_err());
    }
}
