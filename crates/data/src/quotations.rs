use anyhow::{Context as _, Result};
use rusqlite::{params, Connection};
use vassl_tools_core::Validate as _;
use vassl_tools_core::{
    NewQuotation, NewQuotationItem, Permission, Quotation, QuotationItem, QuotationStatus,
};

use crate::{
    audit::log_audit, get_setting, session, set_setting, stock_entries::record_project_movement,
    unique_violation, write,
};

const QUOTATION_COLUMNS: &str = "id, project_id, reference_number, status, notes, \
     quotation_date, exchange_rate_jmd, discount_percent, gct_percent, validity_days, created_by, \
     created_at, updated_at";

const ITEM_COLUMNS: &str = "id, quotation_id, product_id, description, quantity, unit, \
     unit_price_usd, discount_percent, total_usd";

/// Needs the Quotations permission (see the crate's read policy).
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn list_quotations(conn: &Connection) -> Result<Vec<Quotation>> {
    session::require(conn, &[Permission::Quotations])?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {QUOTATION_COLUMNS} FROM quotations ORDER BY updated_at DESC, id DESC"
    ))?;
    let rows = stmt
        .query_map([], quotation_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub(crate) fn list_quotations_for_project(
    conn: &Connection,
    project_id: i64,
) -> Result<Vec<Quotation>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {QUOTATION_COLUMNS} FROM quotations WHERE project_id = ?1 ORDER BY id"
    ))?;
    let rows = stmt
        .query_map([project_id], quotation_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn create_quotation(conn: &Connection, quote: NewQuotation) -> Result<Quotation> {
    write(conn, |conn| {
        let author = session::require(conn, &[Permission::Quotations])?;
        quote.validate()?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO quotations (project_id, reference_number, status, notes, quotation_date, \
             exchange_rate_jmd, discount_percent, gct_percent, validity_days, created_by, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                quote.project_id,
                quote.reference_number,
                quote.status.slug(),
                quote.notes,
                quote.quotation_date,
                quote.exchange_rate_jmd,
                quote.discount_percent,
                quote.gct_percent,
                quote.validity_days,
                author.username,
                now,
                now,
            ],
        )
        .map_err(unique_violation(format!(
            "The reference \"{}\" is already used by another quotation.",
            quote.reference_number
        )))?;
        let id = conn.last_insert_rowid();
        record_quotation_sequence(conn, &quote.reference_number)?;
        let created = get_quotation(conn, id)?;
        log_audit(
            conn,
            "quotations",
            id,
            "create",
            Option::<&Quotation>::None,
            Some(&created),
        )?;
        Ok(created)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn update_quotation(conn: &Connection, id: i64, quote: NewQuotation) -> Result<Quotation> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        quote.validate()?;
        let old = get_quotation(conn, id)?;
        let now = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "UPDATE quotations SET project_id = ?1, reference_number = ?2, status = ?3, notes = ?4, \
             quotation_date = ?5, exchange_rate_jmd = ?6, discount_percent = ?7, gct_percent = ?8, \
             validity_days = ?9, updated_at = ?10 WHERE id = ?11",
            params![
                quote.project_id,
                quote.reference_number,
                quote.status.slug(),
                quote.notes,
                quote.quotation_date,
                quote.exchange_rate_jmd,
                quote.discount_percent,
                quote.gct_percent,
                quote.validity_days,
                now,
                id,
            ],
        )
        .map_err(unique_violation(format!(
            "The reference \"{}\" is already used by another quotation.",
            quote.reference_number
        )))?;
        let updated = get_quotation(conn, id)?;
        log_audit(conn, "quotations", id, "update", Some(&old), Some(&updated))?;
        sync_stock_on_status_change(conn, &old, &updated)?;
        Ok(updated)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, `id` does not exist, or the
/// database cannot be read or written.
pub fn delete_quotation(conn: &Connection, id: i64) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations, Permission::Delete])?;
        let old = get_quotation(conn, id)?;
        if old.status.holds_stock() {
            move_items_stock(conn, &old, StockMove::Return, "deleted")?;
        }
        // Cascaded lines leave the table with the quotation; record each so history stays whole.
        for item in list_quotation_items(conn, id)? {
            log_audit(
                conn,
                "quotation_items",
                item.id,
                "delete",
                Some(&item),
                None::<&QuotationItem>,
            )?;
        }
        conn.execute("DELETE FROM quotations WHERE id = ?1", [id])?;
        log_audit(
            conn,
            "quotations",
            id,
            "delete",
            Some(&old),
            Option::<&Quotation>::None,
        )?;
        Ok(())
    })
}

