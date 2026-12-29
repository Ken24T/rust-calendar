use anyhow::{Context, Result};
use rusqlite::Connection;
use std::time::Duration;

use super::schema;

/// Thin wrapper around the application's SQLite connection.
pub struct Database {
    conn: Connection,
    path: String,
    pub(super) instance: Option<super::instance::CalendarInstance>,
}

impl Database {
    /// Open a worker, staging or test connection. Desktop launches must
    /// use `open_calendar` first to obtain the per-calendar ownership lock.
    pub fn new(path: &str) -> Result<Self> {
        if path != ":memory:" {
            super::privacy::database(std::path::Path::new(path))?;
        }
        let conn =
            Connection::open(path).context(format!("Failed to open database at {}", path))?;

        conn.pragma_update(None, "secure_delete", true)?;
        conn.execute("PRAGMA foreign_keys = ON", [])
            .context("Failed to enable foreign keys")?;

        // Reduce transient lock errors when background sync and UI writes overlap.
        conn.busy_timeout(Duration::from_secs(5))
            .context("Failed to configure SQLite busy timeout")?;

        if path != ":memory:" {
            let mode: String = conn
                .query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))
                .context("Failed to configure SQLite journalling")?;
            anyhow::ensure!(
                mode.eq_ignore_ascii_case("wal"),
                "SQLite could not enable WAL"
            );
        }

        Ok(Self {
            conn,
            path: path.to_string(),
            instance: None,
        })
    }

    /// Provides read/write access to the underlying `rusqlite::Connection`.
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Observe executed statements in tests without expanding bound values.
    #[cfg(test)]
    pub(crate) fn trace_statements(&mut self, mut observe: impl FnMut(&str) + Send + 'static) {
        use rusqlite::trace::{TraceEvent, TraceEventCodes};
        self.conn
            .trace_v2(
                TraceEventCodes::SQLITE_TRACE_STMT,
                Some(move |event: TraceEvent<'_>| {
                    if let TraceEvent::Stmt(_, sql) = event {
                        observe(sql);
                    }
                }),
            )
            .unwrap();
    }

    /// Returns the source path used to open this database.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Creates tables, runs migrations, and seeds default data.
    pub fn initialize_schema(&self) -> Result<()> {
        let transaction = self.conn.unchecked_transaction()?;
        schema::initialize_schema(&transaction)?;
        transaction
            .commit()
            .context("Failed to commit calendar schema updates")
    }
}
