//! Audit trail entries and how to read them.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One recorded change: who did what to which record, with the record before and after as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

/// One field that differs between the old and new value of an [`AuditEntry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub field: String,
    /// `None` when the field did not exist before, as on a create.
    pub before: Option<String>,
    /// `None` when the field no longer exists, as on a delete.
    pub after: Option<String>,
}

/// Fields that only record bookkeeping and would drown out the real change.
const NOISE: [&str; 3] = ["updated_at", "password_hash", "id"];

impl AuditEntry {
    /// A readable name for the kind of record changed, such as "Price" for `price_book_entries`.
    #[must_use]
    pub fn record_kind(&self) -> &str {
        record_kind(&self.table_name)
    }

    /// The action in lower case. The previous app wrote `CREATE` and `DELETE`; this app writes
    /// `create` and `delete`, and both must count and look the same.
    #[must_use]
    pub fn action_key(&self) -> String {
        self.action.to_ascii_lowercase()
    }

    /// The action as a past-tense verb, such as "Updated".
    #[must_use]
    pub fn action_label(&self) -> String {
        match self.action_key().as_str() {
            "create" => "Created".into(),
            "update" => "Updated".into(),
            "delete" => "Deleted".into(),
            "reset_password" => "Reset password".into(),
            "update_permissions" => "Changed permissions".into(),
            "deactivate" => "Deactivated".into(),
            "reactivate" => "Reactivated".into(),
            "import" => "Imported".into(),
            "sign_in" => "Signed in".into(),
            "sign_out" => "Signed out".into(),
            other => sentence_case(&other.replace('_', " ")),
        }
    }

    /// The fields whose values differ, in field-name order. Values that are not JSON objects
    /// (or are missing) contribute no fields.
    #[must_use]
    pub fn changes(&self) -> Vec<FieldChange> {
        let parse = |value: &Option<String>| -> serde_json::Map<String, Value> {
            value
                .as_deref()
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                .and_then(|value| match value {
                    Value::Object(map) => Some(map),
                    _ => None,
                })
                .unwrap_or_default()
        };
        let before = parse(&self.old_value);
        let after = parse(&self.new_value);
        let mut fields: Vec<&String> = before.keys().chain(after.keys()).collect();
        fields.sort();
        fields.dedup();
        fields
            .into_iter()
            .filter(|field| !NOISE.contains(&field.as_str()))
            .filter_map(|field| {
                let old = before.get(field);
                let new = after.get(field);
                (old != new).then(|| FieldChange {
                    field: field.clone(),
                    before: old.map(display),
                    after: new.map(display),
                })
            })
            .collect()
    }

    /// Whether `query` appears in who, what kind, the action or the record number, ignoring case.
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        query.is_empty()
            || [
                self.changed_by.as_str(),
                self.table_name.as_str(),
                self.record_kind(),
                self.action_key().as_str(),
            ]
            .iter()
            .any(|text| text.to_lowercase().contains(&query))
            || self.record_id.to_string() == query.trim_start_matches('#')
    }
}

/// Tables the audit log records, with the name people know each by.
const RECORD_KINDS: [(&str, &str); 9] = [
    ("products", "Product"),
    ("suppliers", "Supplier"),
    ("price_book_entries", "Price"),
    ("quotations", "Quotation"),
    ("quotation_items", "Quotation line"),
    ("projects", "Project"),
    ("stock_entries", "Stock movement"),
    ("users", "User"),
    ("settings", "Setting"),
];

/// What a table's rows are called, such as "Stock movement" for `stock_entries`.
#[must_use]
pub fn record_kind(table_name: &str) -> &str {
    RECORD_KINDS
        .iter()
        .find(|(table, _)| *table == table_name)
        .map_or(table_name, |(_, kind)| kind)
}

/// Tables whose record kind contains `query` (case ignored), so "stock movement" finds
/// `stock_entries` when searching the database.
#[must_use]
pub fn tables_with_kind_matching(query: &str) -> Vec<&'static str> {
    let query = query.trim().to_lowercase();
    RECORD_KINDS
        .iter()
        .filter(|(_, kind)| !query.is_empty() && kind.to_lowercase().contains(&query))
        .map(|(table, _)| *table)
        .collect()
}

fn sentence_case(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

fn display(value: &Value) -> String {
    match value {
        Value::Null => "—".into(),
        Value::String(text) => text.clone(),
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(action: &str, old: Option<&str>, new: Option<&str>) -> AuditEntry {
        AuditEntry {
            id: 1,
            table_name: "products".into(),
            record_id: 7,
            action: action.into(),
            changed_by: "admin".into(),
            changed_at: "2026-12-11T10:00:00Z".into(),
            old_value: old.map(Into::into),
            new_value: new.map(Into::into),
        }
    }

    #[test]
    fn update_lists_only_changed_fields() {
        let changes = entry(
            "update",
            Some(r#"{"id":7,"name":"Camera","unit":"pcs","end_of_life":false,"updated_at":"a"}"#),
            Some(
                r#"{"id":7,"name":"Dome camera","unit":"pcs","end_of_life":true,"updated_at":"b"}"#,
            ),
        )
        .changes();
        assert_eq!(
            changes,
            [
                FieldChange {
                    field: "end_of_life".into(),
                    before: Some("no".into()),
                    after: Some("yes".into()),
                },
                FieldChange {
                    field: "name".into(),
                    before: Some("Camera".into()),
                    after: Some("Dome camera".into()),
                },
            ]
        );
    }

    #[test]
    fn create_shows_every_field_as_new() {
        let changes = entry("create", None, Some(r#"{"name":"Camera","notes":null}"#)).changes();
        assert_eq!(changes.len(), 2);
        assert!(changes.iter().all(|change| change.before.is_none()));
        assert_eq!(changes[1].after.as_deref(), Some("—"));
    }

    #[test]
    fn unreadable_values_give_no_fields() {
        assert!(entry("update", Some("not json"), Some("[1,2]"))
            .changes()
            .is_empty());
    }

    #[test]
    fn labels_are_readable() {
        let mut audit = entry("update_permissions", None, None);
        assert_eq!(audit.action_label(), "Changed permissions");
        audit.action = "archive_all".into();
        assert_eq!(audit.action_label(), "Archive all");
        audit.table_name = "price_book_entries".into();
        assert_eq!(audit.record_kind(), "Price");
    }

    #[test]
    fn legacy_uppercase_actions_read_like_new_ones() {
        let legacy = entry("CREATE", None, None);
        assert_eq!(legacy.action_key(), "create");
        assert_eq!(legacy.action_label(), "Created");
        assert_eq!(tables_with_kind_matching("stock move"), ["stock_entries"]);
        assert!(tables_with_kind_matching(" ").is_empty());
    }

    #[test]
    fn matches_user_kind_action_or_record_number() {
        let audit = entry("delete", None, None);
        assert!(audit.matches("ADMIN"));
        assert!(audit.matches("product"));
        assert!(audit.matches("#7"));
        assert!(audit.matches(""));
        assert!(!audit.matches("supplier"));
    }
}
