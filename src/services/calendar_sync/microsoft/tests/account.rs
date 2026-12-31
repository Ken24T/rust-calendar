use super::*;
use crate::models::calendar_source::{SyncRoute, MICROSOFT_GRAPH_SOURCE_TYPE};

#[test]
fn first_upgrade_preserves_google_link_login_queue_and_event_ids() {
    let db = db();
    let conn = db.connection();
    conn.execute_batch(
        "DROP VIEW microsoft_editable_events;
        DROP TABLE microsoft_changes;
        DROP TRIGGER microsoft_enable_guard;
        DROP TRIGGER calendar_source_provider_guard;
        DROP TRIGGER microsoft_source_insert;
        DROP TRIGGER microsoft_outbound_guard;
        DROP TABLE microsoft_accounts;",
    )
    .unwrap();
    let sources = CalendarSourceService::new(conn);
    let google = sources
        .create(CalendarSource {
            name: "Work".into(),
            ics_url: "https://calendar.google.com/calendar/ical/team/private-fixture/basic.ics"
                .into(),
            sync_capability: "read_write".into(),
            api_sync_token: Some("cursor".into()),
            ..Default::default()
        })
        .unwrap();
    let id = google.id.unwrap();
    let secret = Kind::Google
        .replace(conn, None, "google-login", |handle| {
            conn.execute(
                "INSERT INTO google_account(id,credential_ref) VALUES(1,?1)",
                [handle],
            )?;
            Ok(handle.to_string())
        })
        .unwrap();
    let event =
        crate::models::event::Event::new("Google event", window().from, window().to).unwrap();
    let mut event = EventService::new(conn).create(event).unwrap();
    conn.execute(
        "INSERT INTO event_sync_map(source_id,external_uid,local_event_id) VALUES(?1,'same',?2)",
        params![id, event.id],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO countdown_cards(event_id,event_title,start_at) VALUES(?1,'Google event',?2)",
        params![event.id, event.start.to_rfc3339()],
    )
    .unwrap();
    event.title = "Pending edit".into();
    EventService::new(conn).update_local(&event).unwrap();

    db.initialize_schema().unwrap();
    let work = add(conn, "a");
    let other = add(conn, "b");
    db.initialize_schema().unwrap();
    assert_ne!(work.id, other.id);
    assert_ne!(work.name, other.name);
    assert_eq!(sources.list_all().unwrap().len(), 3);
    assert_eq!(sources.get_by_id(id).unwrap().unwrap(), google);
    assert_eq!(
        sources
            .for_request(&google)
            .unwrap()
            .google_calendar_id()
            .as_deref(),
        Some("team")
    );
    assert_eq!(*Kind::Google.read(conn, &secret).unwrap(), "google-login");
    assert!(conn
        .prepare("SELECT 1 FROM google_account WHERE credential_ref=?1")
        .unwrap()
        .exists([secret])
        .unwrap());
    assert!(conn
        .prepare("SELECT 1 FROM countdown_cards WHERE event_id=?1")
        .unwrap()
        .exists([event.id])
        .unwrap());
    let queue = OutboundSyncService::new(conn);
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
    assert!(queue.claim_next(work.id.unwrap(), "").is_err());
    assert_eq!(
        queue
            .claim_next(id, &google.ics_url)
            .unwrap()
            .unwrap()
            .operation
            .local_event_id,
        event.id
    );
}

#[test]
fn outlook_has_no_feed_or_google_write_path() {
    let db = db();
    let conn = db.connection();
    let service = CalendarSourceService::new(conn);
    let mut source = add(conn, "a");
    let id = source.id.unwrap();
    assert_eq!(source.route().unwrap(), SyncRoute::Outlook);
    assert!(!source.enabled && source.ics_url.is_empty());
    assert!(service.create(source.clone()).is_err());
    assert!(service.for_request(&source).is_err());
    assert!(service.set_sync_capability(id, "read_write").is_err());
    assert!(service.set_api_sync_token(id, Some("wrong")).is_err());
    assert!(service.delete(id).is_err());
    let engine = CalendarSyncEngine::new(conn).unwrap();
    assert!(engine.sync_source(id).is_err());
    assert!(engine
        .preview_source_from_ics(id, "BEGIN:VCALENDAR\nEND:VCALENDAR")
        .is_err());
    assert!(engine
        .sync_source_from_google_payload(
            id,
            crate::services::calendar_sync::google_api::GoogleEventsSyncPayload {
                items: vec![],
                next_sync_token: None
            }
        )
        .is_err());
    assert!(OutboundSyncService::new(conn)
        .enqueue_delete_for_identity(id, "same", None)
        .is_err());
    assert!(conn
        .execute(
            "UPDATE calendar_sources SET sync_capability='read_write' WHERE id=?1",
            [id]
        )
        .is_err());
    source.sync_capability = "read_write".into();
    assert!(service.update(&source).is_err());
    source.source_type = "google_ics".into();
    source.ics_url = "https://calendar.google.com/calendar/ical/work/public/basic.ics".into();
    assert!(service.update(&source).is_err());
    source.source_type = MICROSOFT_GRAPH_SOURCE_TYPE.into();
    source.sync_capability = "read_only".into();
    assert!(source.validate().is_err());
}

