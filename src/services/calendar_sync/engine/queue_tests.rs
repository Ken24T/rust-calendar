use super::safety_tests::database;
use super::*;
use crate::services::database::Database;
use std::cell::Cell;

fn payload() -> GoogleEventsSyncPayload {
    GoogleEventsSyncPayload::parse_events_response_body(
        r#"{
        "items":[{"id":"one","iCalUID":"test-id","etag":"initial","summary":"Original",
            "start":{"dateTime":"2026-12-20T09:00:00Z"},"end":{"dateTime":"2026-12-20T10:00:00Z"}}],
        "nextSyncToken":"new-cursor"}"#,
    )
    .unwrap()
}

fn source(conn: &Connection) -> CalendarSource {
    CalendarSourceService::new(conn)
        .get_by_id(1)
        .unwrap()
        .unwrap()
}

fn queued_db() -> Database {
    let db = database();
    let conn = db.connection();
    conn.execute_batch("UPDATE calendar_sources SET sync_capability='read_write', ics_url='https://calendar.google.com/calendar/ical/work/public/basic.ics'")
        .unwrap();
    CalendarSyncEngine::new(conn)
        .unwrap()
        .sync_source_from_google_payload(1, payload())
        .unwrap();
    edit(conn, "Edited");
    db
}

fn edit(conn: &Connection, title: &str) {
    let events = EventService::new(conn);
    let mut event = events.list_all().unwrap().remove(0);
    event.title = title.into();
    events.update_local(&event).unwrap();
}

fn expire(conn: &Connection) {
    conn.execute_batch("UPDATE outbound_sync_operations SET claim_until=0")
        .unwrap();
}

#[test]
fn cursor_failure_rolls_back_the_whole_google_page() {
    let db = database();
    let conn = db.connection();
    conn.execute_batch(
        "UPDATE calendar_sources SET api_sync_token='previous';
        CREATE TEMP TRIGGER reject_cursor BEFORE UPDATE OF api_sync_token ON calendar_sources
        BEGIN SELECT RAISE(ABORT,'cursor failure'); END;",
    )
    .unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    assert!(engine
        .sync_source_from_google_payload(1, payload())
        .is_err());
    assert_eq!(source(conn).api_sync_token.as_deref(), Some("previous"));
    assert!(EventService::new(conn).list_all().unwrap().is_empty());
    assert!(EventSyncMapService::new(conn)
        .list_by_source_id(1)
        .unwrap()
        .is_empty());
    assert!(EventSyncMapService::new(conn)
        .get_remote_metadata(1, "test-id")
        .unwrap()
        .is_none());
    conn.execute_batch("DROP TRIGGER reject_cursor").unwrap();
    assert_eq!(
        engine
            .sync_source_from_google_payload(1, payload())
            .unwrap()
            .created,
        1
    );
    assert_eq!(source(conn).api_sync_token.as_deref(), Some("new-cursor"));
}

#[test]
fn competing_connections_cannot_both_claim_or_finish_the_same_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("calendar.db");
    {
        let db = Database::new(path.to_str().unwrap()).unwrap();
        db.initialize_schema().unwrap();
        db.connection()
            .execute_batch(
                "INSERT INTO calendar_sources(id,name,ics_url,sync_capability)
          VALUES (1,'Concurrent','https://example.com/test.ics','read_write')",
            )
            .unwrap();
        OutboundSyncService::new(db.connection())
            .enqueue_delete_for_identity(1, "test-id", None)
            .unwrap();
    }
    let barrier = std::sync::Barrier::new(2);
    let first = std::thread::scope(|scope| {
        let claim = || {
            let db = Database::new(path.to_str().unwrap()).unwrap();
            barrier.wait();
            OutboundSyncService::new(db.connection())
                .claim_next(1, &source(db.connection()).ics_url)
                .unwrap()
        };
        let a = scope.spawn(claim);
        let b = scope.spawn(claim);
        a.join()
            .unwrap()
            .xor(b.join().unwrap())
            .expect("exactly one claim")
    });
    let db = Database::new(path.to_str().unwrap()).unwrap();
    let conn = db.connection();
    let queue = OutboundSyncService::new(conn);
    assert!(queue
        .claim_next(1, &source(conn).ics_url)
        .unwrap()
        .is_none());
    expire(conn);
    let second = queue.claim_next(1, &source(conn).ics_url).unwrap().unwrap();
    assert!(!queue
        .finish_claim(&first, |_| panic!("expired owner"))
        .unwrap());
    assert!(queue
        .finish_claim(&second, |id| queue.mark_operation_completed(id))
        .unwrap());
    assert_eq!(queue.queue_stats_for_source(1).unwrap().completed, 1);
}

