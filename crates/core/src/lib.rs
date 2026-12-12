pub mod auth;
pub mod price_entry;
pub mod product;
pub mod project;
pub mod quotation;
pub mod search;
pub mod supplier;

pub use auth::{AccountStatus, AuthUser, Permission, Permissions};
pub use price_entry::{duty_cost, selling_price, NewPriceEntry, PriceEntry, PriceEntryError};
pub use product::{
    derive_sku, AcquisitionType, NewProduct, NewStockEntry, Product, StockEntry, StockLevel,
};
pub use project::{NewProject, Project, ProjectError, ProjectStatus};
pub use quotation::{
    line_total, round_cents, LineItemError, LineItemInput, NewQuotation, NewQuotationItem,
    Quotation, QuotationItem, QuotationStatus, QuotationTotals, DEPOSIT_SHARE,
};
pub use search::{search, SearchHit, SearchSources, SearchTarget, MAX_SEARCH_HITS};
pub use supplier::{NewSupplier, Supplier};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuditEntry {
    pub id: i64,
    pub table_name: String,
    pub record_id: i64,
    pub action: String,
    pub changed_by: String,
    pub changed_at: String,
    pub old_value: Option<String>,
    pub new_value: Option<String>,
}
