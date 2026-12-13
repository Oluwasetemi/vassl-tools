//! The rules every new or changed record must meet, wherever it comes from.
//!
//! Forms show these messages as typed; the data layer checks them again before writing, so a
//! record that skips a form (an import, a script, a future API) cannot store values the app would
//! never accept by hand.

use crate::{
    NewPriceEntry, NewProduct, NewQuotation, NewQuotationItem, NewStockEntry, NewSupplier,
};

/// Why a record was refused, worded for the person who typed it.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct InputError(pub &'static str);

/// A record that can check itself before it is saved.
pub trait Validate {
    /// # Errors
    ///
    /// Fails with the message to show when a field is blank, out of range, not finite or not a real
    /// date.
    fn validate(&self) -> Result<(), InputError>;
}

fn ensure(ok: bool, message: &'static str) -> Result<(), InputError> {
    if ok {
        Ok(())
    } else {
        Err(InputError(message))
    }
}

/// `YYYY-MM-DD` with a real month and a day that month can have (leap years included).
#[must_use]
pub fn is_iso_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let number = |range: std::ops::Range<usize>| -> Option<u32> {
        let part = &text[range];
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())
            .flatten()
    };
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days_in_month).contains(&day)
}

impl Validate for NewSupplier {
    fn validate(&self) -> Result<(), InputError> {
        ensure(!self.name.trim().is_empty(), "Enter the supplier's name.")
    }
}

impl Validate for NewProduct {
    fn validate(&self) -> Result<(), InputError> {
        ensure(!self.name.trim().is_empty(), "Enter the product name.")?;
        ensure(!self.sku.trim().is_empty(), "Enter a SKU.")?;
        ensure(!self.unit.trim().is_empty(), "Enter a unit, such as pcs.")?;
        ensure(
            self.min_stock_level.is_finite() && self.min_stock_level >= 0.0,
            "Minimum stock cannot be negative.",
        )?;
        ensure(
            self.duty_percent.is_finite() && self.duty_percent >= 0.0,
            "Duty cannot be negative.",
        )
    }
}

impl Validate for NewPriceEntry {
    fn validate(&self) -> Result<(), InputError> {
        ensure(
            self.quantity.is_finite() && self.quantity > 0.0,
            "Quantity must be greater than 0.",
        )?;
        ensure(
            self.cost_price_usd.is_finite() && self.cost_price_usd >= 0.0,
            "Cost price cannot be negative.",
        )?;
        ensure(
            self.markup_percent.is_finite() && self.markup_percent > 0.0,
            "Markup must be greater than 0.",
        )?;
        ensure(
            is_iso_date(&self.effective_date),
            "Effective date must look like 2026-12-31.",
        )?;
        ensure(
            !self.currency.trim().is_empty(),
            "Enter a currency, such as USD.",
        )
    }
}

impl Validate for NewQuotation {
    fn validate(&self) -> Result<(), InputError> {
        ensure(
            !self.reference_number.trim().is_empty(),
            "Enter a reference number.",
        )?;
        ensure(
            self.exchange_rate_jmd.is_finite() && self.exchange_rate_jmd > 0.0,
            "Exchange rate must be greater than 0.",
        )?;
        ensure(
            self.discount_percent.is_finite() && (0.0..=100.0).contains(&self.discount_percent),
            "Discount must be from 0 to 100 percent.",
        )?;
        ensure(
            self.gct_percent.is_finite() && self.gct_percent >= 0.0,
            "GCT cannot be negative.",
        )?;
        ensure(
            self.validity_days > 0,
            "Validity must be a whole number of days.",
        )?;
        ensure(
            self.quotation_date.as_deref().is_none_or(is_iso_date),
            "Quotation date must look like 2026-12-31.",
        )
    }
}