#[test]
fn late_responses_do_not_acknowledge_newer_edits() {
    let db = queued_db();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let queue = OutboundSyncService::new(conn);
    let current = source(conn);
    let first = queue.claim_next(1, &source(conn).ics_url).unwrap().unwrap();
    assert!(engine
        .commit_google_payload(1, payload(), Some(&current))
        .is_err());
    edit(conn, "Newer");
    assert!(queue
        .claim_next(1, &source(conn).ics_url)
        .unwrap()
        .is_none());
    assert!(!queue
        .finish_claim(&first, |_| panic!("superseded edit"))
        .unwrap());
    assert!(engine
        .commit_google_payload(1, payload(), Some(&current))
        .is_err());
    let newer = queue.claim_next(1, &source(conn).ics_url).unwrap().unwrap();
    assert!(newer.operation.payload_json.unwrap().contains("Newer"));
    assert_eq!(
        EventService::new(conn).list_all().unwrap()[0].title,
        "Newer"
    );
}

struct Provider<'a> {
    conn: &'a Connection,
    remote: Option<GoogleRemoteEvent>,
    reads: Cell<usize>,
    writes: Cell<usize>,
    throttled: bool,
}

impl<'a> Provider<'a> {
    fn new(conn: &'a Connection, remote: Option<GoogleRemoteEvent>) -> Self {
        Self {
            conn,
            remote,
            reads: Cell::new(0),
            writes: Cell::new(0),
            throttled: false,
        }
    }
}

impl GoogleOutboundWriter for Provider<'_> {
    fn get_event(&self, _: &CalendarSource, id: &str) -> Result<Option<GoogleRemoteEvent>> {
        assert!(self.conn.is_autocommit());
        assert_eq!(id, "one");
        self.reads.set(self.reads.get() + 1);
        Ok(self.remote.clone())
    }
    fn update_event(
        &self,
        _: &CalendarSource,
        id: &str,
        _: &str,
        etag: Option<&str>,
    ) -> Result<GoogleRemoteEvent> {
        assert!(self.conn.is_autocommit());
        assert_eq!(id, "one");
        assert_eq!(etag, Some("initial"));
        self.writes.set(self.writes.get() + 1);
        if self.throttled {
            return Err(anyhow::Error::new(GoogleCalendarApiError::RetryAfter {
                status_code: 429,
                retry_after_minutes: 45,
            })
            .context("private request context"));
        }
        let mut result = payload().items.remove(0);
        result.etag = Some("changed".into());
        result.event = Some(EventService::new(self.conn).list_all()?.remove(0));
        Ok(result)
    }
    fn delete_event(&self, _: &CalendarSource, _: &str, _: Option<&str>) -> Result<()> {
        panic!("must not repeat an already applied delete")
    }
    fn detached_instance(&self, _: &CalendarSource, _: &str, _: &str) -> Result<GoogleRemoteEvent> {
        unreachable!()
    }
}

#[test]
fn throttled_write_stops_the_batch_and_keeps_both_edits_for_retry() {
    let db = queued_db();
    let conn = db.connection();
    let queue = OutboundSyncService::new(conn);
    queue
        .enqueue_delete_for_identity(1, "another", None)
        .unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let mut writer = Provider::new(conn, None);
    writer.throttled = true;
    let before = Local::now();
    let result = engine.process_pending_outbound_operations(&source(conn), &writer);
    let stats = queue.queue_stats_for_source(1).unwrap();
    assert_eq!((stats.failed, stats.pending, stats.processing), (1, 1, 0));
    let error = result.unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<GoogleCalendarApiError>()
            .unwrap()
            .retry_after_minutes(),
        Some(45)
    );
    let op = queue.list_failed_for_source(1, 1).unwrap().remove(0);
    let retry = chrono::DateTime::parse_from_rfc3339(op.next_retry_at.as_deref().unwrap()).unwrap();
    let delay = chrono::Duration::minutes(45);
    assert!(retry >= before + delay && retry <= Local::now() + delay);
    assert!(!op.last_error.unwrap().contains("private request context"));
    assert!(source(conn).last_push_at.is_none());

    // On the next due run, check the remote version before writing again.
    conn.execute_batch("UPDATE outbound_sync_operations SET next_retry_at='2001-01-01T00:00:00Z' WHERE status='failed'").unwrap();
    let writer = Provider::new(conn, Some(payload().items.remove(0)));
    engine
        .process_pending_outbound_operations(&source(conn), &writer)
        .unwrap();
    assert_eq!((writer.reads.get(), writer.writes.get()), (1, 1));
    assert_eq!(queue.queue_stats_for_source(1).unwrap().completed, 2);
}

