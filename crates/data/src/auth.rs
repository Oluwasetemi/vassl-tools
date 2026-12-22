use anyhow::{bail, Context as _, Result};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use rand_core::OsRng;
use rusqlite::{params, Connection, OptionalExtension as _};
use vassl_tools_core::{AccountStatus, AuthUser, Permission, Permissions};

use crate::{audit::log_audit, session, write};

const MIN_USERNAME_LEN: usize = 3;
const MIN_PASSWORD_LEN: usize = 6;

const USER_COLUMNS: &str = "id, username, is_admin, can_inventory, can_pricebook, can_quotations, \
     allow_delete, allow_price_edit, must_change_password, is_active";

/// A user account to create.
#[derive(Debug, Clone)]
pub struct NewUser {
    pub username: String,
    pub password: String,
    pub is_admin: bool,
    pub permissions: Permissions,
}

/// # Errors
///
/// Fails when Argon2 cannot hash the password.
pub fn hash_password(plain: &str) -> Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(plain.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|err| anyhow::anyhow!("password hash failed: {err}"))
}

#[must_use]
pub fn verify_password(plain: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(plain.as_bytes(), &parsed)
        .is_ok()
}

fn validate_password(password: &str) -> Result<()> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        bail!("Password must be at least {MIN_PASSWORD_LEN} characters.");
    }
    Ok(())
}

/// # Errors
///
/// Fails when the database cannot be read or written.
pub fn user_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))?)
}

/// Every account, oldest first. Requires administrator rights.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn list_users(conn: &Connection) -> Result<Vec<AuthUser>> {
    session::require(conn, &[Permission::Admin])?;
    let mut stmt = conn.prepare(&format!("SELECT {USER_COLUMNS} FROM users ORDER BY id"))?;
    let users = stmt
        .query_map([], user_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(users)
}

/// Checks a username and password and, on success, starts the session for this connection.
///
/// Returns `Ok(None)` for an unknown user, a wrong password or a deactivated account, without
/// saying which, and spends the same hashing work in every case.
///
/// Usernames are matched ignoring case. A database made before that rule may hold two names that
/// differ only in case; those still need the exact spelling.
///
/// After [`FREE_ATTEMPTS`] failures in a row for a name, each further attempt must wait, starting
/// at 30 seconds and doubling up to 15 minutes; a success clears the count.
///
/// # Errors
///
/// Fails while the name is waiting out a lockout, or when the database cannot be read.
pub fn sign_in(conn: &Connection, username: &str, password: &str) -> Result<Option<AuthUser>> {
    sign_in_at(conn, username, password, std::time::Instant::now())
}

fn sign_in_at(
    conn: &Connection,
    username: &str,
    password: &str,
    now: std::time::Instant,
) -> Result<Option<AuthUser>> {
    let username = username.trim();
    let key = username.to_lowercase();
    if let Some(wait) = failures()
        .lock()
        .map_err(|_| anyhow::anyhow!("sign-in state lost"))?
        .wait(&key, now)
    {
        bail!(
            "Too many failed sign-ins for this name. Try again in {}.",
            describe_wait(wait)
        );
    }
    let row = find_active_user(conn, username)?;
    let signed_in = match row {
        Some((id, hash)) if verify_password(password, &hash) => Some(id),
        Some(_) => None,
        None => {
            // Spend the same hashing work as the found-user path so usernames cannot be probed.
            if let Some(dummy) = dummy_hash() {
                // Only the time spent matters here, not the answer.
                let _ = verify_password(password, dummy);
            }
            None
        }
    };
    let mut failures = failures()
        .lock()
        .map_err(|_| anyhow::anyhow!("sign-in state lost"))?;
    let Some(id) = signed_in else {
        failures.record_failure(&key, now);
        return Ok(None);
    };
    failures.clear(&key);
    drop(failures);
    // Together, so a sign-in that cannot be recorded does not leave a session behind.
    write(conn, |conn| {
        session::start(conn, id)?;
        log_audit(conn, "users", id, "sign_in", None::<&AuthUser>, None)
    })?;
    Ok(Some(get_user_unchecked(conn, id)?))
}

