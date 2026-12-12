pub mod price_entry;
pub mod product;
pub mod project;
pub mod quotation;
pub mod supplier;

pub use price_entry::{selling_price, NewPriceEntry, PriceEntry, PriceEntryError};
pub use product::{AcquisitionType, NewProduct, NewStockEntry, Product, StockEntry};
pub use project::{NewProject, Project, ProjectStatus};
pub use quotation::{
    NewQuotation, NewQuotationItem, Quotation, QuotationExtras, QuotationItem, QuotationStatus,
};
pub use supplier::{NewSupplier, Supplier};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub is_admin: bool,
    pub can_inventory: bool,
    pub can_pricebook: bool,
    pub can_quotations: bool,
    pub allow_delete: bool,
    pub allow_price_edit: bool,
    pub must_change_password: bool,
    pub is_active: bool,
}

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