#[test]
fn an_interruption_after_the_remote_write_does_not_repeat_it() {
    let db = queued_db();
    let conn = db.connection();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let queue = OutboundSyncService::new(conn);
    conn.execute_batch(
        "CREATE TEMP TRIGGER reject_completion BEFORE UPDATE ON outbound_sync_operations
        WHEN NEW.status='completed' BEGIN SELECT RAISE(ABORT,'lost acknowledgement'); END;",
    )
    .unwrap();
    let writer = Provider::new(conn, None);
    assert!(engine
        .process_pending_outbound_operations(&source(conn), &writer)
        .is_err());
    assert_eq!(writer.writes.get(), 1);
    assert_eq!(queue.queue_stats_for_source(1).unwrap().processing, 1);
    assert!(source(conn).last_push_at.is_none());
    let maps = EventSyncMapService::new(conn);
    assert_eq!(
        maps.get_remote_metadata(1, "test-id")
            .unwrap()
            .unwrap()
            .remote_etag
            .as_deref(),
        Some("initial")
    );
    conn.execute_batch("DROP TRIGGER reject_completion")
        .unwrap();
    expire(conn);
    let mut remote = payload().items.remove(0);
    remote.etag = Some("changed".into());
    remote.event.as_mut().unwrap().title = "Edited".into();
    let writer = Provider::new(conn, Some(remote));
    engine
        .process_pending_outbound_operations(&source(conn), &writer)
        .unwrap();
    assert_eq!((writer.reads.get(), writer.writes.get()), (1, 0));
    assert_eq!(queue.queue_stats_for_source(1).unwrap().completed, 1);
    assert!(source(conn).last_push_at.is_some());
    assert_eq!(
        maps.get_remote_metadata(1, "test-id")
            .unwrap()
            .unwrap()
            .remote_etag
            .as_deref(),
        Some("changed")
    );
}

#[test]
fn stale_legacy_claim_checks_the_server_and_respects_a_newer_version() {
    for changed in [false, true] {
        let db = queued_db();
        let conn = db.connection();
        conn.execute_batch("UPDATE outbound_sync_operations SET status='processing',updated_at='2000-01-01T00:00:00Z'").unwrap();
        let mut remote = payload().items.remove(0);
        if changed {
            remote.etag = Some("different".into());
        }
        let writer = Provider::new(conn, Some(remote));
        CalendarSyncEngine::new(conn)
            .unwrap()
            .process_pending_outbound_operations(&source(conn), &writer)
            .unwrap();
        assert_eq!(writer.reads.get(), 1);
        assert_eq!(writer.writes.get(), usize::from(!changed));
        let stats = OutboundSyncService::new(conn)
            .queue_stats_for_source(1)
            .unwrap();
        assert_eq!(stats.failed, i64::from(changed));
        assert_eq!(stats.completed, i64::from(!changed));
    }
}

#[test]
fn recovered_delete_checks_for_already_removed_event() {
    let db = queued_db();
    let conn = db.connection();
    let events = EventService::new(conn);
    events
        .delete_local(events.list_all().unwrap()[0].id.unwrap())
        .unwrap();
    let queue = OutboundSyncService::new(conn);
    queue.claim_next(1, &source(conn).ics_url).unwrap().unwrap();
    expire(conn);
    let writer = Provider::new(conn, None);
    CalendarSyncEngine::new(conn)
        .unwrap()
        .process_pending_outbound_operations(&source(conn), &writer)
        .unwrap();
    assert_eq!(writer.reads.get(), 1);
    assert_eq!(queue.queue_stats_for_source(1).unwrap().completed, 1);
    assert!(EventSyncMapService::new(conn)
        .get_remote_metadata(1, "test-id")
        .unwrap()
        .is_none());
}

#[test]
fn manual_retry_checks_the_provider_even_after_a_lost_response() {
    let db = queued_db();
    let conn = db.connection();
    let queue = OutboundSyncService::new(conn);
    let claim = queue.claim_next(1, &source(conn).ics_url).unwrap().unwrap();
    queue
        .finish_claim(&claim, |id| {
            queue.mark_operation_failed_with_retry(id, 1, 1, "Timeout")
        })
        .unwrap();
    assert_eq!(queue.reset_failed_for_source(1).unwrap(), 1);
    let mut remote = payload().items.remove(0);
    remote.event.as_mut().unwrap().title = "Edited".into();
    remote.etag = Some("changed".into());
    let writer = Provider::new(conn, Some(remote));
    CalendarSyncEngine::new(conn)
        .unwrap()
        .process_pending_outbound_operations(&source(conn), &writer)
        .unwrap();
    assert_eq!((writer.reads.get(), writer.writes.get()), (1, 0));
    assert_eq!(queue.queue_stats_for_source(1).unwrap().completed, 1);
}

