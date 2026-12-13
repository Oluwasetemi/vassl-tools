//! Rows read from a supplier price-list spreadsheet, and what importing them did.

/// One product line from a spreadsheet, already cleaned up.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportRow {
    /// Where the row came from, as `Sheet!row`, for error messages.
    pub source: String,
    /// The SKU column, when the sheet has one.
    pub sku: Option<String>,
    pub name: String,
    /// Explicit category column value, if present.
    pub category: Option<String>,
    /// Sheet name fallback, applied only when creating a product without an explicit category.
    pub sheet_category: Option<String>,
    pub model_number: Option<String>,
    pub part_number: Option<String>,
    /// Explicit duty percentage, or `None` when absent/blank (preserved on update).
    pub duty_percent: Option<f64>,
    pub markup_percent: f64,
    /// Unit cost; a price entry is added only when there is one.
    pub cost: Option<f64>,
    pub currency: String,
    pub supplier: Option<String>,
    /// Explicit unit, or `None` when absent/blank (preserved on update).
    pub unit: Option<String>,
    /// Parse errors detected while reading this row's cells.
    pub errors: Vec<String>,
}

/// What an import did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportSummary {
    pub products_created: usize,
    pub products_updated: usize,
    pub suppliers_created: usize,
    pub price_entries: usize,
    /// Rows that were skipped, each with its source and the reason.
    pub errors: Vec<String>,
}

impl ImportSummary {
    /// "12 products added, 3 updated, 2 suppliers added, 15 prices recorded".
    #[must_use]
    pub fn describe(&self) -> String {
        let plural = |count: usize, one: &str, many: &str| {
            format!("{count} {}", if count == 1 { one } else { many })
        };
        let mut parts = vec![
            format!(
                "{} added",
                plural(self.products_created, "product", "products")
            ),
            format!("{} updated", self.products_updated),
        ];
        if self.suppliers_created > 0 {
            parts.push(format!(
                "{} added",
                plural(self.suppliers_created, "supplier", "suppliers")
            ));
        }
        parts.push(format!(
            "{} recorded",
            plural(self.price_entries, "price", "prices")
        ));
        if !self.errors.is_empty() {
            parts.push(format!(
                "{} skipped",
                plural(self.errors.len(), "row", "rows")
            ));
        }
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_reads_naturally() {
        let summary = ImportSummary {
            products_created: 1,
            products_updated: 3,
            suppliers_created: 0,
            price_entries: 4,
            errors: vec!["Sheet1!7: no name".into()],
        };
        assert_eq!(
            summary.describe(),
            "1 product added, 3 updated, 4 prices recorded, 1 row skipped"
        );
    }
}
