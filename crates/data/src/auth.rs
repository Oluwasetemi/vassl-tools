use anyhow::{bail, Context as _, Result};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use rand_core::OsRng;
use rusqlite::{params, Connection};
use vassl_tools_core::AuthUser;

use crate::audit::log_audit;

pub fn hash_password(plain: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| anyhow::anyhow!("password hash failed: {err}"))
}

pub fn verify_password(plain: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(plain.as_bytes(), &parsed)
        .is_ok()
}

pub fn user_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))?)
}

pub fn list_users(conn: &Connection) -> Result<Vec<AuthUser>> {
    let mut stmt = conn.prepare(
        "SELECT id, username, is_admin, can_inventory, can_pricebook, can_quotations, \
         allow_delete, allow_price_edit, must_change_password, is_active \
         FROM users ORDER BY id",
    )?;
    let users = stmt
        .query_map([], user_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(users)
}

pub fn verify_credentials(
    conn: &Connection,
    username: &str,
    password: &str,
) -> Result<Option<AuthUser>> {
    let mut stmt = conn.prepare(
        "SELECT id, username, password_hash, is_admin, can_inventory, can_pricebook, can_quotations, \
         allow_delete, allow_price_edit, must_change_password, is_active \
         FROM users WHERE username = ?1 AND is_active = 1",
    )?;
    let mut rows = stmt.query([username])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let hash: String = row.get(2)?;
    if !verify_password(password, &hash) {
        return Ok(None);
    }
    Ok(Some(AuthUser {
        id: row.get(0)?,
        username: row.get(1)?,
        is_admin: row.get::<_, i64>(3)? != 0,
        can_inventory: row.get::<_, i64>(4)? != 0,
        can_pricebook: row.get::<_, i64>(5)? != 0,
        can_quotations: row.get::<_, i64>(6)? != 0,
        allow_delete: row.get::<_, i64>(7)? != 0,
        allow_price_edit: row.get::<_, i64>(8)? != 0,
        must_change_password: row.get::<_, i64>(9)? != 0,
        is_active: row.get::<_, i64>(10)? != 0,
    }))
}

pub fn create_admin_user(conn: &Connection, username: &str, password: &str) -> Result<AuthUser> {
    create_user(conn, username, password, true, true, true, true, true, true)
}

#[allow(clippy::too_many_arguments)]
pub fn create_user(
    conn: &Connection,
    username: &str,
    password: &str,
    is_admin: bool,
    can_inventory: bool,
    can_pricebook: bool,
    can_quotations: bool,
    allow_delete: bool,
    allow_price_edit: bool,
) -> Result<AuthUser> {
    if username.trim().len() < 3 {
        bail!("username must be at least 3 characters");
    }
    if password.len() < 6 {
        bail!("password must be at least 6 characters");
    }
    let hash = hash_password(password)?;
    let now = chrono::Utc::now().to_rfc3339();
    conn.execute(
        "INSERT INTO users (username, password_hash, is_admin, can_inventory, can_pricebook, can_quotations, \
         allow_delete, allow_price_edit, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![username.trim(), hash, bool_i64(is_admin), bool_i64(can_inventory), bool_i64(can_pricebook), bool_i64(can_quotations), bool_i64(allow_delete), bool_i64(allow_price_edit), now],
    )?;
    let user = get_user(conn, conn.last_insert_rowid())?;
    log_audit(
        conn,
        "users",
        user.id,
        "create",
        Option::<&AuthUser>::None,
        Some(&user),
    )?;
    Ok(user)
}

#[allow(clippy::too_many_arguments)]
pub fn update_user_permissions(
    conn: &Connection,
    id: i64,
    can_inventory: bool,
    can_pricebook: bool,
    can_quotations: bool,
    allow_delete: bool,
    allow_price_edit: bool,
) -> Result<AuthUser> {
    let old = get_user(conn, id)?;
    conn.execute(
        "UPDATE users SET can_inventory = ?1, can_pricebook = ?2, can_quotations = ?3, \
         allow_delete = ?4, allow_price_edit = ?5 WHERE id = ?6 AND is_admin = 0",
        params![
            bool_i64(can_inventory),
            bool_i64(can_pricebook),
            bool_i64(can_quotations),
            bool_i64(allow_delete),
            bool_i64(allow_price_edit),
            id
        ],
    )?;
    let updated = get_user(conn, id)?;
    log_audit(
        conn,
        "users",
        id,
        "update_permissions",
        Some(&old),
        Some(&updated),
    )?;
    Ok(updated)
}

pub fn set_user_active(conn: &Connection, id: i64, active: bool) -> Result<AuthUser> {
    let old = get_user(conn, id)?;
    conn.execute(
        "UPDATE users SET is_active = ?1 WHERE id = ?2 AND is_admin = 0",
        params![bool_i64(active), id],
    )?;
    let updated = get_user(conn, id)?;
    log_audit(
        conn,
        "users",
        id,
        if active { "reactivate" } else { "deactivate" },
        Some(&old),
        Some(&updated),
    )?;
    Ok(updated)
}

pub fn reset_password(conn: &Connection, id: i64, password: &str) -> Result<()> {
    let hash = hash_password(password)?;
    conn.execute(
        "UPDATE users SET password_hash = ?1, must_change_password = 1 WHERE id = ?2",
        params![hash, id],
    )?;
    log_audit(
        conn,
        "users",
        id,
        "reset_password",
        Option::<&AuthUser>::None,
        Option::<&AuthUser>::None,
    )?;
    Ok(())
}

pub fn change_password(
    conn: &Connection,
    id: i64,
    old_password: &str,
    new_password: &str,
) -> Result<()> {
    let stored: String = conn
        .query_row(
            "SELECT password_hash FROM users WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .with_context(|| format!("user {id} not found"))?;
    if !verify_password(old_password, &stored) {
        bail!("current password is incorrect");
    }
    let hash = hash_password(new_password)?;
    conn.execute(
        "UPDATE users SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
        params![hash, id],
    )?;
    log_audit(
        conn,
        "users",
        id,
        "change_password",
        Option::<&AuthUser>::None,
        Option::<&AuthUser>::None,
    )?;
    Ok(())
}

pub fn get_user(conn: &Connection, id: i64) -> Result<AuthUser> {
    Ok(conn.query_row(
        "SELECT id, username, is_admin, can_inventory, can_pricebook, can_quotations, \
         allow_delete, allow_price_edit, must_change_password, is_active FROM users WHERE id = ?1",
        [id],
        user_from_row,
    )?)
}

fn user_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuthUser> {
    Ok(AuthUser {
        id: row.get(0)?,
        username: row.get(1)?,
        is_admin: row.get::<_, i64>(2)? != 0,
        can_inventory: row.get::<_, i64>(3)? != 0,
        can_pricebook: row.get::<_, i64>(4)? != 0,
        can_quotations: row.get::<_, i64>(5)? != 0,
        allow_delete: row.get::<_, i64>(6)? != 0,
        allow_price_edit: row.get::<_, i64>(7)? != 0,
        must_change_password: row.get::<_, i64>(8)? != 0,
        is_active: row.get::<_, i64>(9)? != 0,
    })
}

fn bool_i64(value: bool) -> i64 {
    if value {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migrate;

    #[test]
    fn auth_user_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        assert_eq!(user_count(&conn).unwrap(), 0);
        let user = create_admin_user(&conn, "admin", "secret123").unwrap();
        assert!(user.is_admin);
        assert!(verify_credentials(&conn, "admin", "secret123")
            .unwrap()
            .is_some());
        assert!(verify_credentials(&conn, "admin", "wrong")
            .unwrap()
            .is_none());
        change_password(&conn, user.id, "secret123", "newsecret").unwrap();
        assert!(verify_credentials(&conn, "admin", "newsecret")
            .unwrap()
            .is_some());
    }
}
