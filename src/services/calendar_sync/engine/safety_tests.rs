use super::*;
use crate::services::database::Database;

pub(super) fn database() -> Database {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    db.connection()
        .execute(
            "INSERT INTO calendar_sources(id, name, ics_url, sync_past_days, sync_future_days)
         VALUES (1, 'Test', 'https://example.com/test.ics', 3650, 3650)",
            [],
        )
        .unwrap();
    db
}

fn calendar(entries: &str) -> String {
    format!("BEGIN:VCALENDAR\nVERSION:2.0\n{entries}END:VCALENDAR\n")
}

const FIRST: &str = "BEGIN:VEVENT\nUID:first\nDTSTART:20261201T120000Z\nSUMMARY:One\nEND:VEVENT\n";
const SECOND: &str =
    "BEGIN:VEVENT\nUID:second\nDTSTART:20261202T120000Z\nSUMMARY:Two\nEND:VEVENT\n";

fn both() -> String {
    calendar(&format!("{FIRST}{SECOND}"))
}

fn expire_missing(conn: &Connection) {
    conn.execute("UPDATE event_sync_map SET purge_after_at = '2001-01-01T00:00:00Z' WHERE first_missing_at IS NOT NULL", []).unwrap();
}

fn state(conn: &Connection) -> (Vec<Event>, Vec<EventSyncMap>) {
    (
        EventService::new(conn).list_all().unwrap(),
        EventSyncMapService::new(conn).list_by_source_id(1).unwrap(),
    )
}

#[test]
fn incomplete_snapshot_cannot_change_events_or_advance_missing_timers() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let complete = both();
    engine.sync_source_from_ics(1, &complete).unwrap();
    let previous = state(conn);
    for bad in [
        complete.split("SUMMARY:Two").next().unwrap().to_string(),
        complete.replace("END:VCALENDAR", ""),
        complete.replace("SUMMARY:Two", ""),
        complete.replace("UID:second", ""),
        complete.replace("UID:second", "UID:first"),
        complete.replace("DTSTART:20261202T120000Z", ""),
        complete.replace("SUMMARY:Two", "DTSTART:20261202T120000Z"),
        complete.replace("END:VEVENT", "END:VALARM"),
        complete.replace("END:VCALENDAR", "END:VCALENDAR\nBEGIN:VCALENDAR"),
        complete.replace("20261202T120000Z", "202€1202T120000Z"),
        calendar("METHOD:CANCEL\n"),
        "<html>BEGIN:VCALENDAR</html>".into(),
    ] {
        let bad = bad.replace("SUMMARY:One", "SUMMARY:Changed");
        assert!(engine.preview_source_from_ics(1, &bad).is_err(), "{bad:?}");
        assert!(engine.sync_source_from_ics(1, &bad).is_err(), "{bad:?}");
        assert_eq!(state(conn), previous);
    }
    engine.sync_source_from_ics(1, &calendar(FIRST)).unwrap();
    expire_missing(conn);
    let staged = state(conn);
    assert!(engine
        .sync_source_from_ics(1, &calendar(FIRST).replace("END:VCALENDAR", ""))
        .is_err());
    assert_eq!(state(conn), staged);
    let recovered = engine.sync_source_from_ics(1, &complete).unwrap();
    assert_eq!(recovered.unchanged, 2);
    assert!(state(conn)
        .1
        .iter()
        .all(|m| m.first_missing_at.is_none() && m.purge_after_at.is_none()));
}

#[test]
fn a_complete_empty_calendar_respects_the_deletion_grace_period() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine.sync_source_from_ics(1, &both()).unwrap();
    assert_eq!(
        engine
            .sync_source_from_ics(1, &calendar(""))
            .unwrap()
            .deleted,
        0
    );
    assert_eq!(state(conn).0.len(), 2);
    expire_missing(conn);
    assert_eq!(
        engine
            .sync_source_from_ics(1, &calendar(""))
            .unwrap()
            .deleted,
        2
    );
    assert_eq!(state(conn), (vec![], vec![]));
}

#[test]
fn mapping_failure_rolls_back_the_whole_batch_before_retry() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    conn.execute_batch(
        "CREATE TEMP TRIGGER reject_map BEFORE INSERT ON event_sync_map
        WHEN NEW.external_uid='second' BEGIN SELECT RAISE(ABORT, 'map failure'); END;",
    )
    .unwrap();
    assert!(engine.sync_source_from_ics(1, &both()).is_err());
    assert_eq!(state(conn), (vec![], vec![]));
    conn.execute_batch("DROP TRIGGER reject_map").unwrap();
    assert_eq!(engine.sync_source_from_ics(1, &both()).unwrap().created, 2);
    assert_eq!(state(conn).0.len(), 2);
    assert_eq!(state(conn).1.len(), 2);
}

#[test]
fn purge_failure_keeps_mappings_and_rolls_back_earlier_updates() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine.sync_source_from_ics(1, &both()).unwrap();
    engine.sync_source_from_ics(1, &calendar(FIRST)).unwrap();
    expire_missing(conn);
    let before = state(conn);
    conn.execute_batch(
        "CREATE TEMP TRIGGER reject_delete BEFORE DELETE ON events
        BEGIN SELECT RAISE(ABORT, 'delete failure'); END;",
    )
    .unwrap();
    assert!(engine
        .sync_source_from_ics(1, &calendar(FIRST).replace("One", "Changed"))
        .is_err());
    assert_eq!(state(conn), before);
}

