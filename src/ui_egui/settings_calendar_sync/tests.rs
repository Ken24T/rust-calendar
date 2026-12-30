use super::*;
use std::sync::mpsc;

#[test]
fn only_applied_event_changes_request_a_card_refresh() {
    let ctx = egui::Context::default();
    let mut state = CalendarSyncState::default();
    for (job, updated, deleted, refresh) in [
        (SyncJobKind::Preview, 2, 1, false),
        (SyncJobKind::Apply, 0, 0, false),
        (SyncJobKind::Apply, 1, 0, true),
        (SyncJobKind::Apply, 0, 1, true),
    ] {
        let (tx, rx) = mpsc::channel();
        state.source_sync_result_rx = Some(rx);
        tx.send(Ok((
            "Fixture".into(),
            job,
            SyncRunResult {
                updated,
                deleted,
                ..Default::default()
            },
        )))
        .unwrap();
        assert_eq!(poll_sync_result(&ctx, &mut state), refresh);
        assert!(!state.has_active_worker());
        assert!(!poll_sync_result(&ctx, &mut state));
    }
}

#[test]
fn a_failed_manual_sync_refreshes_cards_if_it_could_have_sent_outlook_edits() {
    let ctx = egui::Context::default();
    for writable in [false, true] {
        let (tx, rx) = mpsc::channel();
        let mut state = CalendarSyncState {
            source_sync_may_send_edits: writable,
            source_sync_result_rx: Some(rx),
            ..Default::default()
        };
        tx.send(Err("Incomplete download".into())).unwrap();
        assert_eq!(poll_sync_result(&ctx, &mut state), writable);
        assert!(state.source_error_message.is_some());
        assert!(!poll_sync_result(&ctx, &mut state));
    }
}

fn database() -> Database {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    db
}

fn add_source(db: &Database, name: &str) -> CalendarSource {
    CalendarSourceService::new(db.connection())
        .create(CalendarSource {
            name: name.into(),
            ics_url: format!("https://calendar.google.com/calendar/ical/{name}/public/basic.ics"),
            ..Default::default()
        })
        .unwrap()
}

fn record_run(db: &Database, source_id: i64, duration: i64) {
    db.connection()
        .execute(
            "INSERT INTO calendar_sync_runs
             (source_id, started_at, finished_at, status, duration_ms)
             VALUES (?1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, 'success', ?2)",
            [source_id, duration],
        )
        .unwrap();
}

fn frame(
    ctx: &egui::Context,
    db: &Database,
    state: &mut CalendarSyncState,
    events: Vec<egui::Event>,
) -> egui::FullOutput {
    ctx.run(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                render_calendar_sync_section(ui, &mut Settings::default(), db, state);
            });
        },
    )
}

