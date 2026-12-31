//! Provider fixtures only. Never connect to a Google account in these tests.
use super::safety_tests::database;
use super::*;

fn page(items: &str) -> GoogleEventsSyncPayload {
    GoogleEventsSyncPayload::parse_events_response_body(&format!(
        r#"{{"items":[{items}],"nextSyncToken":"token"}}"#
    ))
    .unwrap()
}

const NORMAL: &str = r#"{"id":"first","iCalUID":"item","summary":"One",
    "start":{"date":"2027-01-04"},"end":{"date":"2027-01-05"}}"#;
const CANCEL: &str = r#"{"id":"first","status":"cancelled"}"#;
const SERIES: &str = r#"{"id":"series","iCalUID":"daily","summary":"Daily",
    "start":{"date":"2027-01-04"},"end":{"date":"2027-01-05"},
    "recurrence":["RRULE:FREQ=DAILY;COUNT=3"]}"#;
const EXCEPTION: &str = r#"{"id":"exception","status":"cancelled",
    "recurringEventId":"series","originalStartTime":{"date":"2027-01-05"}}"#;

#[test]
fn id_only_cancellation_previews_and_deletes_only_its_own_source() {
    let db = database();
    let conn = db.connection();
    conn.execute("INSERT INTO calendar_sources(id, name, ics_url) VALUES (2,'Second','https://example.org/two')", []).unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    for source in [1, 2] {
        engine
            .sync_source_from_google_payload(source, page(NORMAL))
            .unwrap();
    }
    let events = EventService::new(conn);
    assert_eq!(
        engine
            .preview_source_from_google_payload(1, page(CANCEL))
            .unwrap()
            .deleted,
        1
    );
    assert_eq!(events.list_all().unwrap().len(), 2);
    assert_eq!(
        engine
            .sync_source_from_google_payload(1, page(CANCEL))
            .unwrap()
            .deleted,
        1
    );
    assert_eq!(
        engine
            .sync_source_from_google_payload(1, page(CANCEL))
            .unwrap()
            .deleted,
        0
    );
    assert_eq!(events.list_all().unwrap().len(), 1);
    let maps = EventSyncMapService::new(conn);
    assert!(maps.get_remote_metadata(1, "item").unwrap().is_none());
    assert!(maps.get_remote_metadata(2, "item").unwrap().is_some());
}

#[test]
fn stale_cancellation_cannot_delete_a_replacement_with_the_same_uid() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine
        .sync_source_from_google_payload(1, page(NORMAL))
        .unwrap();
    let stale = page(r#"{"id":"old","iCalUID":"item","status":"cancelled"}"#);
    assert_eq!(
        engine
            .sync_source_from_google_payload(1, stale)
            .unwrap()
            .deleted,
        0
    );
    assert_eq!(EventService::new(conn).list_all().unwrap().len(), 1);
}

fn titles(conn: &Connection) -> Vec<String> {
    let from = chrono::NaiveDate::from_ymd_opt(2027, 1, 4)
        .unwrap()
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .unwrap();
    EventService::new(conn)
        .expand_recurring_events(from, from + chrono::Duration::days(4))
        .unwrap()
        .into_iter()
        .map(|event| format!("{} {}", event.start.format("%d"), event.title))
        .collect()
}

#[test]
fn recurring_changes_suppress_only_the_original_occurrence_across_refreshes() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine
        .sync_source_from_google_payload(1, page(SERIES))
        .unwrap();
    engine
        .preview_source_from_google_payload(1, page(EXCEPTION))
        .unwrap();
    assert_eq!(titles(conn), ["04 Daily", "05 Daily", "06 Daily"]);
    engine
        .sync_source_from_google_payload(1, page(EXCEPTION))
        .unwrap();
    engine
        .sync_source_from_google_payload(1, page(SERIES))
        .unwrap();
    assert_eq!(titles(conn), ["04 Daily", "06 Daily"]);
    let moved = r#"{"id":"exception","iCalUID":"daily","summary":"Moved",
            "recurringEventId":"series","originalStartTime":{"date":"2027-01-05"},
            "start":{"date":"2027-01-07"},"end":{"date":"2027-01-08"}}"#;
    engine
        .sync_source_from_google_payload(1, page(moved))
        .unwrap();
    assert_eq!(titles(conn), ["04 Daily", "06 Daily", "07 Moved"]);
    engine
        .sync_source_from_google_payload(1, page(EXCEPTION))
        .unwrap();
    assert_eq!(titles(conn), ["04 Daily", "06 Daily"]);
    assert!(EventService::new(conn).list_all().unwrap()[0]
        .recurrence_exceptions
        .is_none());
}

