//! Suppress the generated occurrence when Google has moved or cancelled it.
//! Keep these dates separate from user-edited exceptions sent back to Google.
use std::collections::{HashMap, HashSet};

use anyhow::Result;
use chrono::{Local, NaiveDate, NaiveDateTime};
use rusqlite::Connection;

// SQLite preserves CROSS JOIN order. Start with the few overrides and use
// indexed lookups instead of scanning every synced event on every frame.
const OVERRIDE_DATES: &str = "SELECT m.local_event_id, o.original_start
         FROM google_occurrence_overrides o
         CROSS JOIN event_remote_metadata r ON r.source_id=o.source_id
           AND r.remote_event_id=o.parent_remote_id
         CROSS JOIN event_sync_map m ON m.source_id=r.source_id AND m.external_uid=r.external_uid";

pub(super) fn load_dates(conn: &Connection) -> Result<HashMap<i64, HashSet<NaiveDate>>> {
    let mut stmt = conn.prepare_cached(OVERRIDE_DATES)?;
    let mut dates = HashMap::<_, HashSet<_>>::new();
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let original: String = row.get(1)?;
        let date = if original.len() == 8 {
            NaiveDate::parse_from_str(&original, "%Y%m%d")?
        } else {
            NaiveDateTime::parse_from_str(&original, "%Y%m%dT%H%M%SZ")?
                .and_utc()
                .with_timezone(&Local)
                .date_naive()
        };
        dates.entry(row.get(0)?).or_default().insert(date);
    }
    Ok(dates)
}

#[test]
fn empty_overrides_do_not_scan_the_synced_calendar() {
    use crate::services::database::Database;
    use rusqlite::StatementStatus;

    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    let conn = db.connection();
    conn.execute_batch(
        "INSERT INTO calendar_sources(id,name,ics_url) VALUES (1,'Test','https://example.org/calendar');
         WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i < 100)
         INSERT INTO event_remote_metadata(source_id,external_uid,remote_event_id)
         SELECT 1,'uid'||i,'id'||i FROM seq;",
    ).unwrap();
    let mut stmt = conn.prepare(OVERRIDE_DATES).unwrap();
    assert!(!stmt.exists([]).unwrap());
    assert_eq!(stmt.get_status(StatementStatus::FullscanStep), 0);
}
