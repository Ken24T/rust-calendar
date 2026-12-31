use super::*;
use crate::models::calendar_source::{CalendarSource, SYNC_CAPABILITY_READ_WRITE};
use crate::services::calendar_sync::CalendarSourceService;
use crate::services::outbound_sync::OutboundSyncService;
use std::time::{Duration as Wait, Instant};

fn subscription(enabled: bool) -> (Editor, i64) {
    // 1420 x 760 client area at 125% scale.
    let mut editor = Editor::new(vec2(1136., 608.));
    editor.ctx.set_pixels_per_point(1.25);
    let conn = editor.app.context.database().connection();
    let service = CalendarSourceService::new(conn);
    let source = service
        .create(CalendarSource {
            name: "Disposable".into(),
            ics_url: "https://calendar.google.com/calendar/ical/test/public/basic.ics".into(),
            enabled: true,
            sync_capability: SYNC_CAPABILITY_READ_WRITE.into(),
            ..Default::default()
        })
        .unwrap();
    let id = source.id.unwrap();
    conn.execute(
        "INSERT INTO event_sync_map (source_id, external_uid, local_event_id)
         VALUES (?1, 'fixture', ?2)",
        [id, editor.event.id.unwrap()],
    )
    .unwrap();
    editor.event.title = "Local edit".into();
    EventService::new(conn).update_local(&editor.event).unwrap();
    if !enabled {
        service.set_enabled(id, false).unwrap();
    }
    (editor, id)
}

fn manual_worker_active(editor: &Editor) -> bool {
    editor
        .app
        .state
        .settings_dialog_state
        .sync
        .has_active_worker()
}

