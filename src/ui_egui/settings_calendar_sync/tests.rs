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

fn click(ctx: &egui::Context, db: &Database, state: &mut CalendarSyncState, label: &str) {
    ctx.style_mut(|style| style.animation_time = 0.0);
    let pos = frame(ctx, db, state, vec![])
        .shapes
        .into_iter()
        .find_map(|shape| match shape.shape {
            egui::Shape::Text(text) if text.galley.text().split("  ·  ").next() == Some(label) => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("Missing control {label}"));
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
    click(&ctx, &db, &mut state, "Family");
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
fn history_is_read_once_per_expanded_calendar_and_never_for_closed_rows() {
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
    let closed = render(&ctx, &db, &mut state);
    assert!(closed
        .iter()
        .any(|s| s == "Alpha  ·  Read only  ·  Every 15 min"));
    assert!(closed
        .iter()
        .any(|s| s == "Beta  ·  Read and write  ·  Every 15 min"));
    assert!(closed.iter().any(|s| s == "Add Google calendar"));
    assert!(!closed.iter().any(|s| matches!(
        s.as_str(),
        "Sync history" | "Edit calendar" | "Preview Sync" | "Sync Now"
    ) || s.starts_with("Last synced ")));
    assert_eq!(reads.load(Ordering::Relaxed), 0);

    click(&ctx, &db, &mut state, "Alpha");
    reads.store(0, Ordering::Relaxed);
    let labels = render(&ctx, &db, &mut state);
    assert_eq!(labels.iter().filter(|s| *s == "Edit calendar").count(), 1);
    assert!(labels.iter().any(|s| s.starts_with("Last synced ")));
    assert_eq!(reads.load(Ordering::Relaxed), 1);

    click(&ctx, &db, &mut state, "Beta");
    reads.store(0, Ordering::Relaxed);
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
    assert!(!labels.iter().any(|s| s.starts_with("Alpha")));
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
fn collapsing_keeps_edits_and_history_with_their_calendar_after_reordering() {
    let ctx = egui::Context::default();
    let db = database();
    let id = add_source(&db, "Family").id.unwrap();
    let mut other = add_source(&db, "Work");
    let service = CalendarSourceService::new(db.connection());
    record_run(&db, id, 37);
    record_run(&db, other.id.unwrap(), 82);

    let mut state = CalendarSyncState::new();
    for label in [
        "Family",
        "Sync history",
        "Edit calendar",
        "Sync this calendar",
        "Family",
    ] {
        click(&ctx, &db, &mut state, label);
    }
    let closed = render(&ctx, &db, &mut state);
    assert!(closed
        .iter()
        .any(|s| s.starts_with("Family") && s.ends_with("Editing")));
    assert!(!closed.iter().any(|s| s == "Update" || s.ends_with("37 ms")));
    assert!(service.get_by_id(id).unwrap().unwrap().enabled);

    click(&ctx, &db, &mut state, "Work");
    other.name = "Business".into();
    service.update(&other).unwrap();
    let reordered = render(&ctx, &db, &mut state);
    assert!(reordered.iter().any(|s| s == "Edit calendar"));
    assert!(!reordered
        .iter()
        .any(|s| s == "Update" || s.ends_with("82 ms")));

    click(&ctx, &db, &mut state, "Family");
    let open = render(&ctx, &db, &mut state);
    assert!(open.iter().any(|s| s.ends_with("37 ms")));
    assert!(open
        .iter()
        .any(|s| s == "Choose Update to apply these changes before syncing."));
    click(&ctx, &db, &mut state, "Update");
    assert!(!service.get_by_id(id).unwrap().unwrap().enabled);
    assert!(
        service
            .get_by_id(other.id.unwrap())
            .unwrap()
            .unwrap()
            .enabled
    );
    let saved = render(&ctx, &db, &mut state);
    assert!(saved.iter().any(|s| s == "Family  ·  Read only  ·  Paused"));
    assert!(saved.iter().any(|s| s.ends_with("37 ms")));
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
    click(&ctx, &db, &mut state, "Fixture");
    click(&ctx, &db, &mut state, "Sync history");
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
    click(&ctx, &db, &mut state, "Original");
    let before = render(&ctx, &db, &mut state);
    assert!(before.iter().any(|s| s == "Sync history"));

    source.ics_url = source.ics_url.replace("Original", "Replacement");
    CalendarSourceService::new(db.connection())
        .update(&source)
        .unwrap();
    let after = render(&ctx, &db, &mut state);
    assert!(after.iter().any(|s| s.contains("Read only")));
    assert!(after.iter().any(|s| s == "Edit calendar"));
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
    let ctx = egui::Context::default();
    let mut state = CalendarSyncState::new();
    let closed = render(&ctx, &db, &mut state);
    assert!(closed.iter().any(|s| s.ends_with("Sync failed")));
    assert!(!closed.iter().any(|s| s.contains("Offline")));
    click(&ctx, &db, &mut state, "Fixture");
    let labels = render(&ctx, &db, &mut state);
    assert!(labels
        .iter()
        .any(|s| s.starts_with("Could not load sync history.")));
    assert!(labels.iter().any(|s| s == "Offline"));
    assert!(!labels.iter().any(|s| s.starts_with("Synced  ·")));
}
