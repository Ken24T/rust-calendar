use super::shared::{deserialize_exceptions, event_datetime};
use super::EventService;
use crate::models::event::Event;
use anyhow::Result;
use chrono::{DateTime, Local};
use rusqlite::{self, Row};

/// Search displays only these fields. Commands fetch the complete event by ID.
pub struct SearchResult {
    pub id: i64,
    pub title: String,
    pub location: Option<String>,
    pub start: DateTime<Local>,
    pub all_day: bool,
    pub color: Option<String>,
}

impl<'a> EventService<'a> {
    /// List every event ordered by start date.
    #[allow(dead_code)]
    pub fn list_all(&self) -> Result<Vec<Event>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, description, location, start_datetime, end_datetime,
                    is_all_day, category, color, recurrence_rule, recurrence_exceptions,
                    created_at, updated_at
             FROM events",
        )?;

        let mut events = stmt
            .query_map([], map_event_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        events.sort_by_key(|event| event.start);

        Ok(events)
    }

    /// Search events by title, description, location, or category.
    pub fn search(&self, query: &str) -> Result<Vec<Event>> {
        let mut events = self.search_rows(
            query,
            "SELECT id, title, description, location, start_datetime, end_datetime,
                    is_all_day, category, color, recurrence_rule, recurrence_exceptions,
                    created_at, updated_at",
            map_event_row,
        )?;
        events.sort_by_key(|event| event.start);
        Ok(events)
    }

    pub(crate) fn search_summaries(&self, query: &str) -> Result<Vec<SearchResult>> {
        let mut results = self.search_rows(
            query,
            "SELECT id, title, location, start_datetime, is_all_day, color",
            |row| {
                let all_day = row.get::<_, i32>(4)? != 0;
                Ok(SearchResult {
                    id: row.get(0)?,
                    title: row.get(1)?,
                    location: row.get(2)?,
                    start: event_datetime(row.get(3)?, all_day)?,
                    all_day,
                    color: row.get(5)?,
                })
            },
        )?;
        results.sort_by_key(|event| event.start);
        Ok(results)
    }

    fn search_rows<T>(
        &self,
        query: &str,
        projection: &'static str,
        read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        if query.trim().is_empty() {
            return Ok(vec![]);
        }

        let search_pattern = format!("%{}%", query.to_lowercase());
        let mut stmt = self.conn.prepare_cached(&format!(
            "{projection} FROM events
             WHERE LOWER(title) LIKE ?1
                OR LOWER(COALESCE(description, '')) LIKE ?1
                OR LOWER(COALESCE(location, '')) LIKE ?1
                OR LOWER(COALESCE(category, '')) LIKE ?1"
        ))?;
        let rows = stmt.query_map([&search_pattern], read)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Find overlapping events and earlier series that may recur in the window.
    /// Compare timed events by instant and all-day events by calendar date.
    /// SQLite may round fractions to the next second. Refine the coarse bounds
    /// using the original timestamps and order the results across UTC offsets.
    pub fn find_by_date_range(
        &self,
        start: DateTime<Local>,
        end: DateTime<Local>,
    ) -> Result<Vec<Event>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, description, location, start_datetime, end_datetime,
                    is_all_day, category, color, recurrence_rule, recurrence_exceptions,
                    created_at, updated_at
             FROM events
             WHERE (CASE WHEN is_all_day != 0 THEN substr(start_datetime, 1, 10) <= ?3
                         ELSE unixepoch(start_datetime) <= ?1 END)
               AND (recurrence_rule NOT IN ('', 'None')
                    OR CASE WHEN is_all_day != 0 THEN substr(end_datetime, 1, 10) >= ?4
                            ELSE unixepoch(end_datetime) >= ?2 END)",
        )?;

        let mut events = stmt
            .query_map(
                rusqlite::params![
                    end.timestamp() + 1,
                    start.timestamp(),
                    end.date_naive().to_string(),
                    start.date_naive().to_string()
                ],
                map_event_row,
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        events.retain(|event| event.start <= end && (event.end > start || event.is_recurring()));
        events.sort_by_key(|event| event.start);

        Ok(events)
    }
}

pub(super) fn map_event_row(row: &Row<'_>) -> Result<Event, rusqlite::Error> {
    let all_day = row.get::<_, i32>(6)? != 0;
    let recurrence_exceptions = deserialize_exceptions(row.get(10)?, all_day)?;

    Ok(Event {
        id: Some(row.get(0)?),
        title: row.get(1)?,
        description: row.get(2)?,
        location: row.get(3)?,
        start: event_datetime(row.get(4)?, all_day)?,
        end: event_datetime(row.get(5)?, all_day)?,
        all_day,
        category: row.get(7)?,
        color: row.get(8)?,
        recurrence_rule: row.get(9)?,
        recurrence_exceptions,
        created_at: Some(event_datetime(row.get(11)?, false)?),
        updated_at: Some(event_datetime(row.get(12)?, false)?),
    })
}