/// Records the sign-out in the audit log, then ends the session. A session that already ended
/// is left alone. Failing to record it does not keep anyone signed in.
///
/// # Errors
///
/// Fails when the database cannot be read, or the session cannot be ended.
pub fn sign_out(conn: &Connection) -> Result<()> {
    if let Some(user) = session::current_user(conn)? {
        if let Err(err) = log_audit(conn, "users", user.id, "sign_out", None::<&AuthUser>, None) {
            tracing::warn!("could not record the sign-out: {err:#}");
        }
    }
    session::sign_out(conn)
}

/// The active account named `username`: the exact spelling first, then ignoring case if only
/// one account matches that way.
fn find_active_user(conn: &Connection, username: &str) -> Result<Option<(i64, String)>> {
    let exact = conn
        .query_row(
            "SELECT id, password_hash FROM users WHERE username = ?1 AND is_active = 1",
            [username],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if exact.is_some() {
        return Ok(exact);
    }
    let mut stmt = conn.prepare(
        "SELECT id, password_hash FROM users \
         WHERE username = ?1 COLLATE NOCASE AND is_active = 1 LIMIT 2",
    )?;
    let matches = stmt
        .query_map([username], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, String)>>>()?;
    Ok(match <[_; 1]>::try_from(matches) {
        Ok([only]) => Some(only),
        Err(_) => None,
    })
}

/// Failed sign-ins allowed in a row before attempts must wait.
pub const FREE_ATTEMPTS: u32 = 5;

/// Failed sign-ins per lower-cased name since the last success. Kept in memory: the app is one
/// process on one computer, and a restart is no shortcut for someone guessing at the keyboard.
#[derive(Default)]
struct Failures(std::collections::HashMap<String, (u32, std::time::Instant)>);

impl Failures {
    fn wait(&self, key: &str, now: std::time::Instant) -> Option<std::time::Duration> {
        let (count, last) = *self.0.get(key)?;
        let delay = lockout_delay(count)?;
        let until = last + delay;
        (now < until).then(|| until - now)
    }

    fn record_failure(&mut self, key: &str, now: std::time::Instant) {
        let entry = self.0.entry(key.to_owned()).or_insert((0, now));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = now;
    }

    fn clear(&mut self, key: &str) {
        self.0.remove(key);
    }
}

fn failures() -> &'static std::sync::Mutex<Failures> {
    static FAILURES: std::sync::OnceLock<std::sync::Mutex<Failures>> = std::sync::OnceLock::new();
    FAILURES.get_or_init(Default::default)
}

/// How long to wait after `failures` failures in a row: nothing for the first few, then 30
/// seconds doubling to at most 15 minutes.
fn lockout_delay(failures: u32) -> Option<std::time::Duration> {
    let over = failures.checked_sub(FREE_ATTEMPTS)?;
    let secs = 30u64.saturating_mul(1u64 << over.min(5)).min(15 * 60);
    Some(std::time::Duration::from_secs(secs))
}

fn describe_wait(wait: std::time::Duration) -> String {
    let secs = wait.as_secs().max(1);
    if secs < 60 {
        format!("{secs} second{}", if secs == 1 { "" } else { "s" })
    } else {
        let minutes = secs.div_ceil(60);
        format!("{minutes} minute{}", if minutes == 1 { "" } else { "s" })
    }
}

/// A real argon2 hash used only to equalise sign-in timing for unknown usernames.
fn dummy_hash() -> Option<&'static str> {
    static HASH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    HASH.get_or_init(|| hash_password("timing-equaliser").ok())
        .as_deref()
}

/// Creates the first administrator on an empty database and signs them in.
///
/// # Errors
///
/// Fails when the input is refused (the message says why), or the database cannot be read or
/// written.
pub fn create_first_admin(conn: &Connection, username: &str, password: &str) -> Result<AuthUser> {
    write(conn, |conn| {
        if user_count(conn)? > 0 {
            bail!("An administrator already exists. Sign in instead.");
        }
        let id = insert_user(
            conn,
            &NewUser {
                username: username.to_owned(),
                password: password.to_owned(),
                is_admin: true,
                permissions: Permissions::ALL,
            },
            false,
        )?;
        session::start(conn, id)?;
        let user = get_user_unchecked(conn, id)?;
        log_audit(conn, "users", id, "create", None::<&AuthUser>, Some(&user))?;
        Ok(user)
    })
}

