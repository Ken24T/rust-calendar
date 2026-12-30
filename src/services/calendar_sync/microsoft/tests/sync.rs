use super::*;
use crate::models::event::Event;

fn one(conn: &Connection, source: &CalendarSource, sub: &str, title: &str) -> Download {
    download(
        conn,
        source,
        sub,
        json!({"value":[appointment("same",title)]}),
    )
    .unwrap()
}

#[test]
fn mixed_accounts_do_not_merge_or_edit_the_same_occurrence() {
    let db = db();
    let conn = db.connection();
    let work = active(conn, "a");
    let second = active(conn, "b");
    let id = work.id.unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let store = EventService::new(conn);
    let maps = EventSyncMapService::new(conn);
    let google = CalendarSourceService::new(conn)
        .create(CalendarSource {
            name: "Google".into(),
            ics_url: "https://calendar.google.com/calendar/ical/g/public/basic.ics".into(),
            ..Default::default()
        })
        .unwrap();
    let local = store
        .create_local(Event::new("Same", window().from, window().to).unwrap())
        .unwrap();
    let google_event = store
        .create(Event::new("Same", window().from, window().to).unwrap())
        .unwrap();
    conn.execute(
        "INSERT INTO event_sync_map(source_id,external_uid,local_event_id) VALUES(?1,'same',?2)",
        params![google.id, google_event.id],
    )
    .unwrap();
    let preview = engine
        .reconcile_outlook(&work, one(conn, &work, "a", "Same"), false)
        .unwrap();
    assert_eq!(preview.created, 1);
    assert_eq!(store.list_all().unwrap().len(), 2);
    assert!(maps.list_by_source_id(id).unwrap().is_empty());

    for (source, sub) in [(&work, "a"), (&second, "b")] {
        let first = engine
            .reconcile_outlook(source, one(conn, source, sub, "Same"), true)
            .unwrap();
        assert_eq!(first.created, 1);
        let again = engine
            .reconcile_outlook(source, one(conn, source, sub, "Same"), true)
            .unwrap();
        assert_eq!((again.created, again.updated, again.unchanged), (0, 0, 1));
    }
    assert_eq!(store.list_all().unwrap().len(), 4);
    let mapped = |id| {
        maps.get_by_source_and_uid(id, "same")
            .unwrap()
            .unwrap()
            .local_event_id
    };
    let event_id = mapped(id);
    assert_ne!(event_id, mapped(second.id.unwrap()));
    let saved = store.get(event_id).unwrap().unwrap();
    assert!(store.update_local(&saved).is_err());
    assert!(store.delete_local(event_id).is_err());
    assert!(store.update_if_current(&saved, &saved).is_err());
    assert_eq!(
        OutboundSyncService::new(conn)
            .queue_stats_for_source(id)
            .unwrap()
            .pending,
        0
    );
    conn.execute(
        "INSERT INTO countdown_cards(event_id,event_title,start_at) VALUES(?1,'Same',?2)",
        params![event_id, saved.start.to_rfc3339()],
    )
    .unwrap();
    let mut moved = one(conn, &work, "a", "Moved");
    moved.events[0].1.start += Span::minutes(15);
    let result = engine.reconcile_outlook(&work, moved, true).unwrap();
    assert_eq!(result.updated, 1);
    assert!(result.affects_linked_events());
    assert_eq!(mapped(id), event_id);
    assert!(conn
        .prepare("SELECT 1 FROM countdown_cards WHERE event_id=?1")
        .unwrap()
        .exists([event_id])
        .unwrap());
    assert_eq!(store.get(event_id).unwrap().unwrap().title, "Moved");
    assert_eq!(
        store
            .get(mapped(second.id.unwrap()))
            .unwrap()
            .unwrap()
            .title,
        "Same"
    );
    assert_eq!(
        store.get(google_event.id.unwrap()).unwrap().unwrap().title,
        "Same"
    );
    assert_eq!(store.get(local.id.unwrap()).unwrap().unwrap().title, "Same");
    Outlook::new(conn).disconnect(id).unwrap();
    assert!(maps.is_read_only_synced_local_event(event_id).unwrap());
    assert!(store.delete_local(event_id).is_err());
}

#[test]
fn partial_page_or_stale_fetch_never_replaces_good_data() {
    let db = db();
    let conn = db.connection();
    let work = active(conn, "a");
    let id = work.id.unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    engine
        .reconcile_outlook(&work, one(conn, &work, "a", "Good"), true)
        .unwrap();
    let ms = Outlook::new(conn);
    let fetch = ms.download_with(&work,window(),&refresh,|_,url| {
        if let Some(v) = metadata(&url,"a") {return Ok(v.to_string().into_bytes());}
        if url.query()==Some("page=2") { return Err(RetryAfter(25).into()); }
        Ok(json!({"value":[appointment("new","Bad")],"@odata.nextLink":format!("https://graph.microsoft.com{PATH}?page=2")}).to_string().into_bytes())
    });
    assert!(matches!(
        fetch.err().unwrap().downcast_ref::<RetryAfter>(),
        Some(RetryAfter(25))
    ));
    let outdated = one(conn, &work, "a", "Obsolete");
    let sources = CalendarSourceService::new(conn);
    sources.set_enabled(id, false).unwrap();
    assert!(engine.reconcile_outlook(&work, outdated, true).is_err());
    sources.set_enabled(id, true).unwrap();
    let stale = one(conn, &work, "a", "Obsolete");
    ms.disconnect(id).unwrap();
    assert!(engine.reconcile_outlook(&work, stale, true).is_err());
    let events = EventService::new(conn).list_all().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].title, "Good");
    let mapping = EventSyncMapService::new(conn)
        .list_by_source_id(id)
        .unwrap();
    assert!(mapping[0].first_missing_at.is_none());
}

