//! Automatic backups run before the first credential migration. Remove
//! plaintext from a private staging copy, never from the backup being read.
use crate::services::calendar_sync::links::{needs_protection, MISSING_FEED};
use anyhow::Result;
use rusqlite::{params, Connection};

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name=?2")?
        .exists([table, column])?)
}

fn legacy_links(conn: &Connection) -> Result<Vec<i64>> {
    if !has_column(conn, "calendar_sources", "ics_url")? {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare("SELECT id,ics_url FROM calendar_sources")?;
    let mut ids = Vec::new();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        if needs_protection(&row.get::<_, String>(1)?) {
            ids.push(row.get(0)?);
        }
    }
    Ok(ids)
}

pub(super) fn has_legacy(conn: &Connection) -> Result<bool> {
    for field in ["access_token", "refresh_token"] {
        if has_column(conn, "google_account", field)?
            && conn
                .prepare(&format!(
                    "SELECT 1 FROM google_account WHERE {field} IS NOT NULL"
                ))?
                .exists([])?
        {
            return Ok(true);
        }
    }
    Ok(!legacy_links(conn)?.is_empty())
}

pub(super) fn scrub(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA secure_delete=ON;")?;
    for field in ["access_token", "refresh_token", "last_error"] {
        if has_column(conn, "google_account", field)? {
            conn.execute(
                &format!("UPDATE google_account SET {field}=NULL WHERE {field} IS NOT NULL"),
                [],
            )?;
        }
    }
    for id in legacy_links(conn)? {
        conn.execute(
            "UPDATE calendar_sources SET ics_url=?1 WHERE id=?2",
            params![MISSING_FEED, id],
        )?;
    }
    for (table, field) in [
        ("calendar_sources", "last_error"),
        ("calendar_sync_runs", "error_message"),
        ("outbound_sync_operations", "last_error"),
    ] {
        if has_column(conn, table, field)? {
            conn.execute(&format!("UPDATE {table} SET {field}=NULL WHERE {field} LIKE '%/calendar/ical/%' OR {field} LIKE '%Bearer %'"),[])?;
        }
    }
    // Older, freed pages may still contain secrets from deleted rows.
    conn.execute_batch("VACUUM")?;
    anyhow::ensure!(
        !has_legacy(conn)?,
        "The backup still contains unprotected credentials"
    );
    Ok(())
}