fn show_sources(editor: &mut Editor) {
    editor.app.show_settings_dialog = true;
    for _ in 0..3 {
        editor.frame(vec![]);
    }
    editor.frame(vec![
        Input::PointerMoved((editor.size * 0.5).to_pos2()),
        Input::MouseWheel {
            unit: egui::MouseWheelUnit::Page,
            delta: vec2(0., -6.),
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert_eq!(editor.ctx.pixels_per_point(), 1.25);
}

fn open_subscription(editor: &mut Editor) {
    show_sources(editor);
    let header = editor
        .frame(vec![])
        .shapes
        .into_iter()
        .find_map(|shape| {
            let egui::Shape::Text(text) = shape.shape else {
                return None;
            };
            let label = text.galley.text();
            label
                .starts_with("Disposable  ·  ")
                .then(|| label.to_owned())
        })
        .expect("saved calendar");
    click(editor, &header);
    settle_scroll(editor);
}

// An expanding section can move its controls for several frames.
fn settle_scroll(editor: &mut Editor) {
    for _ in 0..20 {
        editor.frame(vec![]);
    }
}

// Separate movement from the press across large jumps in a scroll area.
fn click(editor: &mut Editor, label: &str) {
    let pos = editor.button(label);
    editor.frame(vec![Input::PointerMoved(pos)]);
    editor.click_at(pos);
}

#[test]
fn add_calendar_discards_cancelled_input_and_starts_read_only() {
    let mut editor = Editor::new(vec2(1136., 608.));
    editor.ctx.set_pixels_per_point(1.25);
    let service = CalendarSourceService::new(editor.app.context.database().connection());
    show_sources(&mut editor);

    let link = "https://calendar.google.com/calendar/ical/example/public/basic.ics";
    for submit in [false, true] {
        click(&mut editor, "Add Google calendar");
        settle_scroll(&mut editor);
        if !submit {
            click(&mut editor, "Add calendar");
            editor.button("Enter a calendar name.");
            assert!(service.list_all().unwrap().is_empty());
        }
        // Hints are only visible when their fields are empty.
        click(&mut editor, "e.g. Work");
        editor.frame(vec![Input::Paste("Work".into())]);
        click(&mut editor, "Paste the calendar’s iCal address");
        editor.frame(vec![Input::Paste(link.into())]);
        if submit {
            click(&mut editor, "Add calendar");
        } else {
            click(&mut editor, "Cancel");
            assert!(service.list_all().unwrap().is_empty());
        }
    }
    let sources = service.list_all().unwrap();
    assert_eq!(sources.len(), 1);
    let created = &sources[0];
    assert_eq!(created.name, "Work");
    assert_eq!(created.ics_url, link);
    assert!(created.enabled);
    assert_eq!(
        created.sync_capability,
        crate::models::calendar_source::SYNC_CAPABILITY_READ_ONLY
    );
    assert_eq!(created.poll_interval_minutes, 15);
    assert_eq!(
        (created.sync_past_days, created.sync_future_days),
        (90, 365)
    );
    assert!(editor.app.state.settings_dialog_state.sync.sources_changed);
}

#[test]
fn paused_subscription_keeps_edits_until_removal_is_confirmed() {
    let (mut editor, id) = subscription(false);
    let conn = editor.app.context.database().connection();
    let sources = CalendarSourceService::new(conn);
    let queue = OutboundSyncService::new(conn);
    let pending = || queue.queue_stats_for_source(id).unwrap().pending;
    open_subscription(&mut editor);
    click(&mut editor, "Preview Sync");
    click(&mut editor, "Sync Now");
    assert!(!manual_worker_active(&editor));
    click(&mut editor, "Edit calendar");
    click(&mut editor, "Remove…");
    assert_eq!(pending(), 1);
    click(&mut editor, "Cancel");
    assert!(editor.app.show_settings_dialog);
    assert_eq!(pending(), 1);
    click(&mut editor, "Remove…");
    editor.button("Remove source");
    click(&mut editor, "✖ Cancel");
    assert!(!editor.app.show_settings_dialog);

    show_sources(&mut editor);
    click(&mut editor, "Edit calendar");
    click(&mut editor, "Remove…");
    assert!(sources.get_by_id(id).unwrap().is_some());
    assert_eq!(pending(), 1);
    click(&mut editor, "Remove source");
    assert!(sources.get_by_id(id).unwrap().is_none());
    assert_eq!(pending(), 0);
    let local = EventService::new(conn)
        .get(editor.event.id.unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(local.title, editor.event.title);
}

#[test]
fn pause_keeps_edits_and_reenabling_wakes_the_scheduler() {
    let (mut editor, id) = subscription(true);
    let conn = editor.app.context.database().connection();
    let sources = CalendarSourceService::new(conn);
    let queue = OutboundSyncService::new(conn);
    let source = || sources.get_by_id(id).unwrap().unwrap();
    open_subscription(&mut editor);
    editor.click("Edit calendar");
    editor.click("Sync this calendar");
    editor.click("Preview Sync");
    editor.click("Sync Now");
    assert!(!manual_worker_active(&editor));
    assert!(source().enabled);
    // The unsaved-changes hint increases the height of the form.
    show_sources(&mut editor);
    editor.click("Update");
    assert!(!source().enabled);
    assert!(editor.app.state.settings_dialog_state.sync.sources_changed);
    let mut changed = editor.event.clone();
    changed.title = "Edit while paused".into();
    assert!(EventService::new(conn).update_local(&changed).is_err());
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);

    editor.app.state.settings_dialog_state.sync.sources_changed = false;
    editor.app.calendar_sync_idle = true;
    show_sources(&mut editor);
    editor.click("Edit calendar");
    editor.click("Sync this calendar");
    editor.click("Update");
    assert!(source().enabled);
    editor.app.run_calendar_sync_scheduler(&editor.ctx);
    assert!(!editor.app.calendar_sync_idle);
    // The startup delay gives the new worker a deadline without contacting Google.
    let result = editor
        .app
        .calendar_sync_result_rx
        .take()
        .unwrap()
        .recv_timeout(Wait::from_secs(5))
        .unwrap()
        .unwrap();
    assert!(result.next_due_at.is_some());
    assert_eq!(result.attempted_count(), 0);
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
}

#[test]
fn a_pending_edit_blocks_read_only_but_allows_a_pause() {
    let (mut editor, id) = subscription(true);
    let conn = editor.app.context.database().connection();
    let sources = CalendarSourceService::new(conn);
    let queue = OutboundSyncService::new(conn);
    let saved = || sources.get_by_id(id).unwrap().unwrap();

    open_subscription(&mut editor);
    editor.click("Edit calendar");
    settle_scroll(&mut editor);
    click(&mut editor, "Send edits to Google");
    settle_scroll(&mut editor);
    editor.button("Choose Update to apply these changes before syncing.");
    editor.click("Update");
    assert_eq!(saved().sync_capability, SYNC_CAPABILITY_READ_WRITE);
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);

    show_sources(&mut editor);
    editor.click("Send edits to Google");
    editor.click("Sync this calendar");
    editor.click("Update");
    assert!(!saved().enabled);
    assert_eq!(saved().sync_capability, SYNC_CAPABILITY_READ_WRITE);
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
}

#[test]
fn reconnecting_a_missing_link_keeps_the_edit_and_requires_fresh_confirmation() {
    use crate::services::{calendar_sync::links::MISSING_FEED, credentials::Kind};

    const LINK: &str = "https://calendar.google.com/calendar/ical/test/private-fixture/basic.ics";
    let (mut editor, id) = subscription(false);
    let conn = editor.app.context.database().connection();
    conn.execute(
        "UPDATE calendar_sources SET ics_url=?1 WHERE id=?2",
        rusqlite::params![MISSING_FEED, id],
    )
    .unwrap();
    let sources = CalendarSourceService::new(conn);
    let queue = OutboundSyncService::new(conn);
    let saved = || sources.get_by_id(id).unwrap().unwrap();
    let enter_link = |editor: &mut Editor| {
        show_sources(editor);
        editor.click("Edit calendar");
        editor.button("Update");
        editor.click("Paste the calendar’s iCal address");
        editor.frame(vec![Input::Paste(LINK.into())]);
        editor.click("Update");
        // Keep the confirmation visible after the identity warning appears.
        show_sources(editor);
        editor.button("Reconnect same calendar");
        assert_eq!(saved().ics_url, MISSING_FEED);
        assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
    };

    open_subscription(&mut editor);
    enter_link(&mut editor);
    editor.click("✖ Cancel");
    assert!(!editor.app.show_settings_dialog);
    enter_link(&mut editor);
    editor.click("Reconnect same calendar");
    let restored = saved();
    assert!(!restored.enabled);
    assert!(Kind::Feed.recognises(&restored.ics_url));
    assert_eq!(*Kind::Feed.read(conn, &restored.ics_url).unwrap(), LINK);
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);
}

#[test]
fn scheduled_sync_cannot_overlap_a_preview_or_sign_in() {
    for action in ["Preview Sync", "Connect"] {
        let (mut editor, _) = subscription(true);
        // A missing grant blocks the preview before any provider call. An
        // invalid client ID rejects sign-in before the browser can open.
        let conn = editor.app.context.database().connection();
        conn.execute(
            "INSERT INTO google_account (id, oauth_client_id) VALUES (1, 'invalid')",
            [],
        )
        .unwrap();
        if action == "Connect" {
            show_sources(&mut editor);
            editor.click("Set up Google sign-in");
        } else {
            open_subscription(&mut editor);
        }
        editor.app.calendar_sync_in_progress = true;
        show_sources(&mut editor);
        editor.click(action);
        assert!(!manual_worker_active(&editor));

        editor.app.calendar_sync_in_progress = false;
        show_sources(&mut editor);
        editor.click(action);
        // Keep the completed or active job in the result channel until
        // the scheduler has checked for competing work.
        assert!(manual_worker_active(&editor));
        editor.app.run_calendar_sync_scheduler(&editor.ctx);
        assert!(editor.app.calendar_sync_result_rx.is_none());
        assert!(!editor.app.calendar_sync_in_progress);
        let deadline = Instant::now() + Wait::from_secs(5);
        while manual_worker_active(&editor) {
            assert!(Instant::now() < deadline);
            editor.app.poll_manual_sync(&editor.ctx);
            std::thread::sleep(Wait::from_millis(5));
        }
    }
}

#[test]
fn conflict_buttons_commit_only_the_requested_queue_change() {
    use crate::models::sync_conflict::{
        SyncConflict, SYNC_CONFLICT_REASON_LOCAL_UPDATE_PENDING, SYNC_CONFLICT_STATUS_OPEN,
    };
    use crate::services::sync_conflict::SyncConflictService;

    for (button, pending) in [("Keep Remote", 0), ("Retry Local", 1)] {
        let (mut editor, source_id) = subscription(true);
        let conn = editor.app.context.database().connection();
        let queue = OutboundSyncService::new(conn);
        let conflicts = SyncConflictService::new(conn);
        let op = queue
            .active_operation_for_identity(source_id, "fixture")
            .unwrap()
            .unwrap();
        queue
            .mark_operation_failed(op.id.unwrap(), "Conflict")
            .unwrap();
        conflicts
            .upsert_open(&SyncConflict {
                id: None,
                source_id,
                local_event_id: op.local_event_id,
                external_uid: "fixture".into(),
                outbound_operation_id: op.id,
                local_operation_type: Some(op.operation_type),
                remote_change_type: "update".into(),
                reason: SYNC_CONFLICT_REASON_LOCAL_UPDATE_PENDING.into(),
                resolution: None,
                status: SYNC_CONFLICT_STATUS_OPEN.into(),
                created_at: None,
                resolved_at: None,
                updated_at: None,
            })
            .unwrap();
        open_subscription(&mut editor);
        editor.click(button);
        assert_eq!(
            conflicts.count_open_for_source(source_id).unwrap(),
            0,
            "{button}"
        );
        assert_eq!(queue.reset_failed_for_source(source_id).unwrap(), 0);
        assert_eq!(
            queue.list_runnable_for_source(source_id, 10).unwrap().len(),
            pending,
            "{button}"
        );
        assert!(!manual_worker_active(&editor));
    }
}

#[test]
fn failed_settings_save_keeps_the_source_draft_until_cancel_even_when_history_changes() {
    let (mut editor, id) = subscription(true);
    let conn = editor.app.context.database().connection();
    let sources = CalendarSourceService::new(conn);
    open_subscription(&mut editor);
    editor.click("Edit calendar");
    editor.click("Sync this calendar");

    conn.pragma_update(None, "query_only", true).unwrap();
    editor.click("💾 Save");
    assert!(editor.app.show_settings_dialog);
    conn.pragma_update(None, "query_only", false).unwrap();
    conn.execute(
        "INSERT INTO calendar_sync_runs (source_id, started_at, finished_at, status, duration_ms)
         VALUES (?1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, 'success', 42)",
        [id],
    )
    .unwrap();
    show_sources(&mut editor);
    editor.button("Sync history");
    editor.button("Choose Update to apply these changes before syncing.");
    assert!(sources.get_by_id(id).unwrap().unwrap().enabled);
    editor.click("✖ Cancel");
    assert!(!editor.app.show_settings_dialog);

    show_sources(&mut editor);
    editor.click("Edit calendar");
    editor.click("Update");
    assert!(sources.get_by_id(id).unwrap().unwrap().enabled);
    editor.click("💾 Save");
    assert!(!editor.app.show_settings_dialog);
}

#[test]
fn bulk_retry_leaves_a_broken_mapping_for_explicit_disconnection() {
    use crate::services::calendar_sync::mapping::EventSyncMapService;

    let (mut editor, id) = subscription(true);
    let conn = editor.app.context.database().connection();
    let queue = OutboundSyncService::new(conn);
    let mappings = EventSyncMapService::new(conn);
    let op = queue
        .active_operation_for_identity(id, "fixture")
        .unwrap()
        .unwrap()
        .id
        .unwrap();
    queue
        .mark_operation_failed(op, "Temporary failure")
        .unwrap();
    open_subscription(&mut editor);
    editor.click("Retry Failed Pushes");
    assert_eq!(queue.queue_stats_for_source(id).unwrap().pending, 1);

    queue
        .mark_operation_failed(op, "missing remote_event_id")
        .unwrap();
    show_sources(&mut editor);
    editor.click("Retry Failed Pushes");
    assert_eq!(queue.queue_stats_for_source(id).unwrap().failed, 1);
    assert!(mappings
        .get_by_source_and_uid(id, "fixture")
        .unwrap()
        .is_some());
    editor.click("Disconnect Broken Mapping");
    assert!(mappings
        .get_by_source_and_uid(id, "fixture")
        .unwrap()
        .is_none());
    assert_eq!(queue.queue_stats_for_source(id).unwrap().completed, 1);
    assert!(EventService::new(conn)
        .get(editor.event.id.unwrap())
        .unwrap()
        .is_some());
}

#[test]
fn outlook_settings_preview_pause_and_disconnect_leave_google_edits_alone() {
    let (mut editor, google) = subscription(true);
    let conn = editor.app.context.database().connection();
    let sources = CalendarSourceService::new(conn);
    // A syntactically valid reference without an entry prevents any live
    // request, even when the preview worker opens its own database connection.
    conn.execute_batch(
        "INSERT INTO calendar_sources (name,source_type,ics_url,enabled)
        VALUES ('Work','microsoft_graph','',0);
        INSERT INTO microsoft_accounts
        (source_id, tenant_id, client_id, subject, calendar_id, address, credential_ref)
        VALUES (last_insert_rowid(), 't','c','subject','primary','work@example.com',
        'microsoft:abcdefghijklmnopqrstuv');",
    )
    .unwrap();
    let outlook = conn.last_insert_rowid();
    let source = || sources.get_by_id(outlook).unwrap().unwrap();
    let finish_worker = |editor: &mut Editor| {
        let deadline = Instant::now() + Wait::from_secs(5);
        while manual_worker_active(editor) {
            assert!(Instant::now() < deadline);
            editor.app.poll_manual_sync(&editor.ctx);
            std::thread::sleep(Wait::from_millis(5));
        }
    };
    show_sources(&mut editor);
    editor.click("Preview next 7 days");
    assert!(manual_worker_active(&editor));
    editor.app.run_calendar_sync_scheduler(&editor.ctx);
    assert!(editor.app.calendar_sync_result_rx.is_none());
    finish_worker(&mut editor);
    assert!(!source().enabled);
    show_sources(&mut editor);
    editor.click("Enabled");
    show_sources(&mut editor);
    editor.click("Update");
    assert!(source().is_outlook() && source().enabled);
    assert_eq!(source().sync_capability, "read_only");
    show_sources(&mut editor);
    editor.click("Allow Outlook edits…");
    assert!(!source().outlook_edits());
    editor.click("Keep read-only");
    assert!(!source().outlook_edits());
    editor.click("Allow Outlook edits…");
    editor.click("Enable Outlook editing");
    assert!(source().outlook_edits());
    show_sources(&mut editor);
    editor.click("Disconnect…");
    editor.click("Disconnect Outlook");
    assert!(manual_worker_active(&editor));
    finish_worker(&mut editor);
    assert!(!source().enabled);
    assert!(!source().outlook_edits());
    assert!(
        !crate::services::calendar_sync::microsoft::Outlook::new(conn)
            .status(outlook)
            .unwrap()
            .connected
    );
    assert!(sources.get_by_id(google).unwrap().unwrap().enabled);
    assert_eq!(
        OutboundSyncService::new(conn)
            .queue_stats_for_source(google)
            .unwrap()
            .pending,
        1
    );
}
