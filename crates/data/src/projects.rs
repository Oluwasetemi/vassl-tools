use anyhow::Result;
use rusqlite::{params, Connection};

use crate::{session, write};
use vassl_tools_core::{NewProject, Permission, Project, ProjectStatus};

pub fn list_projects(conn: &Connection) -> Result<Vec<Project>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, client_name, client_address, client_attn, client_tel, description, status, \
         created_at, date_started, date_completed, technicians, client_contact, vassl_contact, signedoff_date \
         FROM projects ORDER BY name COLLATE NOCASE",
    )?;
    {
        let rows = stmt
            .query_map([], project_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }
}

pub fn create_project(conn: &Connection, project: NewProject) -> Result<Project> {
    write(conn, |conn| {
        session::require(conn, &[Permission::Quotations])?;
        let created_at = chrono::Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO projects (name, client_name, client_address, client_attn, client_tel, description, status, created_at, \
             date_started, date_completed, technicians, client_contact, vassl_contact, signedoff_date) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'active', ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![project.name, project.client_name, project.client_address, project.client_attn, project.client_tel, project.description, created_at, project.date_started, project.date_completed, project.technicians, project.client_contact, project.vassl_contact, project.signedoff_date],
        )?;
        get_project(conn, conn.last_insert_rowid())
    })
}

pub fn ensure_general_project(conn: &Connection) -> Result<Project> {
    if let Ok(project) = conn.query_row(
        "SELECT id, name, client_name, client_address, client_attn, client_tel, description, status, created_at, date_started, date_completed, technicians, client_contact, vassl_contact, signedoff_date FROM projects ORDER BY id LIMIT 1",
        [],
        project_from_row,
    ) {
        return Ok(project);
    }
    create_project(
        conn,
        NewProject {
            name: "General quotation".into(),
            client_name: "General client".into(),
            client_address: None,
            client_attn: None,
            client_tel: None,
            description: Some("Auto-created default project for quotations".into()),
            date_started: None,
            date_completed: None,
            technicians: None,
            client_contact: None,
            vassl_contact: None,
            signedoff_date: None,
        },
    )
}

pub fn get_project(conn: &Connection, id: i64) -> Result<Project> {
    Ok(conn.query_row(
        "SELECT id, name, client_name, client_address, client_attn, client_tel, description, status, created_at, date_started, date_completed, technicians, client_contact, vassl_contact, signedoff_date FROM projects WHERE id = ?1",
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
        status: match status.as_str() {
            "completed" => ProjectStatus::Completed,
            "archived" => ProjectStatus::Archived,
            _ => ProjectStatus::Active,
        },
        created_at: row.get(8)?,
        date_started: row.get(9)?,
        date_completed: row.get(10)?,
        technicians: row.get(11)?,
        client_contact: row.get(12)?,
        vassl_contact: row.get(13)?,
        signedoff_date: row.get(14)?,
    })
}