/// Creates a user. Requires administrator rights. New staff accounts must change their
/// temporary password at first sign-in.
///
/// # Errors
///
/// Fails when the signed-in user lacks administrator rights, the username is too short or already
/// taken, the password is too short, or the database cannot be read or written.
pub fn create_user(conn: &Connection, user: &NewUser) -> Result<AuthUser> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        let id = insert_user(conn, user, !user.is_admin)?;
        let created = get_user_unchecked(conn, id)?;
        log_audit(
            conn,
            "users",
            id,
            "create",
            None::<&AuthUser>,
            Some(&created),
        )?;
        Ok(created)
    })
}

fn insert_user(conn: &Connection, user: &NewUser, must_change_password: bool) -> Result<i64> {
    let username = user.username.trim();
    if username.chars().count() < MIN_USERNAME_LEN {
        bail!("Username must be at least {MIN_USERNAME_LEN} characters.");
    }
    validate_password(&user.password)?;
    let taken: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1 COLLATE NOCASE)",
        [username],
        |row| row.get(0),
    )?;
    if taken {
        bail!("The username \"{username}\" is already taken.");
    }
    let hash = hash_password(&user.password)?;
    let p = user.permissions;
    conn.execute(
        "INSERT INTO users (username, password_hash, is_admin, can_inventory, can_pricebook, \
         can_quotations, allow_delete, allow_price_edit, must_change_password, created_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            username,
            hash,
            user.is_admin,
            p.inventory,
            p.pricebook,
            p.quotations,
            p.delete,
            p.price_edit,
            must_change_password,
            chrono::Utc::now().to_rfc3339(),
        ],
    )
    .map_err(|err| match err {
        rusqlite::Error::SqliteFailure(code, _)
            if code.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            anyhow::anyhow!("The username \"{username}\" is already taken.")
        }
        other => other.into(),
    })?;
    Ok(conn.last_insert_rowid())
}

/// Changes a non-admin user's grants. Requires administrator rights.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn update_user_permissions(
    conn: &Connection,
    id: i64,
    permissions: Permissions,
) -> Result<AuthUser> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        let old = get_user_unchecked(conn, id)?;
        let changed = conn.execute(
            "UPDATE users SET can_inventory = ?1, can_pricebook = ?2, can_quotations = ?3, \
             allow_delete = ?4, allow_price_edit = ?5 WHERE id = ?6 AND is_admin = 0",
            params![
                permissions.inventory,
                permissions.pricebook,
                permissions.quotations,
                permissions.delete,
                permissions.price_edit,
                id
            ],
        )?;
        if changed == 0 {
            bail!("Administrator permissions cannot be changed.");
        }
        let updated = get_user_unchecked(conn, id)?;
        log_audit(
            conn,
            "users",
            id,
            "update_permissions",
            Some(&old),
            Some(&updated),
        )?;
        Ok(updated)
    })
}

/// Activates or deactivates a non-admin user. Requires administrator rights.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn set_user_status(conn: &Connection, id: i64, status: AccountStatus) -> Result<AuthUser> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        let old = get_user_unchecked(conn, id)?;
        if old.is_admin {
            if status == AccountStatus::Deactivated {
                bail!("Administrator accounts cannot be deactivated.");
            }
            bail!("Administrator accounts cannot be changed here.");
        }
        let changed = conn.execute(
            "UPDATE users SET is_active = ?1 WHERE id = ?2 AND is_admin = 0",
            params![status == AccountStatus::Active, id],
        )?;
        if changed == 0 {
            bail!("Administrator accounts cannot be changed here.");
        }
        let updated = get_user_unchecked(conn, id)?;
        let action = match status {
            AccountStatus::Active => "reactivate",
            AccountStatus::Deactivated => "deactivate",
        };
        log_audit(conn, "users", id, action, Some(&old), Some(&updated))?;
        Ok(updated)
    })
}

/// What an administrator may change on another account in one go.
#[derive(Debug, Clone)]
pub struct UserUpdate {
    pub permissions: Permissions,
    pub status: AccountStatus,
    /// A temporary password the user must change at next sign-in, if one is being set.
    pub temporary_password: Option<String>,
}