/// Needs the Quotations permission (see the crate's read policy).
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, `id` does not exist, or the
/// database cannot be read.
pub fn get_quotation(conn: &Connection, id: i64) -> Result<Quotation> {
    session::require(conn, &[Permission::Quotations])?;
    Ok(conn.query_row(
        &format!("SELECT {QUOTATION_COLUMNS} FROM quotations WHERE id = ?1"),
        [id],
        quotation_from_row,
    )?)
}

/// Proposes the next free reference such as `VASSL-2026-0004` for the configured prefix.
///
/// Numbers continue from the highest one in use this year, so deleting a quotation never makes
/// the next proposal collide with one that still exists.
/// The business keeps Jamaica time, UTC−5 all year (no daylight saving). Quote numbers follow
/// its calendar, not UTC (which turns the year at 7 pm on 31 December) nor whatever time zone a
/// particular computer is set to.
const BUSINESS_UTC_OFFSET_SECS: i32 = -5 * 3600;

/// The business's calendar year at `now`.
fn business_year(now: chrono::DateTime<chrono::Utc>) -> i32 {
    use chrono::Datelike as _;
    let offset = chrono::FixedOffset::east_opt(BUSINESS_UTC_OFFSET_SECS).expect("valid offset");
    now.with_timezone(&offset).year()
}

/// The next free quotation number for this business year, such as `VASSL-2026-0042`.
/// Needs the Quotations permission (see the crate's read policy).
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the year's sequence is exhausted,
/// or the database cannot be read.
pub fn next_quotation_reference(conn: &Connection) -> Result<String> {
    session::require(conn, &[Permission::Quotations])?;
    let year = business_year(chrono::Utc::now());
    let prefix_setting = crate::get_setting(conn, "quotations.prefix")?
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "VASSL".into());
    let prefix = format!("{}-{year}-", prefix_setting.trim());

    // substr() compares the prefix literally; LIKE would treat `_` and `%` in it as wildcards.
    let mut stmt = conn.prepare(
        "SELECT reference_number FROM quotations \
         WHERE substr(reference_number, 1, length(?1)) = ?1",
    )?;
    let highest_in_table = stmt
        .query_map([&prefix], |row| row.get::<_, String>(0))?
        .filter_map(|reference| reference.ok())
        .filter_map(|reference| reference_sequence(&prefix, &reference))
        .max()
        .unwrap_or(0);
    let seq_key = sequence_setting_key(&prefix);
    let persisted = get_setting(conn, &seq_key)?
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0);
    let next = highest_in_table
        .max(persisted)
        .checked_add(1)
        .context("Quotation sequence number overflowed")?;
    Ok(format!("{prefix}{next:04}"))
}

fn sequence_setting_key(prefix_with_dash: &str) -> String {
    format!("quotations.seq.{prefix_with_dash}")
}

fn record_quotation_sequence(conn: &Connection, reference_number: &str) -> Result<()> {
    let Some((head, tail)) = reference_number.rsplit_once('-') else {
        return Ok(());
    };
    if tail.is_empty() || !tail.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(());
    }
    let Ok(seq) = tail.parse::<u32>() else {
        return Ok(());
    };
    let key = sequence_setting_key(&format!("{head}-"));
    let previous = get_setting(conn, &key)?
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(0);
    if seq > previous {
        set_setting(conn, &key, &seq.to_string())?;
    }
    Ok(())
}

