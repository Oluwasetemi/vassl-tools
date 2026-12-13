//! The signed-in user for one database connection.
//!
//! The session lives in a connection-scoped `TEMP` table, so it cannot be edited through settings,
//! disappears when the connection closes, and needs no extra argument on every repository call.
//! Every write asks [`require`] for the permission it needs; audit rows take their author from
//! [`current_user`].

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension as _};
use vassl_tools_core::{AuthUser, Permission};

/// Returned when a write is attempted without the required grant.
#[derive(Debug, thiserror::Error)]
pub enum AccessError {
    #[error("You need to sign in first.")]
    SignedOut,
    #[error("You must change your temporary password before continuing.")]
    PasswordChangeRequired,
    #[error("Your account does not have {}.", .0.describe())]
    Denied(Permission),
}

/// Creates this connection's session table. [`crate::migrate`] calls it, so every connection
/// the app opens has it before the first sign-in check; the checks then need no setup of their
/// own.
pub(crate) fn init(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS session_user (
            slot INTEGER PRIMARY KEY CHECK (slot = 1),
            user_id INTEGER NOT NULL
        )",
    )?;
    Ok(())
}

pub(crate) fn start(conn: &Connection, user_id: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO temp.session_user (slot, user_id) VALUES (1, ?1) \
         ON CONFLICT(slot) DO UPDATE SET user_id = excluded.user_id",
        [user_id],
    )?;
    Ok(())
}

/// Ends the session on this connection. Later writes fail with [`AccessError::SignedOut`].
///
/// # Errors
///
/// Fails when the database cannot be read or written.
pub fn sign_out(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM temp.session_user", [])?;
    Ok(())
}

/// The signed-in user, re-read from `users` so a deactivated account loses access at once.
///
/// # Errors
///
/// Fails when the database cannot be read or written.
pub fn current_user(conn: &Connection) -> Result<Option<AuthUser>> {
    let user_id: Option<i64> = conn
        .query_row(
            "SELECT user_id FROM temp.session_user WHERE slot = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    match user_id {
        Some(id) => crate::auth::find_user(conn, id),
        None => Ok(None),
    }
}

/// Loads the signed-in, active user (even while `must_change_password` is still set).
pub(crate) fn require_authenticated(conn: &Connection) -> Result<AuthUser> {
    let user = current_user(conn)?.ok_or(AccessError::SignedOut)?;
    if user.status != vassl_tools_core::AccountStatus::Active {
        return Err(AccessError::SignedOut.into());
    }
    Ok(user)
}

/// Fails unless an active user is signed in, has changed any temporary password, and holds
/// every permission in `needed`.
///
/// # Errors
///
/// Fails with [`AccessError`] when nobody is signed in, a password change is required, or a
/// needed permission is missing, or when the session cannot be read from the database.
pub fn require(conn: &Connection, needed: &[Permission]) -> Result<AuthUser> {
    let user = require_authenticated(conn)?;
    if user.must_change_password {
        return Err(AccessError::PasswordChangeRequired.into());
    }
    if let Some(missing) = needed.iter().find(|permission| !user.can(**permission)) {
        return Err(AccessError::Denied(*missing).into());
    }
    Ok(user)
}