#[test]
fn changed_identity_or_locked_store_preserves_original_connection() {
    let db = db();
    let conn = db.connection();
    let service = Outlook::new(conn);
    let source = active(conn, "a");
    let id = source.id.unwrap();
    let old = service.account(id).unwrap();
    let reg = registration();
    let save = |new| service.save(&reg, &new, "different", Some(&old));
    assert!(save(identity("other")).is_err());
    assert!(save(Identity {
        calendar: "another".into(),
        ..identity("a")
    })
    .is_err());
    assert!(service.save(&reg, &identity("a"), "other", None).is_err());
    assert!(download(conn, &source, "other", json!({"value":[]})).is_err());
    LOCKED.set(true);
    assert!(save(identity("a")).is_err());
    assert!(service.disconnect(id).is_err());
    assert!(service.status(id).unwrap().connected);
    LOCKED.set(false);
    assert!(old == service.account(id).unwrap());
    let handle = old.handle.as_deref().unwrap();
    assert_eq!(*Kind::Microsoft.read(conn, handle).unwrap(), SECRET);
    let new = save(Identity {
        address: "renamed@example.com".into(),
        ..identity("a")
    })
    .unwrap();
    assert_eq!(new.id, source.id);
    assert!(!new.enabled);
    assert_eq!(service.status(id).unwrap().address, "renamed@example.com");
    assert!(Kind::Microsoft.read(conn, handle).is_err());
    assert!(
        save(identity("a")).is_err(),
        "stale reconnect replaced newer credentials"
    );
}

#[test]
fn refresh_rotation_survives_restart_and_backup_contains_no_token() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("work.db");
    let open = || Database::new(path.to_str().unwrap()).unwrap();
    let source = {
        let db = open();
        db.initialize_schema().unwrap();
        let source = add(db.connection(), "a");
        let before = Outlook::new(db.connection())
            .account(source.id.unwrap())
            .unwrap();
        download(db.connection(), &source, "a", json!({"value":[]})).unwrap();
        let after = Outlook::new(db.connection())
            .account(source.id.unwrap())
            .unwrap();
        assert!(
            before == after,
            "rotating the refresh token invalidated prior backups"
        );
        source
    };
    let db = open();
    db.initialize_schema().unwrap();
    let service = Outlook::new(db.connection());
    let id = source.id.unwrap();
    let handle = service.account(id).unwrap().handle.unwrap();
    assert!(Kind::Microsoft.recognises(&handle));
    assert_eq!(
        *Kind::Microsoft.read(db.connection(), &handle).unwrap(),
        "rotated-token"
    );
    let backup = crate::services::backup::BackupService::create_backup(
        &path,
        Some(&dir.path().join("backup")),
    )
    .unwrap();
    let bytes = std::fs::read(&backup).unwrap();
    for token in [SECRET, "rotated-token", "volatile"] {
        assert!(!bytes.windows(token.len()).any(|b| b == token.as_bytes()));
    }
    let other = Database::new(backup.to_str().unwrap()).unwrap();
    assert!(Kind::Microsoft.read(other.connection(), &handle).is_err());
    service.disconnect(id).unwrap();
    assert!(!service.status(id).unwrap().connected);
    assert!(CalendarSourceService::new(db.connection())
        .set_enabled(id, true)
        .is_err());
    assert!(Kind::Microsoft.read(db.connection(), &handle).is_err());
}