fn reference_sequence(prefix: &str, reference: &str) -> Option<u32> {
    let suffix = reference.strip_prefix(prefix)?;
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok()
}

/// Changes only the status, taking stock out on acceptance and putting it back when an accepted
/// quotation is reopened or rejected.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, `id` does not exist, the quote's
/// values are invalid, or the database cannot be read or written.
pub fn set_quotation_status(
    conn: &Connection,
    id: i64,
    status: QuotationStatus,
) -> Result<Quotation> {
    write(conn, |conn| {
        let old = get_quotation(conn, id)?;
        update_quotation(
            conn,
            id,
            NewQuotation {
                project_id: old.project_id,
                reference_number: old.reference_number.clone(),
                status,
                notes: old.notes.clone(),
                quotation_date: old.quotation_date.clone(),
                exchange_rate_jmd: old.exchange_rate_jmd,
                discount_percent: old.discount_percent,
                gct_percent: old.gct_percent,
                validity_days: old.validity_days,
            },
        )
    })
}

#[derive(Clone, Copy)]
enum StockMove {
    Take,
    Return,
}

impl StockMove {
    fn signed(self, quantity: f64) -> f64 {
        match self {
            Self::Take => -quantity,
            Self::Return => quantity,
        }
    }
}

/// Keeps stock in step with an edit: accepting takes the lines' stock for the project,
/// reopening gives it back to the project it was taken for, and moving an accepted quotation to
/// another project moves its stock with it.
fn sync_stock_on_status_change(conn: &Connection, old: &Quotation, new: &Quotation) -> Result<()> {
    // Stock already taken was booked to the old project, whatever the edit changed.
    let as_booked = Quotation {
        project_id: old.project_id,
        ..new.clone()
    };
    match (old.status.holds_stock(), new.status.holds_stock()) {
        (false, true) => move_items_stock(conn, new, StockMove::Take, "accepted"),
        (true, false) => {
            let reason = if new.status == QuotationStatus::Rejected {
                "rejected"
            } else {
                "reopened"
            };
            move_items_stock(conn, &as_booked, StockMove::Return, reason)
        }
        (true, true) if old.project_id != new.project_id => {
            move_items_stock(
                conn,
                &as_booked,
                StockMove::Return,
                "moved to another project",
            )?;
            move_items_stock(conn, new, StockMove::Take, "moved from another project")
        }
        _ => Ok(()),
    }
}

fn move_items_stock(
    conn: &Connection,
    quotation: &Quotation,
    direction: StockMove,
    reason: &str,
) -> Result<()> {
    for item in list_quotation_items(conn, quotation.id)? {
        move_item_stock(conn, quotation, &item, direction, reason)?;
    }
    Ok(())
}

fn move_item_stock(
    conn: &Connection,
    quotation: &Quotation,
    item: &QuotationItem,
    direction: StockMove,
    reason: &str,
) -> Result<()> {
    let Some(product_id) = item.product_id else {
        return Ok(());
    };
    record_project_movement(
        conn,
        product_id,
        direction.signed(item.quantity),
        quotation.project_id,
        format!("Quotation {} {reason}", quotation.reference_number),
    )?;
    Ok(())
}