impl Validate for NewQuotationItem {
    fn validate(&self) -> Result<(), InputError> {
        ensure(!self.description.trim().is_empty(), "Enter a description.")?;
        ensure(
            self.quantity.is_finite() && self.quantity > 0.0,
            "Quantity must be a number greater than 0.",
        )?;
        ensure(
            self.unit_price_usd.is_finite() && self.unit_price_usd >= 0.0,
            "Unit price must be a number of 0 or more.",
        )?;
        ensure(
            self.discount_percent.is_finite() && (0.0..=100.0).contains(&self.discount_percent),
            "Discount must be a percentage from 0 to 100.",
        )
    }
}

impl Validate for NewStockEntry {
    fn validate(&self) -> Result<(), InputError> {
        ensure(
            self.quantity.is_finite() && self.quantity != 0.0,
            "Enter a quantity other than 0.",
        )?;
        ensure(
            self.unit_cost_usd.is_finite() && self.unit_cost_usd >= 0.0,
            "Unit cost cannot be negative.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AcquisitionType, QuotationStatus};

    #[test]
    fn iso_dates_need_a_real_day() {
        assert!(is_iso_date("2026-12-31"));
        assert!(is_iso_date("2024-02-29"));
        assert!(!is_iso_date("2026-02-29"));
        assert!(!is_iso_date("2026-13-01"));
        assert!(!is_iso_date("2026-1-01"));
        assert!(!is_iso_date("31/12/2026"));
        assert!(!is_iso_date("2026-12-31T00:00"));
    }

    fn price() -> NewPriceEntry {
        NewPriceEntry {
            product_id: 1,
            quantity: 1.0,
            cost_price_usd: 10.0,
            markup_percent: 25.0,
            effective_date: "2026-12-01".into(),
            notes: None,
            currency: "USD".into(),
        }
    }

    #[test]
    fn prices_refuse_what_the_form_refuses_and_infinite_numbers() {
        assert_eq!(price().validate(), Ok(()));
        for (change, message) in [
            (
                (|p: &mut NewPriceEntry| p.markup_percent = 0.0) as fn(&mut NewPriceEntry),
                "Markup must be greater than 0.",
            ),
            (
                |p| p.cost_price_usd = -1.0,
                "Cost price cannot be negative.",
            ),
            (
                |p| p.quantity = f64::INFINITY,
                "Quantity must be greater than 0.",
            ),
            (
                |p| p.effective_date = "soon".into(),
                "Effective date must look like 2026-12-31.",
            ),
        ] {
            let mut entry = price();
            change(&mut entry);
            assert_eq!(entry.validate(), Err(InputError(message)));
        }
    }

    #[test]
    fn quotations_check_rates_discount_validity_and_date() {
        let quote = NewQuotation {
            project_id: 1,
            reference_number: "VASSL-2026-0001".into(),
            status: QuotationStatus::Draft,
            notes: None,
            quotation_date: Some("2026-12-12".into()),
            exchange_rate_jmd: 157.5,
            discount_percent: 0.0,
            gct_percent: 15.0,
            validity_days: 30,
        };
        assert_eq!(quote.validate(), Ok(()));
        let mut bad = quote.clone();
        bad.exchange_rate_jmd = f64::INFINITY;
        assert!(bad.validate().is_err());
        let mut bad = quote.clone();
        bad.discount_percent = 101.0;
        assert!(bad.validate().is_err());
        let mut bad = quote;
        bad.validity_days = 0;
        assert!(bad.validate().is_err());
    }

    #[test]
    fn stock_entries_need_a_nonzero_quantity() {
        let entry = NewStockEntry {
            product_id: 1,
            quantity: -2.0,
            unit_cost_usd: 0.0,
            supplier: None,
            acquired_at: "2026-12-12T00:00:00Z".into(),
            acquisition_type: AcquisitionType::Adjustment,
            project_id: None,
            invoice_ref: None,
            notes: None,
        };
        assert_eq!(entry.validate(), Ok(()));
        let mut zero = entry;
        zero.quantity = 0.0;
        assert_eq!(
            zero.validate(),
            Err(InputError("Enter a quantity other than 0."))
        );
    }
}