/// Applies `update` to a non-admin account in one transaction: either all of it is saved or
/// none. Requires administrator rights.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn update_user(conn: &Connection, id: i64, update: &UserUpdate) -> Result<AuthUser> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        let current = get_user_unchecked(conn, id)?;
        if current.is_admin {
            bail!("Administrator accounts cannot be changed here.");
        }
        if current.permissions != update.permissions {
            update_user_permissions(conn, id, update.permissions)?;
        }
        if current.status != update.status {
            set_user_status(conn, id, update.status)?;
        }
        if let Some(password) = &update.temporary_password {
            reset_password(conn, id, password)?;
        }
        get_user_unchecked(conn, id)
    })
}

/// Sets a temporary password that must be changed at next sign-in. Requires administrator rights.
///
/// Only staff accounts can be reset, as with every other change in user management; an
/// administrator changes their own password in Settings.
///
/// # Errors
///
/// Fails for an administrator account, an unknown account, a too-short password, or without
/// administrator rights.
pub fn reset_password(conn: &Connection, id: i64, password: &str) -> Result<()> {
    validate_password(password)?;
    write(conn, |conn| {
        session::require(conn, &[Permission::Admin])?;
        let target = get_user_unchecked(conn, id)?;
        if target.is_admin {
            bail!("An administrator's password can only be changed by them, in Settings.");
        }
        let hash = hash_password(password)?;
        let changed = conn.execute(
            "UPDATE users SET password_hash = ?1, must_change_password = 1 \
             WHERE id = ?2 AND is_admin = 0",
            params![hash, id],
        )?;
        if changed == 0 {
            bail!("user {id} not found");
        }
        log_audit(conn, "users", id, "reset_password", None::<&AuthUser>, None)?;
        if let Ok(mut guard) = failures().lock() {
            guard.clear(&target.username.to_lowercase());
        }
        Ok(())
    })
}

/// Changes the signed-in user's own password.
///
/// # Errors
///
/// Fails when nobody is signed in, the input is refused (the message says why), or the database
/// cannot be read or written.
pub fn change_own_password(
    conn: &Connection,
    old_password: &str,
    new_password: &str,
) -> Result<AuthUser> {
    validate_password(new_password)?;
    write(conn, |conn| {
        let user = session::require_authenticated(conn)?;
        let stored: String = conn
            .query_row(
                "SELECT password_hash FROM users WHERE id = ?1",
                [user.id],
                |row| row.get(0),
            )
            .with_context(|| format!("user {} not found", user.id))?;
        if !verify_password(old_password, &stored) {
            bail!("The current password is incorrect.");
        }
        let hash = hash_password(new_password)?;
        conn.execute(
            "UPDATE users SET password_hash = ?1, must_change_password = 0 WHERE id = ?2",
            params![hash, user.id],
        )?;
        log_audit(
            conn,
            "users",
            user.id,
            "change_password",
            None::<&AuthUser>,
            None,
        )?;
        get_user_unchecked(conn, user.id)
    })
}

/// Requires administrator rights (see the crate's read policy).
///
/// # Errors
///
/// Fails when the signed-in user lacks administrator rights, `id` does not exist, or the database
/// cannot be read.
pub fn get_user(conn: &Connection, id: i64) -> Result<AuthUser> {
    session::require(conn, &[Permission::Admin])?;
    get_user_unchecked(conn, id)
}

pub(crate) fn get_user_unchecked(conn: &Connection, id: i64) -> Result<AuthUser> {
    find_user(conn, id)?.with_context(|| format!("user {id} not found"))
}

pub(crate) fn find_user(conn: &Connection, id: i64) -> Result<Option<AuthUser>> {
    Ok(conn
        .query_row(
            &format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?1"),
            [id],
            user_from_row,
        )
        .optional()?)
}

