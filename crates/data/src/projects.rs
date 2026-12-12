use anyhow::Result;
use rusqlite::{params, Connection};

use crate::{audit::log_audit, session, write};
use vassl_tools_core::{NewProject, Permission, Project, ProjectStatus, Quotation};

const PROJECT_COLUMNS: &str = "id, name, client_name, client_address, client_attn, client_tel, \
     description, status, created_at, date_started, date_completed, technicians, client_contact, \
     vassl_contact, signedoff_date";

/// A lookup list: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, or the database cannot be read or written.
pub fn list_projects(conn: &Connection) -> Result<Vec<Project>> {
    session::require(conn, &[])?;
    let mut stmt = conn.prepare(&format!(
        "SELECT {PROJECT_COLUMNS} FROM projects ORDER BY name COLLATE NOCASE"
    ))?;
    let rows = stmt
        .query_map([], project_from_row)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn create_project(conn: &Connection, project: NewProject) -> Result<Project> {
    let project = project.normalized()?;
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        let created_at = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO projects (name, client_name, client_address, client_attn, client_tel, \
             description, status, created_at, date_started, date_completed, technicians, \
             client_contact, vassl_contact, signedoff_date) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                project.name,
                project.client_name,
                project.client_address,
                project.client_attn,
                project.client_tel,
                project.description,
                project.status.slug(),
                created_at,
                project.date_started,
                project.date_completed,
                project.technicians,
                project.client_contact,
                project.vassl_contact,
                project.signedoff_date,
            ],
        )?;
        let created = get_project(conn, conn.last_insert_rowid())?;
        log_audit(
            conn,
            "projects",
            created.id,
            "create",
            None::<&Project>,
            Some(&created),
        )?;
        Ok(created)
    })
}

/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, the input is refused (the message
/// says why), or the database cannot be read or written.
pub fn update_project(conn: &Connection, id: i64, project: NewProject) -> Result<Project> {
    let project = project.normalized()?;
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        let old = get_project(conn, id)?;
        conn.execute(
            "UPDATE projects SET name = ?1, client_name = ?2, client_address = ?3, \
             client_attn = ?4, client_tel = ?5, description = ?6, status = ?7, date_started = ?8, \
             date_completed = ?9, technicians = ?10, client_contact = ?11, vassl_contact = ?12, \
             signedoff_date = ?13 WHERE id = ?14",
            params![
                project.name,
                project.client_name,
                project.client_address,
                project.client_attn,
                project.client_tel,
                project.description,
                project.status.slug(),
                project.date_started,
                project.date_completed,
                project.technicians,
                project.client_contact,
                project.vassl_contact,
                project.signedoff_date,
                id,
            ],
        )?;
        let updated = get_project(conn, id)?;
        log_audit(conn, "projects", id, "update", Some(&old), Some(&updated))?;
        Ok(updated)
    })
}

/// Deletes a project with its quotations, as the old app did. Stock already taken for the
/// project stays taken; those movements are kept and only lose the link to the project.
///
/// # Errors
///
/// Fails when the signed-in user lacks the permission it needs, or the database cannot be read or
/// written.
pub fn delete_project(conn: &Connection, id: i64) -> Result<()> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations, Permission::Delete])?;
        let old = get_project(conn, id)?;
        let quotations = crate::quotations::list_quotations_for_project(conn, id)?;
        for quotation in &quotations {
            // Their lines go with them; record each so the audit log keeps what was quoted.
            for item in crate::list_quotation_items(conn, quotation.id)? {
                log_audit(
                    conn,
                    "quotation_items",
                    item.id,
                    "delete",
                    Some(&item),
                    None,
                )?;
            }
            log_audit(
                conn,
                "quotations",
                quotation.id,
                "delete",
                Some(quotation),
                None::<&Quotation>,
            )?;
        }
        conn.execute(
            "UPDATE stock_entries SET project_id = NULL WHERE project_id = ?1",
            [id],
        )?;
        conn.execute("DELETE FROM quotations WHERE project_id = ?1", [id])?;
        conn.execute("DELETE FROM projects WHERE id = ?1", [id])?;
        log_audit(conn, "projects", id, "delete", Some(&old), None::<&Project>)?;
        Ok(())
    })
}

/// A lookup record: any signed-in user may read it (see the crate's read policy).
///
/// # Errors
///
/// Fails when nobody is signed in, `id` does not exist, or the database cannot be read.
pub fn get_project(conn: &Connection, id: i64) -> Result<Project> {
    session::require(conn, &[])?;
    Ok(conn.query_row(
        &format!("SELECT {PROJECT_COLUMNS} FROM projects WHERE id = ?1"),
        [id],
        project_from_row,
    )?)
}

fn project_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Project> {
    let status: String = row.get(7)?;
    Ok(Project {
        id: row.get(0)?,
        name: row.get(1)?,
        client_name: row.get(2)?,
        client_address: row.get(3)?,
        client_attn: row.get(4)?,
        client_tel: row.get(5)?,
        description: row.get(6)?,
        status: ProjectStatus::from_slug(&status).unwrap_or_default(),
        created_at: row.get(8)?,
        date_started: row.get(9)?,
        date_completed: row.get(10)?,
        technicians: row.get(11)?,
        client_contact: row.get(12)?,
        vassl_contact: row.get(13)?,
        signedoff_date: row.get(14)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{project, signed_in_conn};

    #[test]
    fn create_update_and_list_projects() {
        let conn = signed_in_conn();
        let created = project(&conn, "Warehouse alarm");
        assert_eq!(created.status, ProjectStatus::Active);

        let updated = update_project(
            &conn,
            created.id,
            NewProject {
                name: "Warehouse alarm".into(),
                client_name: "Acme Ltd".into(),
                status: ProjectStatus::Completed,
                technicians: Some("Dee, Sam".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.status, ProjectStatus::Completed);
        assert_eq!(updated.client_name, "Acme Ltd");
        assert_eq!(list_projects(&conn).unwrap().len(), 1);
    }

    #[test]
    fn blank_name_is_refused() {
        let conn = signed_in_conn();
        let err = create_project(
            &conn,
            NewProject {
                name: "  ".into(),
                client_name: "Acme".into(),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.to_string(), "Enter a project name.");
    }

    #[test]
    fn invalid_dates_are_refused_and_signed_out_reads_fail() {
        let conn = signed_in_conn();
        for bad_date in ["2026-02-29", "2026-1-5"] {
            let err = create_project(
                &conn,
                NewProject {
                    name: "Warehouse".into(),
                    client_name: "Acme".into(),
                    date_started: Some(bad_date.into()),
                    ..Default::default()
                },
            )
            .unwrap_err();
            assert!(err.to_string().contains("2026-12-31"), "{err}");
        }

        let created = project(&conn, "Allowed");
        crate::sign_out(&conn).unwrap();
        assert!(get_project(&conn, created.id).is_err());
    }
}
