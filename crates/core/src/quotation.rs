use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone as _};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Quotation {
    pub id: i64,
    pub project_id: i64,
    pub reference_number: String,
    pub status: QuotationStatus,
    pub notes: Option<String>,
    pub quotation_date: Option<String>,
    pub exchange_rate_jmd: f64,
    pub discount_percent: f64,
    pub gct_percent: f64,
    pub validity_days: i64,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

impl Quotation {
    /// The date to show for this quotation: its quotation date, or, when none
    /// was set, the day it was created in Jamaica.
    #[must_use]
    pub fn display_date(&self) -> Option<String> {
        self.quotation_date
            .as_deref()
            .map(str::trim)
            .filter(|date| !date.is_empty())
            .map(str::to_owned)
            .or_else(|| created_day(&self.created_at))
    }
}

/// The business keeps Jamaica time, UTC−5 all year (no daylight saving).
pub const BUSINESS_UTC_OFFSET_SECS: i32 = -5 * 3600;

/// The business's calendar day for a stored timestamp. A time without a zone is UTC, as SQLite
/// writes it; a bare date has no time to shift.
fn created_day(stamp: &str) -> Option<String> {
    let stamp = stamp.trim();
    if crate::is_iso_date(stamp) {
        return Some(stamp.to_owned());
    }
    let utc = DateTime::parse_from_rfc3339(stamp)
        .map(|time| time.naive_utc())
        .or_else(|_| NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d %H:%M:%S%.f"))
        .ok()?;
    let offset = FixedOffset::east_opt(BUSINESS_UTC_OFFSET_SECS)?;
    let local = offset.from_utc_datetime(&utc);
    Some(local.format("%Y-%m-%d").to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewQuotation {
    pub project_id: i64,
    pub reference_number: String,
    pub status: QuotationStatus,
    pub notes: Option<String>,
    pub quotation_date: Option<String>,
    pub exchange_rate_jmd: f64,
    pub discount_percent: f64,
    pub gct_percent: f64,
    pub validity_days: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotationStatus {
    Draft,
    Sent,
    Accepted,
    Rejected,
}

impl QuotationStatus {
    pub const ALL: [Self; 4] = [Self::Draft, Self::Sent, Self::Accepted, Self::Rejected];

    /// The value stored in the database.
    #[must_use]
    pub fn slug(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Sent => "sent",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }

    #[must_use]
    pub fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.slug() == slug)
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Draft => "Draft",
            Self::Sent => "Sent",
            Self::Accepted => "Accepted",
            Self::Rejected => "Rejected",
        }
    }

    /// Accepted quotations have taken their products out of stock.
    #[must_use]
    pub fn holds_stock(self) -> bool {
        self == Self::Accepted
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuotationItem {
    pub id: i64,
    pub quotation_id: i64,
    pub product_id: Option<i64>,
    pub description: String,
    pub quantity: f64,
    pub unit: Option<String>,
    pub unit_price_usd: f64,
    pub discount_percent: f64,
    pub total_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewQuotationItem {
    pub quotation_id: i64,
    pub product_id: Option<i64>,
    pub description: String,
    pub quantity: f64,
    pub unit: Option<String>,
    pub unit_price_usd: f64,
    pub discount_percent: f64,
}

impl NewQuotationItem {
    /// The line total in US dollars, after the line discount.
    #[must_use]
    pub fn total_usd(&self) -> f64 {
        line_total(self.quantity, self.unit_price_usd, self.discount_percent)
    }
}

/// Rounds to whole cents.
#[must_use]
pub fn round_cents(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// `quantity × unit price`, less the line discount, rounded to cents.
#[must_use]
pub fn line_total(quantity: f64, unit_price_usd: f64, discount_percent: f64) -> f64 {
    let discount = discount_percent.clamp(0.0, 100.0);
    round_cents(quantity * unit_price_usd * (1.0 - discount / 100.0))
}

/// Why a line item was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LineItemError {
    #[error("Enter a description.")]
    MissingDescription,
    #[error("Quantity must be a number greater than 0.")]
    InvalidQuantity,
    #[error("Unit price must be a number of 0 or more.")]
    InvalidPrice,
    #[error("Discount must be a percentage from 0 to 100.")]
    InvalidDiscount,
}

/// A line item as typed into the form, before it is checked.
#[derive(Debug, Clone, Default)]
pub struct LineItemInput<'a> {
    pub product_id: Option<i64>,
    pub description: &'a str,
    pub quantity: &'a str,
    pub unit: &'a str,
    pub unit_price_usd: &'a str,
    pub discount_percent: &'a str,
}

impl LineItemInput<'_> {
    /// # Errors
    ///
    /// Fails when the description is blank or a number is missing, out of range or not finite.
    pub fn validate(&self, quotation_id: i64) -> Result<NewQuotationItem, LineItemError> {
        let description = self.description.trim();
        if description.is_empty() {
            return Err(LineItemError::MissingDescription);
        }
        let quantity = parse_number(self.quantity)
            .filter(|value| *value > 0.0)
            .ok_or(LineItemError::InvalidQuantity)?;
        let unit_price_usd = parse_number(self.unit_price_usd)
            .filter(|value| *value >= 0.0)
            .ok_or(LineItemError::InvalidPrice)?;
        let discount_percent = if self.discount_percent.trim().is_empty() {
            0.0
        } else {
            parse_number(self.discount_percent)
                .filter(|value| (0.0..=100.0).contains(value))
                .ok_or(LineItemError::InvalidDiscount)?
        };
        let unit = self.unit.trim();
        Ok(NewQuotationItem {
            quotation_id,
            product_id: self.product_id,
            description: description.to_owned(),
            quantity,
            unit: (!unit.is_empty()).then(|| unit.to_owned()),
            unit_price_usd,
            discount_percent,
        })
    }
}

fn parse_number(text: &str) -> Option<f64> {
    text.trim()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Share of the grand total due when the order is placed.
pub const DEPOSIT_SHARE: f64 = 0.5;

/// The money breakdown printed at the foot of a quotation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuotationTotals {
    pub subtotal_usd: f64,
    pub discount_percent: f64,
    pub discount_usd: f64,
    pub net_usd: f64,
    pub gct_percent: f64,
    pub gct_usd: f64,
    pub grand_total_usd: f64,
    pub exchange_rate_jmd: f64,
    pub grand_total_jmd: f64,
    pub deposit_jmd: f64,
    pub balance_jmd: f64,
}

impl QuotationTotals {
    /// Totals for `items` under the quotation's discount, GCT and exchange rate.
    #[must_use]
    pub fn compute(quotation: &Quotation, items: &[QuotationItem]) -> Self {
        let subtotal_usd = round_cents(items.iter().map(|item| item.total_usd).sum());
        let discount_percent = quotation.discount_percent.clamp(0.0, 100.0);
        let discount_usd = round_cents(subtotal_usd * discount_percent / 100.0);
        let net_usd = round_cents(subtotal_usd - discount_usd);
        let gct_percent = quotation.gct_percent.max(0.0);
        let gct_usd = round_cents(net_usd * gct_percent / 100.0);
        let grand_total_usd = round_cents(net_usd + gct_usd);
        let exchange_rate_jmd = quotation.exchange_rate_jmd.max(0.0);
        let grand_total_jmd = round_cents(grand_total_usd * exchange_rate_jmd);
        let deposit_jmd = round_cents(grand_total_jmd * DEPOSIT_SHARE);
        Self {
            subtotal_usd,
            discount_percent,
            discount_usd,
            net_usd,
            gct_percent,
            gct_usd,
            grand_total_usd,
            exchange_rate_jmd,
            grand_total_jmd,
            deposit_jmd,
            balance_jmd: round_cents(grand_total_jmd - deposit_jmd),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quotation(discount_percent: f64, gct_percent: f64, rate: f64) -> Quotation {
        Quotation {
            id: 1,
            project_id: 1,
            reference_number: "Q-1".into(),
            status: QuotationStatus::Draft,
            notes: None,
            quotation_date: None,
            exchange_rate_jmd: rate,
            discount_percent,
            gct_percent,
            validity_days: 30,
            created_by: "admin".into(),
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    #[test]
    fn display_date_prefers_the_quotation_date() {
        let mut q = quotation(0.0, 15.0, 157.5);
        q.quotation_date = Some("2026-12-01".into());
        q.created_at = "2026-11-30T09:00:00Z".into();
        assert_eq!(q.display_date().as_deref(), Some("2026-12-01"));
    }

    #[test]
    fn display_date_falls_back_to_the_creation_day() {
        let mut q = quotation(0.0, 15.0, 157.5);
        q.created_at = "2026-12-11T15:30:03Z".into();
        assert_eq!(q.display_date().as_deref(), Some("2026-12-11"));
        q.quotation_date = Some("  ".into());
        assert_eq!(q.display_date().as_deref(), Some("2026-12-11"));
        q.created_at = "2026-12-11 15:30:03".into();
        assert_eq!(q.display_date().as_deref(), Some("2026-12-11"));
    }

    #[test]
    fn display_date_uses_the_jamaica_day_not_the_utc_day() {
        let mut q = quotation(0.0, 15.0, 157.5);
        q.created_at = "2026-01-01T04:59:59+00:00".into();
        assert_eq!(q.display_date().as_deref(), Some("2025-12-31"));
        q.created_at = "2026-01-01T05:00:00+00:00".into();
        assert_eq!(q.display_date().as_deref(), Some("2026-01-01"));
        q.created_at = "2026-01-01 02:00:00".into();
        assert_eq!(q.display_date().as_deref(), Some("2025-12-31"));
        q.created_at = "2025-01-01".into();
        assert_eq!(q.display_date().as_deref(), Some("2025-01-01"));
    }

    #[test]
    fn display_date_is_none_without_any_date() {
        let mut q = quotation(0.0, 15.0, 157.5);
        assert_eq!(q.display_date(), None);
        q.created_at = "yesterday".into();
        assert_eq!(q.display_date(), None);
        q.created_at = "9999-99-99".into();
        assert_eq!(q.display_date(), None);
        q.created_at = "2026-02-30 10:00:00".into();
        assert_eq!(q.display_date(), None);
    }

    fn item(total_usd: f64) -> QuotationItem {
        QuotationItem {
            id: 0,
            quotation_id: 1,
            product_id: None,
            description: "Camera".into(),
            quantity: 1.0,
            unit: None,
            unit_price_usd: total_usd,
            discount_percent: 0.0,
            total_usd,
        }
    }

    #[test]
    fn totals_apply_discount_then_gct_then_rate() {
        let totals =
            QuotationTotals::compute(&quotation(10.0, 15.0, 150.0), &[item(100.0), item(50.0)]);
        assert_eq!(totals.subtotal_usd, 150.0);
        assert_eq!(totals.discount_usd, 15.0);
        assert_eq!(totals.net_usd, 135.0);
        assert_eq!(totals.gct_usd, 20.25);
        assert_eq!(totals.grand_total_usd, 155.25);
        assert_eq!(totals.grand_total_jmd, 23_287.5);
        assert_eq!(totals.deposit_jmd, 11_643.75);
        assert_eq!(totals.balance_jmd, 11_643.75);
    }

    #[test]
    fn empty_quotation_totals_zero() {
        let totals = QuotationTotals::compute(&quotation(0.0, 15.0, 157.5), &[]);
        assert_eq!(totals.grand_total_usd, 0.0);
        assert_eq!(totals.balance_jmd, 0.0);
    }

    #[test]
    fn line_total_applies_line_discount_and_rounds() {
        assert_eq!(line_total(4.0, 25.0, 0.0), 100.0);
        assert_eq!(line_total(4.0, 25.0, 10.0), 90.0);
        assert_eq!(line_total(3.0, 0.333, 0.0), 1.0);
        assert_eq!(line_total(1.0, 10.0, 150.0), 0.0);
    }

    #[test]
    fn line_item_input_is_validated() {
        let ok = LineItemInput {
            description: " Dome camera ",
            quantity: "2",
            unit: "pcs",
            unit_price_usd: "45.50",
            ..Default::default()
        };
        let item = ok.validate(7).unwrap();
        assert_eq!(item.description, "Dome camera");
        assert_eq!(item.quotation_id, 7);
        assert_eq!(item.total_usd(), 91.0);

        let cases = [
            (
                LineItemInput {
                    description: "",
                    ..ok.clone()
                },
                LineItemError::MissingDescription,
            ),
            (
                LineItemInput {
                    quantity: "0",
                    ..ok.clone()
                },
                LineItemError::InvalidQuantity,
            ),
            (
                LineItemInput {
                    quantity: "x",
                    ..ok.clone()
                },
                LineItemError::InvalidQuantity,
            ),
            (
                LineItemInput {
                    unit_price_usd: "-1",
                    ..ok.clone()
                },
                LineItemError::InvalidPrice,
            ),
            (
                LineItemInput {
                    discount_percent: "101",
                    ..ok.clone()
                },
                LineItemError::InvalidDiscount,
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(input.validate(7).unwrap_err(), expected);
        }
    }

    #[test]
    fn status_slugs_round_trip() {
        for status in QuotationStatus::ALL {
            assert_eq!(QuotationStatus::from_slug(status.slug()), Some(status));
        }
        assert_eq!(QuotationStatus::from_slug("bogus"), None);
    }
}