/// Bumps `updated_at` so the quotation moves to the top of the list after an item change.
fn touch(conn: &Connection, quotation_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE quotations SET updated_at = ?1 WHERE id = ?2",
        params![chrono::Utc::now().to_rfc3339(), quotation_id],
    )?;
    Ok(())
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn add_quotation_item(conn: &Connection, item: NewQuotationItem) -> Result<QuotationItem> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        item.validate()?;
        let quotation = get_quotation(conn, item.quotation_id)?;
        conn.execute(
            &format!(
                "INSERT INTO quotation_items ({}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                ITEM_COLUMNS.trim_start_matches("id, ")
            ),
            params![
                item.quotation_id,
                item.product_id,
                item.description,
                item.quantity,
                item.unit,
                item.unit_price_usd,
                item.discount_percent,
                item.total_usd(),
            ],
        )?;
        let created = get_quotation_item(conn, conn.last_insert_rowid())?;
        log_audit(
            conn,
            "quotation_items",
            created.id,
            "create",
            None::<&QuotationItem>,
            Some(&created),
        )?;
        if quotation.status.holds_stock() {
            move_item_stock(conn, &quotation, &created, StockMove::Take, "item added")?;
        }
        touch(conn, quotation.id)?;
        Ok(created)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn update_quotation_item(
    conn: &Connection,
    id: i64,
    item: NewQuotationItem,
) -> Result<QuotationItem> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        item.validate()?;
        let old = get_quotation_item(conn, id)?;
        let quotation = get_quotation(conn, old.quotation_id)?;
        conn.execute(
            "UPDATE quotation_items SET product_id = ?1, description = ?2, quantity = ?3, \
             unit = ?4, unit_price_usd = ?5, discount_percent = ?6, total_usd = ?7 WHERE id = ?8",
            params![
                item.product_id,
                item.description,
                item.quantity,
                item.unit,
                item.unit_price_usd,
                item.discount_percent,
                item.total_usd(),
                id,
            ],
        )?;
        let updated = get_quotation_item(conn, id)?;
        log_audit(
            conn,
            "quotation_items",
            id,
            "update",
            Some(&old),
            Some(&updated),
        )?;
        if quotation.status.holds_stock() {
            move_item_stock(conn, &quotation, &old, StockMove::Return, "item changed")?;
            move_item_stock(conn, &quotation, &updated, StockMove::Take, "item changed")?;
        }
        touch(conn, quotation.id)?;
        Ok(updated)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn delete_quotation_item(conn: &Connection, id: i64) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations, Permission::Delete])?;
        let old = get_quotation_item(conn, id)?;
        let quotation = get_quotation(conn, old.quotation_id)?;
        conn.execute("DELETE FROM quotation_items WHERE id = ?1", [id])?;
        log_audit(
            conn,
            "quotation_items",
            id,
            "delete",
            Some(&old),
            None::<&QuotationItem>,
        )?;
        if quotation.status.holds_stock() {
            move_item_stock(conn, &quotation, &old, StockMove::Return, "item removed")?;
        }
        touch(conn, quotation.id)?;
        Ok(())
    })
}

/// Every quotation line that links to `product_id`, for audit records when it is deleted.
pub(crate) fn items_for_product(conn: &Connection, product_id: i64) -> Result<Vec<QuotationItem>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ITEM_COLUMNS} FROM quotation_items WHERE product_id = ?1 ORDER BY id"
    ))?;
    let items = stmt
        .query_map([product_id], quotation_item_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(items)
}

