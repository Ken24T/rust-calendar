use super::*;
use crate::ui_egui::views::{clear_read_only_ids, load_read_only_synced_event_ids};
use std::sync::{Arc, Mutex};

fn seeded(path: &str) -> Database {
    let db = Database::new(path).unwrap();
    db.initialize_schema().unwrap();
    db.connection()
        .execute_batch(
            "INSERT INTO calendar_sources(id,name,ics_url) VALUES
                (1,'First','https://example.invalid/first'),
                (2,'Second','https://example.invalid/second');
             WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<128)
             INSERT INTO events(id,title,start_datetime,end_datetime,created_at,updated_at)
             SELECT i,printf('Sample %03d',i),
                '2026-03-10T09:00:00+00:00','2026-03-10T10:00:00+00:00',
                '2026-03-01T09:00:00+00:00','2026-03-01T09:00:00+00:00' FROM seq;
             INSERT INTO event_sync_map(source_id,external_uid,local_event_id)
                SELECT 1,'sample-'||id,id FROM events;
             INSERT INTO event_sync_map(source_id,external_uid,local_event_id)
                VALUES(2,'newest',1);",
        )
        .unwrap();
    db
}

fn search() -> SearchDialogState {
    SearchDialogState {
        query: "Sample".to_owned(),
        ..Default::default()
    }
}

#[test]
fn first_frame_batches_names_and_unchanged_frames_only_check_for_changes() {
    let mut db = seeded(":memory:");
    let trace = Arc::new(Mutex::new(Vec::new()));
    let output = trace.clone();
    db.trace_statements(move |sql| output.lock().unwrap().push(sql.to_owned()));
    let mut state = search();
    state.refresh(&db).unwrap();
    assert_eq!(state.results.len(), 128);
    assert_eq!(state.cache.read_only.len(), 128);
    assert_eq!(state.cache.names.len(), 128);
    assert_eq!(state.cache.names[&1], "Second");
    assert_eq!(state.cache.names[&2], "First");
    {
        let mut log = trace.lock().unwrap();
        assert_eq!(
            log.iter().filter(|sql| sql.starts_with("SELECT")).count(),
            3,
            "{log:?}"
        );
        log.clear();
    }
    state.refresh(&db).unwrap();
    assert_eq!(*trace.lock().unwrap(), ["PRAGMA main.data_version"]);

    state.selected_event = Some(1);
    state.query = "Sample 003".into();
    state.refresh(&db).unwrap();
    assert_eq!(state.results.len(), 1);
    assert_eq!(state.cache.names.len(), 1);
    assert_eq!(state.selected_event, None);
    state.query.clear();
    state.refresh(&db).unwrap();
    assert_eq!(state.results.capacity(), 0);
    assert_eq!(state.cache.names.capacity(), 0);
    assert_eq!(state.cache.read_only.capacity(), 0);
}

#[test]
fn local_edits_and_commits_from_a_worker_refresh_both_displays() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("sample.db");
    let path = file.to_str().unwrap();
    let db = seeded(path);
    let worker = Database::new(path).unwrap();
    let ctx = egui::Context::default();
    let mut state = search();
    let ids = || load_read_only_synced_event_ids(&ctx, &db, None);
    state.refresh(&db).unwrap();
    let original = ids();
    assert!(Arc::ptr_eq(&original, &ids()));
    db.connection()
        .execute_batch(
            "UPDATE calendar_sources SET name='Renamed' WHERE id=2;
         UPDATE calendar_sources SET sync_capability='read_write' WHERE id=1;",
        )
        .unwrap();
    state.refresh(&db).unwrap();
    assert_eq!(state.cache.names[&1], "Renamed");
    assert_eq!(state.cache.read_only.len(), 1);
    assert_eq!(ids().len(), 1);
    state.selected_event = Some(1);
    worker
        .connection()
        .execute_batch("DELETE FROM events WHERE id=1")
        .unwrap();
    state.refresh(&db).unwrap();
    assert_eq!(state.results.len(), 127);
    assert_eq!(state.selected_event, None);
    assert!(state.cache.names.is_empty());
    assert!(ids().is_empty());
}