#[test]
fn failed_local_queue_write_preserves_the_event_and_its_mapping() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine.sync_source_from_ics(1, &calendar(FIRST)).unwrap();
    conn.execute_batch(
        "UPDATE calendar_sources SET sync_capability='read_write';
        CREATE TEMP TRIGGER reject_queue BEFORE INSERT ON outbound_sync_operations
        BEGIN SELECT RAISE(ABORT, 'queue failure'); END;",
    )
    .unwrap();
    let before = state(conn);
    let mut edit = before.0[0].clone();
    edit.title = "edit".into();
    let events = EventService::new(conn);
    assert!(events.update_local(&edit).is_err());
    assert_eq!(state(conn), before);
    assert!(events.delete_local(edit.id.unwrap()).is_err());
    assert_eq!(state(conn), before);
}

#[test]
fn folded_lines_and_nested_components_keep_their_own_properties() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let feed = calendar("BEGIN:VTIMEZONE\nTZID:Test\nBEGIN:STANDARD\nDTSTART:19700101T000000\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VEVENT\nUID:123\nDTSTART:20260701T120000Z\nSUMMARY:Team\n  meeting\nDESCRIPTION:Event notes\nBEGIN:VALARM\nDESCRIPTION:Alert\nEND:VALARM\nEND:VEVENT\n");
    engine
        .sync_source_from_ics(1, &feed.replace('\n', "\r\n"))
        .unwrap();
    let event = state(conn).0.remove(0);
    assert_eq!(event.title, "Team meeting");
    assert_eq!(event.description.as_deref(), Some("Event notes"));
}

#[test]
fn a_date_filter_is_not_evidence_of_deletion() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine.sync_source_from_ics(1, &both()).unwrap();
    engine.sync_source_from_ics(1, &calendar(FIRST)).unwrap();
    expire_missing(conn);
    let moved = both().replace("20261202", "22001202");
    assert_eq!(
        engine.preview_source_from_ics(1, &moved).unwrap().deleted,
        0
    );
    let result = engine.sync_source_from_ics(1, &moved).unwrap();
    assert_eq!(result.skipped_filtered, 1);
    assert_eq!(result.deleted, 0);
    assert!(state(conn).1.iter().all(|m| m.first_missing_at.is_none()));
}

#[test]
fn failed_parent_queue_write_rolls_back_detached_occurrence() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let series = calendar(&FIRST.replace("END:VEVENT", "RRULE:FREQ=DAILY\nEND:VEVENT"));
    engine.sync_source_from_ics(1, &series).unwrap();
    conn.execute_batch(
        "UPDATE calendar_sources SET sync_capability='read_write';
        CREATE TEMP TRIGGER reject_parent BEFORE INSERT ON outbound_sync_operations
        WHEN NEW.external_uid='first' BEGIN SELECT RAISE(ABORT,'parent failure'); END;",
    )
    .unwrap();
    let before = state(conn);
    let event = &before.0[0];
    let events = EventService::new(conn);
    assert!(events
        .detach_occurrence_local(event.id.unwrap(), event.start, event.clone())
        .is_err());
    assert_eq!(state(conn), before);
    assert_eq!(
        OutboundSyncService::new(conn)
            .queue_stats_for_source(1)
            .unwrap()
            .pending,
        0
    );
    assert!(events
        .delete_occurrence_local(event.id.unwrap(), event.start)
        .is_err());
    assert_eq!(state(conn), before);
}

#[test]
fn failed_poll_keeps_last_successful_time() {
    let db = database();
    let sources = CalendarSourceService::new(db.connection());
    sources
        .update_sync_status(1, Some("success"), None)
        .unwrap();
    let previous = sources.get_by_id(1).unwrap().unwrap().last_sync_at;
    sources
        .update_sync_status(1, Some("failed"), Some("incomplete feed"))
        .unwrap();
    let current = sources.get_by_id(1).unwrap().unwrap();
    assert_eq!(previous, current.last_sync_at);
    assert_eq!(current.last_sync_status.as_deref(), Some("failed"));
}

#[test]
fn daily_subscription_keeps_all_exclusions_and_ends_on_the_next_local_date() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let feed = calendar("BEGIN:VEVENT\nUID:holiday\nDTSTART;VALUE=DATE:20261004\nSUMMARY:Holiday\nRRULE:FREQ=DAILY;COUNT=4\nEXDATE;VALUE=DATE:20261005\nEXDATE;VALUE=DATE:20261006\nEND:VEVENT\n");
    engine.sync_source_from_ics(1, &feed).unwrap();
    let event = state(conn).0.remove(0);
    assert_eq!(
        event.end.date_naive(),
        event.start.date_naive().succ_opt().unwrap()
    );
    assert_eq!(event.end.time(), chrono::NaiveTime::MIN);
    assert_eq!(event.recurrence_exceptions.unwrap().len(), 2);
}