#[test]
fn a_removed_occurrence_must_be_in_the_covered_range_and_past_grace() {
    let db = db();
    let conn = db.connection();
    let work = active(conn, "a");
    let id = work.id.unwrap();
    let engine = CalendarSyncEngine::new(conn).unwrap();
    let mut incoming = one(conn, &work, "a", "Good");
    incoming.events[0].1.start = Local::now();
    incoming.events[0].1.end = Local::now() + Span::minutes(60);
    engine.reconcile_outlook(&work, incoming, true).unwrap();
    let missing = || {
        download(
            conn,
            &work,
            "a",
            json!({"value":[{"id":"same","type":"occurrence","isCancelled":true}]}),
        )
        .unwrap()
    };
    let map = || {
        EventSyncMapService::new(conn)
            .get_by_source_and_uid(id, "same")
            .unwrap()
    };
    let mut narrower = missing();
    narrower.window.from = Local::now() + Span::days(1);
    engine.reconcile_outlook(&work, narrower, true).unwrap();
    assert!(map().unwrap().first_missing_at.is_none());
    assert_eq!(
        engine
            .reconcile_outlook(&work, missing(), false)
            .unwrap()
            .deleted,
        1
    );
    assert!(map().unwrap().first_missing_at.is_none());
    assert_eq!(
        engine
            .reconcile_outlook(&work, missing(), true)
            .unwrap()
            .deleted,
        0
    );
    assert!(map().unwrap().first_missing_at.is_some());
    conn.execute(
        "UPDATE event_sync_map SET purge_after_at='2000-01-01T00:00:00Z' WHERE source_id=?1",
        [id],
    )
    .unwrap();
    assert_eq!(
        engine
            .reconcile_outlook(&work, missing(), true)
            .unwrap()
            .deleted,
        1
    );
    assert!(map().is_none());
}

#[test]
fn failed_final_mapping_rolls_back_earlier_rows() {
    let db = db();
    let conn = db.connection();
    let source = active(conn, "a");
    let engine = CalendarSyncEngine::new(conn).unwrap();
    conn.execute_batch(
        "CREATE TRIGGER fail_second BEFORE INSERT ON event_sync_map WHEN NEW.external_uid='two'
        BEGIN SELECT RAISE(ABORT,'fixture failure'); END;",
    )
    .unwrap();
    let payload = download(
        conn,
        &source,
        "a",
        json!({"value":[appointment("one","One"),appointment("two","Two")]}),
    )
    .unwrap();
    assert!(engine.reconcile_outlook(&source, payload, true).is_err());
    assert!(EventService::new(conn).list_all().unwrap().is_empty());
    assert!(EventSyncMapService::new(conn)
        .list_by_source_id(source.id.unwrap())
        .unwrap()
        .is_empty());
}

#[test]
fn microsoft_retry_deadline_does_not_postpone_google() {
    use crate::services::calendar_sync::{engine::SyncRunResult, scheduler::CalendarSyncScheduler};
    let db = db();
    let conn = db.connection();
    let work = active(conn, "a").id.unwrap();
    let google = CalendarSourceService::new(conn)
        .create(CalendarSource {
            name: "Personal".into(),
            ics_url: "https://calendar.google.com/calendar/ical/g/public/basic.ics".into(),
            ..Default::default()
        })
        .unwrap()
        .id
        .unwrap();
    let start = Local::now();
    let run = |id| {
        if id == work {
            Err(anyhow::Error::new(RetryAfter(90)))
        } else {
            Ok(SyncRunResult {
                source_id: id,
                ..Default::default()
            })
        }
    };
    let mut scheduler = CalendarSyncScheduler::with_startup_delay(Span::zero());
    let first = scheduler.tick_with_runner_at(conn, start, run).unwrap();
    assert_eq!(first.failed_sources[0].0, work);
    assert_eq!(first.successful[0].source_id, google);
    let second = scheduler
        .tick_with_runner_at(conn, start + Span::minutes(65), run)
        .unwrap();
    assert_eq!(second.attempted_source_ids, vec![google]);
    let third = scheduler
        .tick_with_runner_at(conn, start + Span::minutes(90), run)
        .unwrap();
    assert!(third.attempted_source_ids.contains(&work));
}