#[test]
fn rollback_filter_switch_and_restore_cannot_reuse_stale_permissions() {
    let db = seeded(":memory:");
    let ctx = egui::Context::default();
    let ids = |filter| load_read_only_synced_event_ids(&ctx, &db, filter);
    assert_eq!(ids(Some(1)).len(), 128);
    let second = ids(Some(2));
    assert_eq!(second.len(), 1);
    assert!(second.contains(&1));
    clear_read_only_ids(&ctx);
    assert!(!Arc::ptr_eq(&second, &ids(Some(2))));

    let mut state = search();
    state.refresh(&db).unwrap();
    let tx = db.connection().unchecked_transaction().unwrap();
    tx.execute_batch("DELETE FROM event_sync_map").unwrap();
    assert!(ids(Some(2)).is_empty());
    state.refresh(&db).unwrap();
    assert!(state.cache.read_only.is_empty());
    tx.rollback().unwrap();
    assert_eq!(*ids(Some(2)), *second);
    state.refresh(&db).unwrap();
    assert_eq!(state.cache.read_only.len(), 128);
}

#[test]
fn independent_connections_with_equal_counters_have_distinct_results() {
    let db = seeded(":memory:");
    let other = seeded(":memory:");
    for (store, id) in [(&db, 1), (&other, 2)] {
        store
            .connection()
            .execute("DELETE FROM events WHERE id=?1", [id])
            .unwrap();
    }
    let ctx = egui::Context::default();
    let mut state = search();
    for (store, removed) in [(&db, 1), (&other, 2)] {
        state.refresh(store).unwrap();
        assert!(!state.cache.names.contains_key(&removed));
        assert!(!load_read_only_synced_event_ids(&ctx, store, None).contains(&removed));
    }
}

#[test]
fn skipping_measured_rows_preserves_variable_heights_and_widget_ids() {
    let ctx = egui::Context::default();
    let mut sizes = results::RowSizes::default();
    let mut layout = |width: f32, skip: bool| {
        let mut skipped = 0;
        let mut positions = Vec::new();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 500.),
            )),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_clip_rect(egui::Rect::from_min_max(
                    egui::pos2(0., 230.),
                    egui::pos2(width, 350.),
                ));
                sizes.prepare(ui, 18);
                for index in 0..18 {
                    positions.push((ui.next_widget_position(), ui.next_auto_id()));
                    if skip && sizes.reserve_offscreen(ui, index) {
                        skipped += 1;
                        continue;
                    }
                    let response = egui::Frame::none()
                        .inner_margin(Margin::same(8.))
                        .show(ui, |ui| {
                            ui.label("Wrapped calendar event ".repeat(1 + index % 4));
                            if index % 2 == 0 {
                                ui.label("Location");
                            }
                        })
                        .response;
                    sizes.record(index, response.rect.size());
                    ui.add_space(4.);
                }
                positions.push((ui.next_widget_position(), ui.next_auto_id()));
            });
        });
        (positions, skipped)
    };
    let (full, _) = layout(240., false);
    let (partial, skipped) = layout(240., true);
    assert!((1..18).contains(&skipped));
    assert_eq!(partial, full);
    assert_eq!(layout(400., true).1, 0, "resize must remeasure rows");
}

#[test]
fn summaries_match_full_search_including_hidden_text_and_all_day_dates() {
    use crate::services::event::EventService;
    let db = seeded(":memory:");
    db.connection()
        .execute_batch(
            "UPDATE events SET description=printf('%.*c',8192,'a')||' Needle',
            color='#ffeecc',location='Room',start_datetime='2026-03-09T10:00:00+04:00' WHERE id=7;
         UPDATE events SET category='Needle',is_all_day=1,
            start_datetime='2026-03-10T00:00:00+13:00',
            end_datetime='2026-03-11T00:00:00+13:00' WHERE id=2;
         UPDATE events SET location='Needle' WHERE id=3;",
        )
        .unwrap();
    let service = EventService::new(db.connection());
    let full = service.search("needle").unwrap();
    assert_eq!(full.len(), 3);
    let mut state = search();
    state.query = "needle".to_owned();
    state.refresh(&db).unwrap();
    assert_eq!(state.results.len(), full.len());
    for (row, event) in state.results.iter().zip(full) {
        assert_eq!(Some(row.id), event.id);
        assert_eq!(row.title, event.title);
        assert_eq!(row.location, event.location);
        assert_eq!(row.color, event.color);
        assert_eq!(row.start, event.start);
        assert_eq!(row.all_day, event.all_day);
    }
}