/// Needs the Quotations permission (see the crate's read policy).
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn list_quotation_items(conn: &Connection, quotation_id: i64) -> Result<Vec<QuotationItem>> {
    session::require(conn, &[Permission::Quotations])?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {ITEM_COLUMNS} FROM quotation_items WHERE quotation_id = ?1 ORDER BY id"
    ))?;
    let rows = stmt
        .query_map([quotation_id], quotation_item_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Needs the Quotations permission (see the crate's read policy).
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, `id` does not exist, or the
/// database cannot be read.
pub fn get_quotation_item(conn: &Connection, id: i64) -> Result<QuotationItem> {
    session::require(conn, &[Permission::Quotations])?;
    Ok(conn.query_row(
        &format!("SELECT {ITEM_COLUMNS} FROM quotation_items WHERE id = ?1"),
        [id],
        quotation_item_from_row,
    )?)
}

fn quotation_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Quotation> {
    let status: String = row.get(3)?;
    Ok(Quotation {
        id: row.get(0)?,
        project_id: row.get(1)?,
        reference_number: row.get(2)?,
        status: QuotationStatus::from_slug(&status).unwrap_or(QuotationStatus::Draft),
        notes: row.get(4)?,
        quotation_date: row.get(5)?,
        exchange_rate_jmd: row.get(6)?,
        discount_percent: row.get(7)?,
        gct_percent: row.get(8)?,
        validity_days: row.get(9)?,
        created_by: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn quotation_item_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<QuotationItem> {
    Ok(QuotationItem {
        id: row.get(0)?,
        quotation_id: row.get(1)?,
        product_id: row.get(2)?,
        description: row.get(3)?,
        quantity: row.get(4)?,
        unit: row.get(5)?,
        unit_price_usd: row.get(6)?,
        discount_percent: row.get(7)?,
        total_usd: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        current_stock_for_product, delete_project, get_project, list_projects, set_setting,
        stock_entries::create_stock_entry,
        test_support::{product, project, signed_in_conn as signed_in},
    };
    use vassl_tools_core::{AcquisitionType, NewStockEntry};

    fn quote(conn: &Connection, reference: String) -> NewQuotation {
        let project_id = match list_projects(conn).unwrap().first() {
            Some(existing) => existing.id,
            None => project(conn, "General").id,
        };
        NewQuotation {
            project_id,
            reference_number: reference,
            status: QuotationStatus::Draft,
            notes: None,
            quotation_date: None,
            exchange_rate_jmd: 157.5,
            discount_percent: 0.0,
            gct_percent: 15.0,
            validity_days: 30,
        }
    }

    #[test]
    fn reference_numbers_skip_past_deleted_quotations() {
        let conn = signed_in();
        let mut ids = Vec::new();
        for _ in 0..3 {
            let reference = next_quotation_reference(&conn).unwrap();
            ids.push(create_quotation(&conn, quote(&conn, reference)).unwrap().id);
        }
        delete_quotation(&conn, ids[1]).unwrap();

        let next = next_quotation_reference(&conn).unwrap();
        assert!(next.ends_with("-0004"), "{next}");
        create_quotation(&conn, quote(&conn, next)).unwrap();
    }

    #[test]
    fn deleting_highest_quotation_does_not_reuse_reference() {
        let conn = signed_in();
        let first_ref = next_quotation_reference(&conn).unwrap();
        let first = create_quotation(&conn, quote(&conn, first_ref)).unwrap();
        let second_ref = next_quotation_reference(&conn).unwrap();
        let second = create_quotation(&conn, quote(&conn, second_ref.clone())).unwrap();
        assert_ne!(first.id, second.id);

        delete_quotation(&conn, second.id).unwrap();
        let next = next_quotation_reference(&conn).unwrap();
        assert!(next.ends_with("-0003"), "{next}");
        assert_ne!(next, second_ref);
    }

    #[test]
    fn quote_numbers_turn_the_year_at_midnight_in_jamaica_not_utc() {
        let at = |text: &str| text.parse::<chrono::DateTime<chrono::Utc>>().unwrap();
        // 8 pm on 31 December in Kingston is already 1 January in UTC.
        assert_eq!(business_year(at("2027-01-01T01:00:00Z")), 2026);
        assert_eq!(business_year(at("2027-01-01T05:00:00Z")), 2027);
    }

    #[test]
    fn next_quotation_reference_checks_u32_overflow() {
        let conn = signed_in();
        let year = business_year(chrono::Utc::now());
        create_quotation(&conn, quote(&conn, format!("VASSL-{year}-{}", u32::MAX))).unwrap();
        let err = next_quotation_reference(&conn).unwrap_err();
        assert!(err.to_string().contains("overflowed"), "{err:#}");
    }

    #[test]
    fn reading_quotations_needs_the_quotations_permission() {
        let conn = signed_in();
        let seeded = create_quotation(&conn, quote(&conn, "R-0".into())).unwrap();
        let seeded_item = add_quotation_item(&conn, line(seeded.id, None, 1.0)).unwrap();
        crate::create_user(
            &conn,
            &crate::NewUser {
                username: "storekeeper".into(),
                password: "password1".into(),
                is_admin: false,
                permissions: vassl_tools_core::Permissions {
                    inventory: true,
                    ..Default::default()
                },
            },
        )
        .unwrap();
        crate::sign_out(&conn).unwrap();
        crate::sign_in(&conn, "storekeeper", "password1")
            .unwrap()
            .unwrap();
        crate::change_own_password(&conn, "password1", "storekeep1").unwrap();
        // Lookup lists stay readable; quotations and single quotation helpers do not.
        assert!(crate::list_products(&conn).is_ok());
        assert!(list_quotations(&conn).is_err());
        assert!(get_quotation(&conn, seeded.id).is_err());
        assert!(get_quotation_item(&conn, seeded_item.id).is_err());
        assert!(next_quotation_reference(&conn).is_err());
        crate::sign_out(&conn).unwrap();
        assert!(crate::list_products(&conn).is_err());
        assert!(get_quotation(&conn, seeded.id).is_err());
        assert!(get_quotation_item(&conn, seeded_item.id).is_err());
        assert!(next_quotation_reference(&conn).is_err());
    }

    #[test]
    fn invalid_records_are_refused_without_a_form() {
        let conn = signed_in();
        let mut bad_quote = quote(&conn, "R-9".into());
        bad_quote.exchange_rate_jmd = f64::INFINITY;
        let err = create_quotation(&conn, bad_quote).unwrap_err();
        assert_eq!(err.to_string(), "Exchange rate must be greater than 0.");

        let q = create_quotation(&conn, quote(&conn, "R-10".into())).unwrap();
        let err = add_quotation_item(&conn, line(q.id, None, 0.0)).unwrap_err();
        assert_eq!(err.to_string(), "Quantity must be a number greater than 0.");
        assert!(list_quotation_items(&conn, q.id).unwrap().is_empty());
    }

    #[test]
    fn delete_quotation_item_requires_delete_permission() {
        let conn = signed_in();
        let q = create_quotation(&conn, quote(&conn, "R-1".into())).unwrap();
        let item = add_quotation_item(&conn, line(q.id, None, 1.0)).unwrap();

        crate::create_user(
            &conn,
            &crate::NewUser {
                username: "clerk".into(),
                password: "password1".into(),
                is_admin: false,
                permissions: vassl_tools_core::Permissions {
                    quotations: true,
                    delete: false,
                    ..Default::default()
                },
            },
        )
        .unwrap();
        crate::sign_in(&conn, "clerk", "password1")
            .unwrap()
            .unwrap();
        crate::change_own_password(&conn, "password1", "clerkpass1").unwrap();

        let err = delete_quotation_item(&conn, item.id).unwrap_err();
        assert!(
            matches!(
                err.downcast_ref::<crate::AccessError>(),
                Some(crate::AccessError::Denied(Permission::Delete))
            ),
            "{err:#}"
        );
    }

    #[test]
    fn reference_prefix_is_matched_literally() {
        let conn = signed_in();
        set_setting(&conn, "quotations.prefix", "Q_").unwrap();
        let year = business_year(chrono::Utc::now());
        // `QX-…` would match `Q_-…` under LIKE.
        create_quotation(&conn, quote(&conn, format!("QX-{year}-0042"))).unwrap();
        assert_eq!(
            next_quotation_reference(&conn).unwrap(),
            format!("Q_-{year}-0001")
        );
    }

    #[test]
    fn created_by_comes_from_the_session_and_survives_edits() {
        let conn = signed_in();
        let created = create_quotation(&conn, quote(&conn, "R-1".into())).unwrap();
        assert_eq!(created.created_by, "admin");
        let mut edit = quote(&conn, "R-1".into());
        edit.notes = Some("revised".into());
        let updated = update_quotation(&conn, created.id, edit).unwrap();
        assert_eq!(updated.created_by, "admin");
    }

    #[test]
    fn reference_sequence_ignores_non_numeric_suffixes() {
        assert_eq!(reference_sequence("V-2026-", "V-2026-0012"), Some(12));
        assert_eq!(reference_sequence("V-2026-", "V-2026-12a"), None);
        assert_eq!(reference_sequence("V-2026-", "V-2026-"), None);
    }

    fn line(quotation_id: i64, product_id: Option<i64>, quantity: f64) -> NewQuotationItem {
        NewQuotationItem {
            quotation_id,
            product_id,
            description: "Dome camera".into(),
            quantity,
            unit: Some("pcs".into()),
            unit_price_usd: 50.0,
            discount_percent: 10.0,
        }
    }

    fn restock(conn: &Connection, product_id: i64, quantity: f64) {
        create_stock_entry(
            conn,
            NewStockEntry {
                product_id,
                quantity,
                unit_cost_usd: 20.0,
                supplier: None,
                acquired_at: "2026-01-01T00:00:00Z".into(),
                acquisition_type: AcquisitionType::Restock,
                project_id: None,
                invoice_ref: None,
                notes: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn items_are_added_edited_and_removed_with_server_side_totals() {
        let conn = signed_in();
        let q = create_quotation(&conn, quote(&conn, "R-1".into())).unwrap();
        let item = add_quotation_item(&conn, line(q.id, None, 2.0)).unwrap();
        assert_eq!(item.total_usd, 90.0);

        let mut edit = line(q.id, None, 4.0);
        edit.discount_percent = 0.0;
        let edited = update_quotation_item(&conn, item.id, edit).unwrap();
        assert_eq!(edited.total_usd, 200.0);

        delete_quotation_item(&conn, item.id).unwrap();
        assert!(list_quotation_items(&conn, q.id).unwrap().is_empty());
        let audited: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM audit_log WHERE table_name = 'quotation_items'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(audited, 3);
    }

    #[test]
    fn accepting_takes_stock_and_reopening_returns_it() {
        let conn = signed_in();
        let camera = product(&conn, "CAM-1").id;
        restock(&conn, camera, 10.0);
        let q = create_quotation(&conn, quote(&conn, "R-1".into())).unwrap();
        let item = add_quotation_item(&conn, line(q.id, Some(camera), 3.0)).unwrap();
        add_quotation_item(&conn, line(q.id, None, 1.0)).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 10.0);

        set_quotation_status(&conn, q.id, QuotationStatus::Accepted).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 7.0);
        // Saving again while accepted must not take stock twice.
        set_quotation_status(&conn, q.id, QuotationStatus::Accepted).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 7.0);

        update_quotation_item(&conn, item.id, line(q.id, Some(camera), 5.0)).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 5.0);
        add_quotation_item(&conn, line(q.id, Some(camera), 1.0)).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 4.0);
        delete_quotation_item(&conn, item.id).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 9.0);

        set_quotation_status(&conn, q.id, QuotationStatus::Sent).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 10.0);

        set_quotation_status(&conn, q.id, QuotationStatus::Accepted).unwrap();
        set_quotation_status(&conn, q.id, QuotationStatus::Rejected).unwrap();
        let last_note = crate::list_stock_entries_for_product(&conn, camera)
            .unwrap()
            .into_iter()
            .next()
            .and_then(|entry| entry.notes)
            .unwrap_or_default();
        assert!(last_note.contains("rejected"), "{last_note}");
    }

    /// Net quantity of `product` booked against `project` by stock movements.
    fn booked_to(conn: &Connection, product: i64, project: i64) -> f64 {
        conn.query_row(
            "SELECT COALESCE(SUM(quantity), 0) FROM stock_entries \
             WHERE product_id = ?1 AND project_id = ?2",
            [product, project],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn moving_or_reopening_an_accepted_quotation_settles_stock_with_the_right_project() {
        let conn = signed_in();
        let camera = product(&conn, "CAM-1").id;
        restock(&conn, camera, 10.0);
        let first = project(&conn, "First site").id;
        let second = project(&conn, "Second site").id;
        let mut new = quote(&conn, "R-1".into());
        new.project_id = first;
        let q = create_quotation(&conn, new.clone()).unwrap();
        add_quotation_item(&conn, line(q.id, Some(camera), 3.0)).unwrap();
        set_quotation_status(&conn, q.id, QuotationStatus::Accepted).unwrap();
        assert_eq!(booked_to(&conn, camera, first), -3.0);

        // Moved while accepted: the stock moves too, and on hand is unchanged.
        let mut moved = new.clone();
        moved.status = QuotationStatus::Accepted;
        moved.project_id = second;
        update_quotation(&conn, q.id, moved.clone()).unwrap();
        assert_eq!(booked_to(&conn, camera, first), 0.0);
        assert_eq!(booked_to(&conn, camera, second), -3.0);
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 7.0);

        // Reopened and moved back in one edit: the second site, which was debited, is credited.
        let mut reopened = moved;
        reopened.status = QuotationStatus::Sent;
        reopened.project_id = first;
        update_quotation(&conn, q.id, reopened).unwrap();
        assert_eq!(booked_to(&conn, camera, second), 0.0);
        assert_eq!(booked_to(&conn, camera, first), 0.0);
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 10.0);
    }

    fn audited(conn: &Connection, table: &str, action: &str) -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM audit_log WHERE table_name = ?1 AND action = ?2",
            [table, action],
            |row| row.get(0),
        )
        .unwrap()
    }

    #[test]
    fn deletes_record_the_linked_rows_they_remove_or_unlink() {
        let conn = signed_in();
        let camera = product(&conn, "CAM-1").id;
        restock(&conn, camera, 2.0);
        crate::create_price_entry(
            &conn,
            vassl_tools_core::NewPriceEntry {
                product_id: camera,
                quantity: 1.0,
                cost_price_usd: 10.0,
                markup_percent: 25.0,
                effective_date: "2026-12-01".into(),
                notes: None,
                currency: "USD".into(),
            },
        )
        .unwrap();
        let site = project(&conn, "Site");
        let mut new = quote(&conn, "R-1".into());
        new.project_id = site.id;
        let q = create_quotation(&conn, new).unwrap();
        add_quotation_item(&conn, line(q.id, Some(camera), 1.0)).unwrap();
        add_quotation_item(&conn, line(q.id, None, 1.0)).unwrap();

        crate::delete_product(&conn, camera).unwrap();
        assert_eq!(audited(&conn, "price_book_entries", "delete"), 1);
        assert_eq!(audited(&conn, "stock_entries", "delete"), 1);
        assert_eq!(audited(&conn, "quotation_items", "update"), 1);

        delete_project(&conn, site.id).unwrap();
        assert_eq!(audited(&conn, "quotation_items", "delete"), 2);
    }

    #[test]
    fn deleting_an_accepted_quotation_returns_its_stock() {
        let conn = signed_in();
        let camera = product(&conn, "CAM-1").id;
        restock(&conn, camera, 4.0);
        let q = create_quotation(&conn, quote(&conn, "R-1".into())).unwrap();
        add_quotation_item(&conn, line(q.id, Some(camera), 4.0)).unwrap();
        add_quotation_item(&conn, line(q.id, None, 1.0)).unwrap();
        set_quotation_status(&conn, q.id, QuotationStatus::Accepted).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 0.0);

        delete_quotation(&conn, q.id).unwrap();
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 4.0);
        assert_eq!(audited(&conn, "quotation_items", "delete"), 2);
    }

    #[test]
    fn deleting_a_project_removes_its_quotations_and_keeps_stock_history() {
        let conn = signed_in();
        let camera = product(&conn, "CAM-1").id;
        restock(&conn, camera, 4.0);
        let site = project(&conn, "Site");
        let mut new = quote(&conn, "R-1".into());
        new.project_id = site.id;
        let q = create_quotation(&conn, new).unwrap();
        add_quotation_item(&conn, line(q.id, Some(camera), 1.0)).unwrap();
        set_quotation_status(&conn, q.id, QuotationStatus::Accepted).unwrap();

        delete_project(&conn, site.id).unwrap();
        assert!(get_project(&conn, site.id).is_err());
        assert!(get_quotation(&conn, q.id).is_err());
        assert_eq!(current_stock_for_product(&conn, camera).unwrap(), 3.0);
    }
}