fn open_history(ctx: &egui::Context, db: &Database, state: &mut CalendarSyncState) {
    ctx.style_mut(|style| style.animation_time = 0.0);
    let pos = frame(ctx, db, state, vec![])
        .shapes
        .into_iter()
        .find_map(|shape| match shape.shape {
            egui::Shape::Text(text) if text.galley.text() == "Sync history" => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    for pressed in [true, false] {
        frame(
            ctx,
            db,
            state,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
}

fn render(ctx: &egui::Context, db: &Database, state: &mut CalendarSyncState) -> Vec<String> {
    frame(ctx, db, state, vec![])
        .shapes
        .into_iter()
        .filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn summary_keeps_the_last_success_visible_after_a_failed_download() {
    let db = database();
    let id = add_source(&db, "Family").id.unwrap();
    let service = CalendarSourceService::new(db.connection());
    service
        .update_sync_status(id, Some("success"), None)
        .unwrap();
    record_run(&db, id, 1500);
    let ctx = egui::Context::default();
    let mut state = CalendarSyncState::default();
    let labels = render(&ctx, &db, &mut state);
    assert!(labels.iter().any(|s| s == "Sync history"));
    assert!(!labels.iter().any(|s| matches!(
        s.as_str(),
        "Desktop client ID" | "Calendar name" | "Private link (ICS)"
    ) || s.ends_with("1.5 s")));
    let time = labels
        .iter()
        .find_map(|s| s.strip_prefix("Last synced "))
        .unwrap();

    for (status, visible) in [("failed", "Sync failed"), ("backoff", "Waiting to retry")] {
        service
            .update_sync_status(
                id,
                Some(status),
                Some("Failed to fetch ICS from private-url after 3 attempts"),
            )
            .unwrap();
        let labels = render(&ctx, &db, &mut state);
        assert!(labels.iter().any(|s| s == visible));
        assert!(labels
            .iter()
            .any(|s| s.starts_with("Could not download this calendar.")));
        assert!(labels.contains(&format!("Last successful sync {time}")));
        assert!(!labels.iter().any(|s| s.contains("private-url")));
    }
}

#[test]
fn one_history_query_per_source_per_frame() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let ctx = egui::Context::default();
    let mut db = database();
    let first = add_source(&db, "Alpha").id.unwrap();
    let second = add_source(&db, "Beta").id.unwrap();
    let sources = CalendarSourceService::new(db.connection());
    sources
        .set_sync_capability(second, SYNC_CAPABILITY_READ_WRITE)
        .unwrap();
    record_run(&db, first, 5);
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = reads.clone();
    db.trace_statements(move |sql| {
        let sql = sql.trim_start().to_ascii_lowercase();
        if sql.starts_with("select") && sql.contains("calendar_sync_runs") {
            counter.fetch_add(1, Ordering::Relaxed);
        }
    });

    let mut state = CalendarSyncState::new();
    let labels = render(&ctx, &db, &mut state);
    assert_eq!(
        labels
            .iter()
            .filter(|s| s.starts_with("Last synced "))
            .count(),
        1
    );
    assert_eq!(reads.swap(0, Ordering::Relaxed), 2);

    record_run(&db, second, 9);
    let labels = render(&ctx, &db, &mut state);
    assert_eq!(
        labels
            .iter()
            .filter(|s| s.starts_with("Last synced "))
            .count(),
        2
    );
    assert_eq!(reads.swap(0, Ordering::Relaxed), 2);

    CalendarSourceService::new(db.connection())
        .delete(first)
        .unwrap();
    let labels = render(&ctx, &db, &mut state);
    assert!(!labels.iter().any(|s| s == "Alpha"));
    assert_eq!(
        labels
            .iter()
            .filter(|s| s.starts_with("Last synced "))
            .count(),
        1
    );
    assert_eq!(reads.load(Ordering::Relaxed), 1);
}

#[test]
fn worker_commit_refreshes_the_three_newest_runs_and_the_summary_together() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("worker.db");
    let db = Database::new(path.to_str().unwrap()).unwrap();
    db.initialize_schema().unwrap();
    let id = add_source(&db, "Fixture").id.unwrap();
    let ctx = egui::Context::default();
    let (tx, rx) = mpsc::channel();
    let mut state = CalendarSyncState::new();
    for duration in [71, 52, 93] {
        record_run(&db, id, duration);
    }
    open_history(&ctx, &db, &mut state);
    state.source_sync_in_progress_id = Some(id);
    state.source_sync_result_rx = Some(rx);
    let before = render(&ctx, &db, &mut state);
    assert!(before.iter().any(|s| s.ends_with("93 ms")));

    // The worker uses a second connection. Its commit can change history
    // without changing any events linked to a countdown.
    let worker = Database::new(db.path()).unwrap();
    let run = SyncRunDiagnostics {
        source_id: id,
        started_at: "2026-12-29T10:00:00Z".into(),
        finished_at: "2026-12-29T10:00:00.017Z".into(),
        duration_ms: 17,
        status: "success".into(),
        created_count: 1,
        updated_count: 0,
        deleted_count: 0,
        unchanged_count: 4,
        skipped_count: 2,
        error_count: 0,
        error_message: None,
    };
    CalendarSourceService::new(worker.connection())
        .update_sync_status_with_diagnostics(id, Some("success"), None, Some(&run))
        .unwrap();
    tx.send(Ok((
        "Fixture".into(),
        SyncJobKind::Apply,
        SyncRunResult {
            source_id: id,
            created: 1,
            unchanged: 4,
            skipped_filtered: 2,
            duration_ms: 17,
            ..Default::default()
        },
    )))
    .unwrap();
    assert!(!poll_sync_result(&ctx, &mut state));
    assert!(!state.has_active_worker());

    let after = render(&ctx, &db, &mut state);
    let history: Vec<_> = after
        .iter()
        .filter(|s| s.starts_with("Synced  ·"))
        .collect();
    assert_eq!(history.len(), 3);
    assert!(history[0].ends_with("17 ms"));
    assert!(history[1].ends_with("93 ms"));
    assert!(history[2].ends_with("52 ms"));
    assert!(after
        .iter()
        .any(|s| s == "1 added  ·  4 unchanged  ·  2 skipped"));
    assert!(after.iter().any(|s| s.starts_with("Last synced ")));
}

#[test]
fn replacing_the_calendar_on_an_existing_source_clears_history_and_summary() {
    let db = database();
    let ctx = egui::Context::default();
    let mut state = CalendarSyncState::new();
    let mut source = add_source(&db, "Original");
    record_run(&db, source.id.unwrap(), 77);
    let before = render(&ctx, &db, &mut state);
    assert!(before.iter().any(|s| s == "Sync history"));

    source.ics_url = source.ics_url.replace("Original", "Replacement");
    CalendarSourceService::new(db.connection())
        .update(&source)
        .unwrap();
    let after = render(&ctx, &db, &mut state);
    assert!(after.iter().any(|s| s == "Read only"));
    assert!(!after.iter().any(|s| s == "Sync history"
        || s.starts_with("Last synced ")
        || s.starts_with("Synced  ·")));
}

#[test]
fn a_history_error_does_not_hide_other_diagnostics_or_show_a_partial_summary() {
    let db = database();
    let id = add_source(&db, "Fixture").id.unwrap();
    record_run(&db, id, 8);
    // A malformed older row breaks the list even though the newest row is readable.
    db.connection()
        .execute("UPDATE calendar_sync_runs SET duration_ms='invalid'", [])
        .unwrap();
    record_run(&db, id, 7);
    CalendarSourceService::new(db.connection())
        .update_sync_status(id, Some("failed"), Some("Offline"))
        .unwrap();
    let labels = render(
        &egui::Context::default(),
        &db,
        &mut CalendarSyncState::new(),
    );
    assert!(labels
        .iter()
        .any(|s| s.starts_with("Could not load sync history.")));
    assert!(labels.iter().any(|s| s == "Offline"));
    assert!(!labels.iter().any(|s| s.starts_with("Synced  ·")));
}