fn remote_edit_after_failed_delete() -> crate::services::database::Database {
    let db = database();
    let conn = db.connection();
    conn.execute_batch("UPDATE calendar_sources SET sync_capability='read_write'")
        .unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let events = EventService::new(conn);
    engine
        .sync_source_from_google_payload(1, page(NORMAL))
        .unwrap();
    events
        .delete_local(events.list_all().unwrap()[0].id.unwrap())
        .unwrap();
    let queue = OutboundSyncService::new(conn);
    let op = queue
        .active_operation_for_identity(1, "item")
        .unwrap()
        .unwrap();
    queue
        .mark_operation_failed_with_retry(op.id.unwrap(), 1, 15, "timeout")
        .unwrap();
    let same = engine
        .sync_source_from_google_payload(1, page(NORMAL))
        .unwrap();
    assert_eq!((same.unchanged, same.created, same.conflicts), (1, 0, 0));
    assert!(events.list_all().unwrap().is_empty());
    assert!(queue
        .active_operation_for_identity(1, "item")
        .unwrap()
        .unwrap()
        .next_retry_at
        .is_some());
    let changed = page(&NORMAL.replace("One", "Changed"));
    assert_eq!(
        engine
            .preview_source_from_google_payload(1, changed.clone())
            .unwrap()
            .conflicts,
        1
    );
    assert_eq!(queue.queue_stats_for_source(1).unwrap().failed, 1);
    assert_eq!(
        engine
            .sync_source_from_google_payload(1, changed)
            .unwrap()
            .conflicts,
        1
    );
    assert_eq!(events.list_all().unwrap()[0].title, "Changed");
    db
}

#[test]
fn remote_edit_after_failed_local_delete_needs_explicit_review() {
    let db = remote_edit_after_failed_delete();
    let conn = db.connection();
    let queue = OutboundSyncService::new(conn);
    assert_eq!(queue.reset_failed_for_source(1).unwrap(), 0);
    assert_eq!(
        SyncConflictService::new(conn)
            .count_open_for_source(1)
            .unwrap(),
        1
    );
}

#[test]
fn conflict_keep_remote_prevents_bulk_retry_of_the_discarded_deletion() {
    let db = remote_edit_after_failed_delete();
    let conn = db.connection();
    let conflicts = SyncConflictService::new(conn);
    let conflict = conflicts.list_open_for_source(1, 1).unwrap().pop().unwrap();
    conflicts
        .mark_resolved(conflict.id.unwrap(), SYNC_CONFLICT_RESOLUTION_REMOTE_WINS)
        .unwrap();

    let queue = OutboundSyncService::new(conn);
    assert_eq!(conflicts.count_open_for_source(1).unwrap(), 0);
    assert_eq!(queue.reset_failed_for_source(1).unwrap(), 0);
    assert!(queue.list_runnable_for_source(1, 10).unwrap().is_empty());
    assert!(queue
        .active_operation_for_identity(1, "item")
        .unwrap()
        .is_none());
    assert_eq!(
        EventService::new(conn).list_all().unwrap()[0].title,
        "Changed"
    );
}

#[test]
fn conflict_retry_local_and_resolution_commit_together() {
    use crate::models::sync_conflict::SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL;
    let db = remote_edit_after_failed_delete();
    let conn = db.connection();
    let queue = OutboundSyncService::new(conn);
    let conflicts = SyncConflictService::new(conn);
    let conflict = conflicts.list_open_for_source(1, 1).unwrap().pop().unwrap();
    let id = conflict.id.unwrap();
    conn.execute_batch(
        "CREATE TEMP TRIGGER reject_resolution BEFORE UPDATE ON sync_conflicts
        BEGIN SELECT RAISE(ABORT, 'reject resolution'); END;",
    )
    .unwrap();
    assert!(conflicts
        .mark_resolved(id, SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL)
        .is_err());
    assert_eq!(conflicts.count_open_for_source(1).unwrap(), 1);
    assert!(queue.list_runnable_for_source(1, 10).unwrap().is_empty());
    assert_eq!(queue.queue_stats_for_source(1).unwrap().failed, 1);

    conn.execute_batch("DROP TRIGGER reject_resolution")
        .unwrap();
    conflicts
        .mark_resolved(id, SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL)
        .unwrap();
    assert_eq!(conflicts.count_open_for_source(1).unwrap(), 0);
    let ready = queue.list_runnable_for_source(1, 10).unwrap();
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].id, conflict.outbound_operation_id);
    assert!(conflicts
        .mark_resolved(id, SYNC_CONFLICT_RESOLUTION_REMOTE_WINS)
        .is_err());
}

