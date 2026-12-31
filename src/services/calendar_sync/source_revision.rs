use super::*;
use crate::services::{database::Database, outbound_sync::OutboundSyncService};

const WORK: &str = "https://calendar.google.com/calendar/ical/work%40example.com/public/basic.ics";

fn setup() -> (Database, CalendarSource) {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    let draft = CalendarSourceService::new(db.connection())
        .create(CalendarSource {
            name: "Work".into(),
            ics_url: WORK.into(),
            sync_capability: "read_write".into(),
            ..Default::default()
        })
        .unwrap();
    (db, draft)
}

#[test]
fn stale_settings_do_not_roll_back_progress() {
    let (db, mut draft) = setup();
    let service = CalendarSourceService::new(db.connection());
    let id = draft.id.unwrap();
    service.set_api_sync_token(id, Some("advanced")).unwrap();
    service.mark_last_push_now(id).unwrap();
    let latest = service.get_by_id(id).unwrap().unwrap();
    draft.name = "Renamed".into();
    service.update(&draft).unwrap();
    let current = service.get_by_id(id).unwrap().unwrap();
    assert_eq!(current.api_sync_token.as_deref(), Some("advanced"));
    assert_eq!(current.last_push_at, latest.last_push_at);
    assert_eq!(current.name, draft.name);
}

#[test]
fn expanding_the_window_requests_a_full_refresh() {
    let (db, draft) = setup();
    let service = CalendarSourceService::new(db.connection());
    let id = draft.id.unwrap();
    service
        .set_api_sync_token(id, Some("previous-window"))
        .unwrap();
    let mut current = service.get_by_id(id).unwrap().unwrap();
    current.sync_future_days += 30;
    service.update(&current).unwrap();
    assert!(service
        .get_by_id(id)
        .unwrap()
        .unwrap()
        .api_sync_token
        .is_none());
}

#[test]
fn outstanding_changes_cannot_be_redirected_or_silently_lost() {
    let (db, mut draft) = setup();
    let service = CalendarSourceService::new(db.connection());
    let id = draft.id.unwrap();
    let queue = OutboundSyncService::new(db.connection());
    queue
        .enqueue_delete_for_identity(id, "queued", None)
        .unwrap();
    draft.ics_url = WORK.replace("work", "home");
    assert!(service.update(&draft).is_err());
    assert!(service.set_sync_capability(id, "read_only").is_err());
    assert!(service.delete(id).is_err());
    assert_eq!(service.get_by_id(id).unwrap().unwrap().ics_url, WORK);
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
}

#[test]
fn rotating_a_protected_link_for_the_same_id_keeps_edits_and_progress() {
    let (db, mut draft) = setup();
    let conn = db.connection();
    let service = CalendarSourceService::new(conn);
    let id = draft.id.unwrap();
    let queue = OutboundSyncService::new(conn);
    queue
        .enqueue_delete_for_identity(id, "queued", None)
        .unwrap();
    service.set_api_sync_token(id, Some("current")).unwrap();
    draft.ics_url = WORK.replace("public", "private-first");
    service.update(&draft).unwrap();
    let original = service.get_by_id(id).unwrap().unwrap();
    assert_ne!(original.ics_url, draft.ics_url);

    draft.ics_url = WORK
        .replace("work", "home")
        .replace("public", "private-wrong");
    let error = service.reconnect_original(&draft).unwrap_err();
    assert!(!error.to_string().contains("private-wrong"));
    assert_eq!(service.get_by_id(id).unwrap().unwrap(), original);
    assert_eq!(
        service.for_request(&original).unwrap().ics_url,
        WORK.replace("public", "private-first")
    );

    draft.ics_url = WORK.replace("%40", "@").replace("public", "private-second");
    service.update(&draft).unwrap();
    let saved = service.get_by_id(id).unwrap().unwrap();
    assert!(service.for_request(&original).is_err());
    assert_eq!(service.for_request(&saved).unwrap().ics_url, draft.ics_url);
    assert_eq!(saved.api_sync_token.as_deref(), Some("current"));
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
}

#[test]
fn restoring_a_missing_private_link_needs_confirmation_when_edits_are_attached() {
    use crate::services::credentials::Kind;
    for scrubbed in [false, true] {
        let (db, mut draft) = setup();
        let conn = db.connection();
        let service = CalendarSourceService::new(conn);
        let id = draft.id.unwrap();
        draft.ics_url = WORK.replace("public", "private-missing");
        service.update(&draft).unwrap();
        let saved = service.get_by_id(id).unwrap().unwrap();
        Kind::Feed.delete(conn, &saved.ics_url).unwrap();
        if scrubbed {
            conn.execute(
                "UPDATE calendar_sources SET ics_url=?1",
                [links::MISSING_FEED],
            )
            .unwrap();
        }
        let queue = OutboundSyncService::new(conn);
        queue
            .enqueue_delete_for_identity(id, "queued", None)
            .unwrap();
        service.set_api_sync_token(id, Some("old")).unwrap();
        assert!(service
            .update(&draft)
            .unwrap_err()
            .is::<ConfirmOriginalCalendar>());
        assert!(service
            .for_request(&service.get_by_id(id).unwrap().unwrap())
            .is_err());
        service.reconnect_original(&draft).unwrap();
        let restored = service.get_by_id(id).unwrap().unwrap();
        assert!(restored.api_sync_token.is_none());
        assert_eq!(
            service.for_request(&restored).unwrap().ics_url,
            draft.ics_url
        );
        assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
    }
}

#[test]
fn a_new_calendar_cannot_inherit_an_empty_sources_cursor_or_push_time() {
    let (db, mut draft) = setup();
    let service = CalendarSourceService::new(db.connection());
    let id = draft.id.unwrap();
    service
        .set_api_sync_token(id, Some("old-calendar"))
        .unwrap();
    service.mark_last_push_now(id).unwrap();
    service
        .update_sync_status(id, Some("success"), None)
        .unwrap();
    draft.ics_url = WORK.replace("work", "home");
    service.update(&draft).unwrap();
    let current = service.get_by_id(id).unwrap().unwrap();
    assert_eq!(current.ics_url, draft.ics_url);
    assert!(current.api_sync_token.is_none() && current.last_push_at.is_none());
    assert!(current.last_sync_status.is_none() && current.last_sync_at.is_none());
}

#[test]
fn changing_access_resets_the_cursor_only_if_the_change_is_safe() {
    let (db, mut draft) = setup();
    let conn = db.connection();
    let service = CalendarSourceService::new(conn);
    let id = draft.id.unwrap();
    service.set_api_sync_token(id, Some("old")).unwrap();
    let queue = OutboundSyncService::new(conn);
    queue
        .enqueue_delete_for_identity(id, "queued", None)
        .unwrap();
    conn.execute_batch("UPDATE outbound_sync_operations SET status='failed'")
        .unwrap();
    draft.sync_capability = "read_only".into();
    assert!(service.update(&draft).is_err());
    draft.sync_capability = "read_write".into();
    draft.enabled = false;
    service.update(&draft).unwrap();
    let saved = service.get_by_id(id).unwrap().unwrap();
    assert!(!saved.enabled);
    assert_eq!(saved.api_sync_token.as_deref(), Some("old"));
    assert_eq!(queue.queue_stats_for_source(id).unwrap().failed, 1);
    conn.execute_batch("UPDATE outbound_sync_operations SET status='completed'")
        .unwrap();
    service.set_sync_capability(id, "read_only").unwrap();
    assert!(service
        .get_by_id(id)
        .unwrap()
        .unwrap()
        .api_sync_token
        .is_none());
}
