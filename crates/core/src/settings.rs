//! Workspace defaults shared by everyone: the price book's currency, rate and markup, and what
//! new quotations start with. Stored as text, as typed, and checked here before saving.

use serde::{Deserialize, Serialize};

use crate::InputError;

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

impl AppSettings {
    /// Checks every default the way the forms that use them would.
    pub fn validate(&self) -> Result<(), InputError> {
        let number = |text: &str| text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert_eq!(AppSettings::default().validate(), Ok(()));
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