#[test]
fn bulk_retry_leaves_open_conflicts_for_explicit_review() {
    let db = queued_db();
    let conn = db.connection();
    let mut changed = payload();
    changed.items[0].event.as_mut().unwrap().title = "Remote edit".into();
    CalendarSyncEngine::new(conn)
        .unwrap()
        .sync_source_from_google_payload(1, changed)
        .unwrap();
    let queue = OutboundSyncService::new(conn);
    assert_eq!(queue.queue_stats_for_source(1).unwrap().failed, 1);
    assert_eq!(queue.reset_failed_for_source(1).unwrap(), 0);
}

#[test]
fn source_revision_stops_a_stale_worker_before_the_first_request() {
    for change in [
        "enabled=0",
        "sync_capability='read_only'",
        "ics_url='https://calendar.google.com/calendar/ical/other/public/basic.ics'",
    ] {
        let db = queued_db();
        let conn = db.connection();
        let original = source(conn);
        conn.execute_batch(&format!("UPDATE calendar_sources SET {change}"))
            .unwrap();
        let engine = CalendarSyncEngine::new(conn).unwrap();
        let writer = Provider::new(conn, None);
        let result = engine.process_pending_outbound_operations(&original, &writer);
        assert_eq!(
            (writer.reads.get(), writer.writes.get()),
            (0, 0),
            "{change}"
        );
        assert!(result.is_err());
        assert_eq!(
            OutboundSyncService::new(conn)
                .queue_stats_for_source(1)
                .unwrap()
                .pending,
            1
        );
    }
}

#[test]
fn source_revision_checks_each_claim_and_keeps_an_acknowledged_write() {
    let db = queued_db();
    let conn = db.connection();
    let service = CalendarSourceService::new(conn);
    let queue = OutboundSyncService::new(conn);
    queue.enqueue_delete_for_identity(1, "later", None).unwrap();
    let mut subscription = source(conn);
    subscription.ics_url = subscription.ics_url.replace("public", "private-test");
    service.update(&subscription).unwrap();
    let saved = source(conn);
    assert_ne!(subscription.ics_url, saved.ics_url);

    // The first write completes after a pause, before the next claim.
    conn.execute_batch(
        "CREATE TEMP TRIGGER pause_on_ack AFTER UPDATE OF status ON outbound_sync_operations
        WHEN NEW.status='completed' BEGIN UPDATE calendar_sources SET enabled=0; END;",
    )
    .unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let writer = Provider::new(conn, None);
    assert!(engine
        .process_pending_outbound_operations(&saved, &writer)
        .is_err());
    let stats = queue.queue_stats_for_source(1).unwrap();
    assert_eq!(
        (stats.completed, stats.pending, stats.processing),
        (1, 1, 0)
    );
    assert_eq!(writer.writes.get(), 1);
    assert!(source(conn).last_push_at.is_some());
    assert!(engine
        .sync_source_with(1, |_| panic!("disabled source started"))
        .is_err());
    assert!(engine
        .preview_source(1)
        .unwrap_err()
        .to_string()
        .contains("Enable"));
}

#[test]
fn source_revision_removal_waits_for_claims_and_keeps_local_events() {
    let db = queued_db();
    let conn = db.connection();
    let service = CalendarSourceService::new(conn);
    let current = source(conn);
    let events = EventService::new(conn).list_all().unwrap();
    let queue = OutboundSyncService::new(conn);
    queue.claim_next(1, &current.ics_url).unwrap().unwrap();
    assert!(service.remove_confirmed(&current).is_err());
    assert_eq!(queue.queue_stats_for_source(1).unwrap().processing, 1);
    expire(conn);
    assert!(service.delete(1).is_err());
    service.remove_confirmed(&current).unwrap();
    assert!(service.get_by_id(1).unwrap().is_none());
    assert_eq!(EventService::new(conn).list_all().unwrap(), events);
    assert!(EventSyncMapService::new(conn)
        .list_by_source_id(1)
        .unwrap()
        .is_empty());
    assert_eq!(queue.queue_stats_for_source(1).unwrap().processing, 0);
}

#[test]
fn source_revision_mapped_events_alone_prevent_retargeting() {
    let db = queued_db();
    let conn = db.connection();
    conn.execute_batch("DELETE FROM outbound_sync_operations; DELETE FROM event_remote_metadata;")
        .unwrap();
    let service = CalendarSourceService::new(conn);
    let mut draft = source(conn);
    draft.ics_url = draft.ics_url.replace("work", "home");
    assert!(service.update(&draft).is_err());
    assert_eq!(
        EventSyncMapService::new(conn)
            .list_by_source_id(1)
            .unwrap()
            .len(),
        1
    );
    assert_ne!(source(conn).ics_url, draft.ics_url);
}