#[test]
fn conflict_cannot_discard_a_newer_edit_with_the_same_queue_id() {
    let db = remote_edit_after_failed_delete();
    let conn = db.connection();
    let conflicts = SyncConflictService::new(conn);
    let conflict = conflicts.list_open_for_source(1, 1).unwrap().pop().unwrap();
    let queue = OutboundSyncService::new(conn);
    queue
        .enqueue_delete_for_identity(1, "item", Some("newer"))
        .unwrap();
    let before = queue
        .active_operation_for_identity(1, "item")
        .unwrap()
        .unwrap();
    assert_eq!(before.id, conflict.outbound_operation_id);
    assert!(conflicts
        .mark_resolved(conflict.id.unwrap(), SYNC_CONFLICT_RESOLUTION_REMOTE_WINS)
        .is_err());
    assert_eq!(
        queue.active_operation_for_identity(1, "item").unwrap(),
        Some(before)
    );
    assert_eq!(conflicts.count_open_for_source(1).unwrap(), 1);
}

#[test]
fn failed_page_cannot_apply_a_cancellation_or_an_exception_before_the_cursor() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine
        .sync_source_from_google_payload(1, page(&format!("{SERIES},{NORMAL}")))
        .unwrap();
    conn.execute_batch(
        "UPDATE calendar_sources SET api_sync_token='last-good';
         CREATE TEMP TRIGGER reject_page BEFORE UPDATE OF api_sync_token ON calendar_sources
         BEGIN SELECT RAISE(ABORT,'cursor failure'); END;",
    )
    .unwrap();
    let changes = page(&format!("{EXCEPTION},{CANCEL}"));
    assert!(engine
        .sync_source_from_google_payload(1, changes.clone())
        .is_err());
    let source = CalendarSourceService::new(conn)
        .get_by_id(1)
        .unwrap()
        .unwrap();
    assert_eq!(source.api_sync_token.as_deref(), Some("last-good"));
    assert_eq!(titles(conn).len(), 4);
    assert!(EventSyncMapService::new(conn)
        .get_remote_metadata(1, "item")
        .unwrap()
        .is_some());
    conn.execute_batch("DROP TRIGGER reject_page").unwrap();
    engine.sync_source_from_google_payload(1, changes).unwrap();
    assert_eq!(titles(conn), ["04 Daily", "06 Daily"]);
    engine
        .sync_source_from_google_payload(1, page(r#"{"id":"series","status":"cancelled"}"#))
        .unwrap();
    assert!(titles(conn).is_empty());
    assert_eq!(
        conn.query_row(
            "SELECT count(*) FROM google_occurrence_overrides",
            [],
            |row| row.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn ambiguous_or_duplicate_remote_ids_roll_back_the_page() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    assert!(engine
        .sync_source_from_google_payload(1, page(&format!("{NORMAL},{CANCEL}")))
        .is_err());
    assert!(titles(conn).is_empty());
    engine
        .sync_source_from_google_payload(1, page(NORMAL))
        .unwrap();
    conn.execute(
        "INSERT INTO event_remote_metadata(source_id, external_uid,remote_event_id)
                  VALUES (1,'ambiguous','first')",
        [],
    )
    .unwrap();
    assert!(engine
        .sync_source_from_google_payload(1, page(CANCEL))
        .is_err());
    assert_eq!(titles(conn), ["04 One"]);
}

#[test]
fn timed_exception_before_its_master_matches_the_local_date() {
    let db = database();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let timed = r#"{"id":"ex","status":"cancelled","recurringEventId":"id",
               "originalStartTime":{"dateTime":"2027-01-05T00:30:00+11:00"}},
               {"id":"id","iCalUID":"uid","summary":"Test",
               "start":{"dateTime":"2027-01-04T00:30:00+11:00"},
               "end":{"dateTime":"2027-01-04T01:30:00+11:00"},
               "recurrence":["RRULE:FREQ=DAILY;COUNT=3"]}"#;
    engine
        .sync_source_from_google_payload(1, page(timed))
        .unwrap();
    let first = chrono::DateTime::parse_from_rfc3339("2027-01-04T00:30:00+11:00")
        .unwrap()
        .with_timezone(&Local);
    let dates: Vec<_> = EventService::new(conn)
        .expand_recurring_events(first, first + chrono::Duration::days(4))
        .unwrap()
        .into_iter()
        .map(|e| e.start)
        .collect();
    assert_eq!(dates, [first, first + chrono::Duration::days(2)]);
}

#[test]
fn partial_google_identities_cannot_become_deletions_of_a_series() {
    for event in [
        r#"{"id":"","iCalUID":"a","status":"cancelled"}"#,
        r#"{"id":"a","iCalUID":"series","recurringEventId":"parent","status":"cancelled"}"#,
        r#"{"id":"a","iCalUID":"series","originalStartTime":{"date":"broken"},"status":"cancelled"}"#,
        r#"{"id":"a","start":{"date":"2027-01-04"},"end":{"date":"2027-01-05"}}"#,
    ] {
        assert!(
            GoogleEventsSyncPayload::parse_events_response_body(&format!(
                r#"{{"items":[{event}],"nextSyncToken":"token"}}"#
            ))
            .is_err()
        );
    }
}

#[test]
fn an_invalid_initial_sync_window_fails_before_fetch() {
    let db = database();
    let service = CalendarSourceService::new(db.connection());
    let mut source = service.get_by_id(1).unwrap().unwrap();
    source.sync_past_days = i64::MAX;
    // Invalid query construction must be checked without making requests.
    assert!(super::super::google_api::initial_sync_window(&source, Local::now()).is_err());
    source.api_sync_token = Some("known".to_owned());
    assert_eq!(
        super::super::google_api::initial_sync_window(&source, Local::now()).unwrap(),
        None
    );
}

#[test]
fn scheduled_backoff_survives_error_redaction_and_is_recorded_without_secrets() {
    use crate::services::calendar_sync::scheduler::CalendarSyncScheduler;
    let db = database();
    let conn = db.connection();
    conn.execute_batch("UPDATE calendar_sources SET poll_interval_minutes=5")
        .unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let mut scheduler = CalendarSyncScheduler::with_startup_delay(chrono::Duration::zero());
    let now = Local::now();
    let result = scheduler
        .tick_with_runner_at(conn, now, |id| {
            engine.sync_source_with(id, |_| {
                Err(anyhow::Error::new(GoogleCalendarApiError::RetryAfter {
                    status_code: 429,
                    retry_after_minutes: 45,
                })
                .context("Bearer private-value https://example.org/sensitive"))
            })
        })
        .unwrap();
    let diagnostics = CalendarSourceService::new(conn)
        .latest_sync_run(1)
        .unwrap()
        .unwrap();
    assert_eq!(diagnostics.status, "backoff");
    let outputs = [
        result.failed_sources[0].1.as_str(),
        diagnostics.error_message.as_deref().unwrap(),
    ];
    for message in outputs {
        assert!(!message.contains("private-value") && !message.contains("sensitive"));
    }
    assert_eq!(
        result.next_due_in,
        Some(std::time::Duration::from_secs(45 * 60))
    );
    let before = scheduler
        .tick_with_runner_at(conn, now + chrono::Duration::minutes(44), |_| {
            panic!("Early retry")
        })
        .unwrap();
    assert_eq!(before.attempted_count(), 0);
}

#[test]
fn conflict_rejects_an_outdated_dialog_and_later_failed_edit() {
    let db = remote_edit_after_failed_delete();
    let conn = db.connection();
    let conflicts = SyncConflictService::new(conn);
    let old = conflicts.list_open_for_source(1, 1).unwrap().pop().unwrap();
    let mut revised = old.clone();
    revised.remote_change_type = "delete".into();
    let current = conflicts.upsert_open(&revised).unwrap();
    assert_eq!(old.id, current.id);
    assert!(conflicts
        .resolve_reviewed(&old, SYNC_CONFLICT_RESOLUTION_REMOTE_WINS)
        .is_err());

    // An unrelated failure on a more recent edit may reuse both the ID and the operation type.
    conn.execute_batch("UPDATE outbound_sync_operations SET updated_at='2099-01-01T00:00:00Z'")
        .unwrap();
    assert!(conflicts
        .resolve_reviewed(&current, SYNC_CONFLICT_RESOLUTION_REMOTE_WINS)
        .is_err());
    assert_eq!(conflicts.count_open_for_source(1).unwrap(), 1);
    assert_eq!(
        OutboundSyncService::new(conn)
            .queue_stats_for_source(1)
            .unwrap()
            .failed,
        1
    );
}
