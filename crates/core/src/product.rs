use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Product {
    pub id: i64,
    pub sku: String,
    pub name: String,
    pub category: Option<String>,
    pub unit: String,
    pub min_stock_level: f64,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub preferred_supplier_id: Option<i64>,
    pub created_at: String,
    pub model_number: Option<String>,
    pub part_number: Option<String>,
    pub duty_percent: f64,
    pub end_of_life: bool,
    pub replacement: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewProduct {
    pub sku: String,
    pub name: String,
    pub category: Option<String>,
    pub unit: String,
    pub min_stock_level: f64,
    pub description: Option<String>,
    pub notes: Option<String>,
    pub preferred_supplier_id: Option<i64>,
    pub model_number: Option<String>,
    pub part_number: Option<String>,
    pub duty_percent: f64,
    pub end_of_life: bool,
    pub replacement: Option<String>,
}

impl From<&Product> for NewProduct {
    /// The editable fields of `product`, as a form would submit them unchanged.
    fn from(product: &Product) -> Self {
        Self {
            sku: product.sku.clone(),
            name: product.name.clone(),
            category: product.category.clone(),
            unit: product.unit.clone(),
            min_stock_level: product.min_stock_level,
            description: product.description.clone(),
            notes: product.notes.clone(),
            preferred_supplier_id: product.preferred_supplier_id,
            model_number: product.model_number.clone(),
            part_number: product.part_number.clone(),
            duty_percent: product.duty_percent,
            end_of_life: product.end_of_life,
            replacement: product.replacement.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StockEntry {
    pub id: i64,
    pub product_id: i64,
    pub quantity: f64,
    pub unit_cost_usd: f64,
    pub supplier: Option<String>,
    pub acquired_at: String,
    pub acquisition_type: AcquisitionType,
    pub project_id: Option<i64>,
    pub invoice_ref: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AcquisitionType {
    Project,
    Restock,
    Adjustment,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewStockEntry {
    pub product_id: i64,
    pub quantity: f64,
    pub unit_cost_usd: f64,
    pub supplier: Option<String>,
    pub acquired_at: String,
    pub acquisition_type: AcquisitionType,
    pub project_id: Option<i64>,
    pub invoice_ref: Option<String>,
    pub notes: Option<String>,
}

/// How a product's stock on hand compares with its minimum level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockLevel {
    /// No minimum is set, so there is nothing to warn about.
    Untracked,
    Healthy,
    /// Within 20% above the minimum.
    Low,
    /// At or below the minimum.
    Critical,
}

impl StockLevel {
    /// Headroom above the minimum before stock counts as low.
    const LOW_MARGIN: f64 = 1.2;

    #[must_use]
    pub fn from_levels(on_hand: f64, minimum: f64) -> Self {
        if minimum <= 0.0 {
            Self::Untracked
        } else if on_hand <= minimum {
            Self::Critical
        } else if on_hand <= minimum * Self::LOW_MARGIN {
            Self::Low
        } else {
            Self::Healthy
        }
    }

    #[must_use]
    pub fn needs_restock(self) -> bool {
        matches!(self, Self::Low | Self::Critical)
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Untracked => "No minimum",
            Self::Healthy => "In stock",
            Self::Low => "Low",
            Self::Critical => "Restock",
        }
    }
}

/// Proposes a SKU when none is typed: `PART-MODEL`, the part number, or the first letters of
/// the first three words of the description (or name).
#[must_use]
pub fn derive_sku(name: &str, description: &str, model: &str, part: &str) -> String {
    let (model, part) = (model.trim(), part.trim());
    if !part.is_empty() && !model.is_empty() && part != model {
        return format!("{part}-{model}");
    }
    if !part.is_empty() {
        return part.to_owned();
    }
    let source = if description.trim().is_empty() {
        name
    } else {
        description
    };
    let slug = source
        .split_whitespace()
        .take(3)
        .map(|word| word.chars().take(4).collect::<String>().to_uppercase())
        .collect::<Vec<_>>()
        .join("-");
    if slug.is_empty() {
        "PRODUCT".into()
    } else {
        slug
    }
}

impl Product {
    /// The product's own minimum, or `default_minimum` when it sets none.
    #[must_use]
    pub fn minimum_stock(&self, default_minimum: f64) -> f64 {
        if self.min_stock_level > 0.0 {
            self.min_stock_level
        } else {
            default_minimum
        }
    }

    #[must_use]
    pub fn stock_level(&self, on_hand: f64, default_minimum: f64) -> StockLevel {
        StockLevel::from_levels(on_hand, self.minimum_stock(default_minimum))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derive_sku_prefers_part_and_model() {
        assert_eq!(derive_sku("Dome", "", "M1", "P9"), "P9-M1");
        assert_eq!(derive_sku("Dome", "", "", "P9"), "P9");
        assert_eq!(derive_sku("ip dome camera kit", "", "", ""), "IP-DOME-CAME");
        assert_eq!(derive_sku("x", "outdoor bullet", "", ""), "OUTD-BULL");
        assert_eq!(derive_sku("  ", "", "", ""), "PRODUCT");
    }

    #[test]
    fn the_workspace_minimum_covers_products_without_their_own() {
        let mut product = Product {
            id: 1,
            sku: "CAM-1".into(),
            name: "Camera".into(),
            category: None,
            unit: "pcs".into(),
            min_stock_level: 0.0,
            description: None,
            notes: None,
            preferred_supplier_id: None,
            created_at: String::new(),
            model_number: None,
            part_number: None,
            duty_percent: 0.0,
            end_of_life: false,
            replacement: None,
        };
        assert_eq!(product.stock_level(3.0, 0.0), StockLevel::Untracked);
        assert_eq!(product.stock_level(3.0, 5.0), StockLevel::Critical);
        product.min_stock_level = 2.0;
        assert_eq!(product.stock_level(3.0, 5.0), StockLevel::Healthy);
    }

    #[test]
    fn stock_level_thresholds() {
        assert_eq!(StockLevel::from_levels(5.0, 0.0), StockLevel::Untracked);
        assert_eq!(StockLevel::from_levels(10.0, 10.0), StockLevel::Critical);
        assert_eq!(StockLevel::from_levels(-2.0, 10.0), StockLevel::Critical);
        assert_eq!(StockLevel::from_levels(12.0, 10.0), StockLevel::Low);
        assert_eq!(StockLevel::from_levels(12.5, 10.0), StockLevel::Healthy);
        assert!(StockLevel::Low.needs_restock());
        assert!(!StockLevel::Untracked.needs_restock());
    }
}