fn user_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<AuthUser> {
    Ok(AuthUser {
        id: row.get(0)?,
        username: row.get(1)?,
        is_admin: row.get(2)?,
        permissions: Permissions {
            inventory: row.get(3)?,
            pricebook: row.get(4)?,
            quotations: row.get(5)?,
            delete: row.get(6)?,
            price_edit: row.get(7)?,
        },
        must_change_password: row.get(8)?,
        status: if row.get::<_, bool>(9)? {
            AccountStatus::Active
        } else {
            AccountStatus::Deactivated
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{latest_audit, migrate, session};
    use crate::{session::sign_out, test_support::signed_in_conn};

    fn conn() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        migrate(&conn).unwrap();
        conn
    }

    #[test]
    fn a_failing_audit_log_leaves_no_half_signed_in_or_stuck_session() {
        let conn = crate::test_support::signed_in_conn();
        conn.execute_batch(
            "CREATE TEMP TRIGGER no_audit BEFORE INSERT ON audit_log \
             BEGIN SELECT RAISE(ABORT, 'audit is full'); END",
        )
        .unwrap();
        sign_out(&conn).unwrap();
        assert_eq!(session::current_user(&conn).unwrap(), None);

        let name: String = conn
            .query_row("SELECT username FROM users LIMIT 1", [], |row| row.get(0))
            .unwrap();
        let hash = hash_password("secret123").unwrap();
        conn.execute("UPDATE users SET password_hash = ?1", [hash])
            .unwrap();
        assert!(sign_in(&conn, &name, "secret123").is_err());
        assert_eq!(session::current_user(&conn).unwrap(), None);
    }

    #[test]
    fn first_admin_signs_in_and_is_audited_as_themselves() {
        let conn = conn();
        assert_eq!(user_count(&conn).unwrap(), 0);
        let admin = create_first_admin(&conn, "admin", "secret123").unwrap();
        assert!(admin.is_admin);
        assert_eq!(session::current_user(&conn).unwrap().unwrap().id, admin.id);
        assert_eq!(latest_audit(&conn).unwrap().unwrap().changed_by, "admin");
        assert!(create_first_admin(&conn, "second", "secret123").is_err());
    }

    #[test]
    fn sign_in_rejects_bad_credentials_without_starting_a_session() {
        let conn = conn();
        create_first_admin(&conn, "admin", "secret123").unwrap();
        session::sign_out(&conn).unwrap();

        assert!(sign_in(&conn, "admin", "wrong").unwrap().is_none());
        assert!(sign_in(&conn, "nobody", "secret123").unwrap().is_none());
        assert!(session::current_user(&conn).unwrap().is_none());

        assert!(sign_in(&conn, "admin", "secret123").unwrap().is_some());
        assert!(session::current_user(&conn).unwrap().is_some());
    }

    #[test]
    fn only_admins_manage_users() {
        let conn = conn();
        create_first_admin(&conn, "admin", "secret123").unwrap();
        let clerk = create_user(
            &conn,
            &NewUser {
                username: "clerk".into(),
                password: "secret123".into(),
                is_admin: false,
                permissions: Permissions {
                    inventory: true,
                    ..Permissions::default()
                },
            },
        )
        .unwrap();

        sign_in(&conn, "clerk", "secret123").unwrap().unwrap();
        change_own_password(&conn, "secret123", "clerkpass1").unwrap();
        let denied = reset_password(&conn, clerk.id, "another1").unwrap_err();
        assert!(denied.to_string().contains("administrator"), "{denied}");
    }

    #[test]
    fn created_staff_user_must_change_password_and_cannot_write_until_changed() {
        let conn = conn();
        create_first_admin(&conn, "admin", "secret123").unwrap();
        let clerk = create_user(
            &conn,
            &NewUser {
                username: "clerk".into(),
                password: "temp pass1".into(),
                is_admin: false,
                permissions: Permissions::ALL,
            },
        )
        .unwrap();
        assert!(clerk.must_change_password);

        let signed = sign_in(&conn, "clerk", "temp pass1").unwrap().unwrap();
        assert!(signed.must_change_password);

        let blocked = crate::create_supplier(
            &conn,
            vassl_tools_core::NewSupplier {
                name: "Blocked".into(),
                contact_person: None,
                email: None,
                phone: None,
                address: None,
                notes: None,
            },
        )
        .unwrap_err();
        assert!(
            matches!(
                blocked.downcast_ref::<crate::AccessError>(),
                Some(crate::AccessError::PasswordChangeRequired)
            ),
            "{blocked:#}"
        );

        let updated = change_own_password(&conn, "temp pass1", "finalpass1").unwrap();
        assert!(!updated.must_change_password);
        crate::create_supplier(
            &conn,
            vassl_tools_core::NewSupplier {
                name: "Allowed".into(),
                contact_person: None,
                email: None,
                phone: None,
                address: None,
                notes: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn update_user_applies_every_change_or_none() {
        let conn = conn();
        let admin = create_first_admin(&conn, "admin", "secret123").unwrap();
        let clerk = create_user(
            &conn,
            &NewUser {
                username: "clerk".into(),
                password: "secret123".into(),
                is_admin: false,
                permissions: Permissions::default(),
            },
        )
        .unwrap();
        let grants = Permissions {
            quotations: true,
            ..Permissions::default()
        };

        // A too-short password fails the whole update, so the grants are not saved either.
        let rejected = UserUpdate {
            permissions: grants,
            status: AccountStatus::Active,
            temporary_password: Some("short".into()),
        };
        assert!(update_user(&conn, clerk.id, &rejected).is_err());
        assert_eq!(
            get_user(&conn, clerk.id).unwrap().permissions,
            Permissions::default()
        );

        let accepted = UserUpdate {
            temporary_password: Some("temporary1".into()),
            status: AccountStatus::Deactivated,
            ..rejected
        };
        let updated = update_user(&conn, clerk.id, &accepted).unwrap();
        assert_eq!(updated.permissions, grants);
        assert_eq!(updated.status, AccountStatus::Deactivated);
        assert!(updated.must_change_password);
        assert_eq!(list_users(&conn).unwrap().len(), 2);

        assert!(update_user(&conn, admin.id, &accepted).is_err());
    }

    #[test]
    fn password_rules_apply_to_every_path() {
        let conn = conn();
        let admin = create_first_admin(&conn, "admin", "secret123").unwrap();
        assert!(reset_password(&conn, admin.id, "123").is_err());
        assert!(change_own_password(&conn, "secret123", "123").is_err());
        assert!(change_own_password(&conn, "wrong-old", "newsecret").is_err());
        change_own_password(&conn, "secret123", "newsecret").unwrap();
        assert!(sign_in(&conn, "admin", "newsecret").unwrap().is_some());
    }

    #[test]
    fn deactivated_user_cannot_sign_in() {
        let conn = conn();
        create_first_admin(&conn, "admin", "secret123").unwrap();
        let clerk = create_user(
            &conn,
            &NewUser {
                username: "clerk".into(),
                password: "secret123".into(),
                is_admin: false,
                permissions: Permissions::default(),
            },
        )
        .unwrap();
        set_user_status(&conn, clerk.id, AccountStatus::Deactivated).unwrap();
        assert!(sign_in(&conn, "clerk", "secret123").unwrap().is_none());
    }

    #[test]
    fn usernames_ignore_case_but_never_guess_between_two_spellings() {
        let conn = signed_in_conn();
        let staff = |name: &str| NewUser {
            username: name.into(),
            password: "password1".into(),
            is_admin: false,
            permissions: Permissions::default(),
        };
        create_user(&conn, &staff("Clerk")).unwrap();
        let err = create_user(&conn, &staff("clerk")).unwrap_err();
        assert!(err.to_string().contains("already taken"), "{err}");
        sign_out(&conn).unwrap();
        assert!(sign_in(&conn, "CLERK", "password1").unwrap().is_some());

        // An older database may already hold two spellings; then only the exact one works.
        conn.execute(
            "INSERT INTO users (username, password_hash, created_at) \
             SELECT 'CLERK', password_hash, created_at FROM users WHERE username = 'Clerk'",
            [],
        )
        .unwrap();
        sign_out(&conn).unwrap();
        assert!(sign_in(&conn, "clerk", "password1").unwrap().is_none());
        assert!(sign_in(&conn, "Clerk", "password1").unwrap().is_some());
    }

    #[test]
    fn repeated_failures_wait_longer_and_a_success_clears_them() {
        let conn = signed_in_conn();
        create_user(
            &conn,
            &NewUser {
                username: "lockme".into(),
                password: "password1".into(),
                is_admin: false,
                permissions: Permissions::default(),
            },
        )
        .unwrap();
        sign_out(&conn).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..FREE_ATTEMPTS {
            assert!(sign_in_at(&conn, "lockme", "wrong", start)
                .unwrap()
                .is_none());
        }
        // Even the right password waits now.
        let err = sign_in_at(&conn, "lockme", "password1", start).unwrap_err();
        assert!(err.to_string().contains("Try again in 30 seconds"), "{err}");
        let later = start + std::time::Duration::from_secs(31);
        assert!(sign_in_at(&conn, "LockMe", "password1", later)
            .unwrap()
            .is_some());
        assert_eq!(
            lockout_delay(FREE_ATTEMPTS + 10),
            Some(std::time::Duration::from_secs(900))
        );
        assert_eq!(lockout_delay(FREE_ATTEMPTS - 1), None);
    }

    #[test]
    fn administrator_passwords_are_not_reset_from_user_management() {
        let conn = signed_in_conn();
        let admin = crate::session::current_user(&conn).unwrap().unwrap();
        let err = reset_password(&conn, admin.id, "another1").unwrap_err();
        assert!(err.to_string().contains("only be changed by them"), "{err}");
    }

    #[test]
    fn get_user_and_update_user_enforce_admin_access_before_target_checks() {
        let conn = signed_in_conn();
        let admin = crate::session::current_user(&conn).unwrap().unwrap();
        let staff = create_user(
            &conn,
            &NewUser {
                username: "staff_reader".into(),
                password: "secret123".into(),
                is_admin: false,
                permissions: Permissions::ALL,
            },
        )
        .unwrap();

        sign_out(&conn).unwrap();
        assert!(matches!(
            get_user(&conn, staff.id)
                .unwrap_err()
                .downcast_ref::<crate::AccessError>(),
            Some(crate::AccessError::SignedOut)
        ));
        assert!(matches!(
            update_user(
                &conn,
                admin.id,
                &UserUpdate {
                    permissions: Permissions::ALL,
                    status: AccountStatus::Active,
                    temporary_password: None,
                },
            )
            .unwrap_err()
            .downcast_ref::<crate::AccessError>(),
            Some(crate::AccessError::SignedOut)
        ));

        sign_in(&conn, "staff_reader", "secret123")
            .unwrap()
            .unwrap();
        change_own_password(&conn, "secret123", "staffpass1").unwrap();
        assert!(matches!(
            get_user(&conn, staff.id)
                .unwrap_err()
                .downcast_ref::<crate::AccessError>(),
            Some(crate::AccessError::Denied(Permission::Admin))
        ));
        assert!(matches!(
            update_user(
                &conn,
                999_999,
                &UserUpdate {
                    permissions: Permissions::ALL,
                    status: AccountStatus::Active,
                    temporary_password: None,
                },
            )
            .unwrap_err()
            .downcast_ref::<crate::AccessError>(),
            Some(crate::AccessError::Denied(Permission::Admin))
        ));
    }

    #[test]
    fn password_reset_clears_lockout_and_wait_message_is_grammatical() {
        assert_eq!(describe_wait(std::time::Duration::from_secs(1)), "1 second");
        assert_eq!(
            describe_wait(std::time::Duration::from_secs(2)),
            "2 seconds"
        );

        let conn = signed_in_conn();
        let admin = crate::session::current_user(&conn).unwrap().unwrap();
        let staff = create_user(
            &conn,
            &NewUser {
                username: "locked_staff".into(),
                password: "password1".into(),
                is_admin: false,
                permissions: Permissions::default(),
            },
        )
        .unwrap();
        sign_out(&conn).unwrap();

        let now = std::time::Instant::now();
        for _ in 0..FREE_ATTEMPTS {
            assert!(sign_in_at(&conn, "locked_staff", "wrong", now)
                .unwrap()
                .is_none());
        }
        assert!(sign_in_at(&conn, "locked_staff", "password1", now).is_err());

        sign_in(&conn, "admin", "secret123").unwrap().unwrap();
        let active_err = set_user_status(&conn, admin.id, AccountStatus::Active).unwrap_err();
        assert!(
            active_err.to_string().contains("cannot be changed"),
            "{active_err}"
        );
        reset_password(&conn, staff.id, "freshpass1").unwrap();
        sign_out(&conn).unwrap();

        let signed = sign_in_at(&conn, "locked_staff", "freshpass1", now)
            .unwrap()
            .unwrap();
        assert!(signed.must_change_password);
    }
}
