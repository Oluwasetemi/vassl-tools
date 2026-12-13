use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriceEntry {
    pub id: i64,
    pub product_id: i64,
    pub quantity: f64,
    pub cost_price_usd: f64,
    pub duty_cost_usd: f64,
    pub markup_percent: f64,
    pub selling_price_usd: f64,
    pub effective_date: String,
    pub notes: Option<String>,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewPriceEntry {
    pub product_id: i64,
    pub quantity: f64,
    pub cost_price_usd: f64,
    pub markup_percent: f64,
    pub effective_date: String,
    pub notes: Option<String>,
    pub currency: String,
}

#[derive(Debug, Error)]
pub enum PriceEntryError {
    #[error("markup_percent must be > 0, got {0}")]
    InvalidMarkup(f64),
    #[error("cost_price must be >= 0, got {0}")]
    InvalidCostPrice(f64),
    #[error("duty_cost must be >= 0, got {0}")]
    InvalidDuty(f64),
}

/// Import duty on `cost` at the product's duty rate, rounded to cents.
#[must_use]
pub fn duty_cost(cost: f64, duty_percent: f64) -> f64 {
    crate::round_cents(cost * duty_percent.max(0.0) / 100.0)
}

/// # Errors
///
/// Fails when the markup is not above 0, or the cost or duty is negative.
pub fn selling_price(cost: f64, duty: f64, markup_percent: f64) -> Result<f64, PriceEntryError> {
    if markup_percent <= 0.0 {
        return Err(PriceEntryError::InvalidMarkup(markup_percent));
    }
    if cost < 0.0 {
        return Err(PriceEntryError::InvalidCostPrice(cost));
    }
    if duty < 0.0 {
        return Err(PriceEntryError::InvalidDuty(duty));
    }
    Ok((cost + duty) * (1.0 + markup_percent / 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duty_cost_is_a_share_of_cost() {
        assert_eq!(duty_cost(200.0, 15.0), 30.0);
        assert_eq!(duty_cost(200.0, -5.0), 0.0);
    }

    #[test]
    fn selling_price_default_markup() {
        let price = selling_price(100.0, 10.0, 30.0).unwrap();
        assert!((price - 143.0).abs() < 1e-10);
    }
}
