use super::*;
use crate::services::calendar_sync::{engine::SyncRunResult, scheduler::SchedulerTickResult};
use crate::services::database::Database;
use egui::{Context, ViewportCommand as Command, ViewportId};

fn test_app(ctx: &Context, backend: WindowBackend) -> (tempfile::TempDir, CalendarApp) {
    let dir = tempfile::tempdir().unwrap();
    let database = Database::open_calendar(&dir.path().join("calendar.db"))
        .unwrap()
        .unwrap();
    let app = CalendarApp::load_ui(ctx, Box::leak(Box::new(database)), backend).unwrap();
    (dir, app)
}

#[test]
fn wayland_never_suppresses_rendering_after_close() {
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::Wayland);
    let close = ctx.run(Default::default(), |ctx| app.minimise_or_hide(ctx));
    let commands = &close.viewport_output[&ViewportId::ROOT].commands;
    assert!(commands.contains(&Command::CancelClose));
    assert!(commands.contains(&Command::Minimized(true)));
    assert!(!commands.contains(&Command::Visible(false)));
    assert!(!app.hidden_to_tray);

    let show = ctx.run(Default::default(), |ctx| app.request_main_window(ctx));
    assert!(show.viewport_output[&ViewportId::ROOT]
        .commands
        .iter()
        .any(|cmd| matches!(cmd, Command::RequestUserAttention(_))));
}

#[test]
fn show_from_tray_reactivates_the_window_using_platform_visibility() {
    let ctx = Context::default();
    let backend = if cfg!(target_os = "windows") {
        WindowBackend::Other
    } else {
        WindowBackend::X11
    };
    let (_dir, mut app) = test_app(&ctx, backend);
    app.hidden_to_tray = true;

    let frame = ctx.run(Default::default(), |ctx| app.request_main_window(ctx));
    let commands = &frame.viewport_output[&ViewportId::ROOT].commands;
    assert!(!app.hidden_to_tray);
    assert!(commands.contains(&Command::Minimized(false)));
    assert!(commands.contains(&Command::Focus));
    // Windows moves its native window back on screen. Other targets remap it through egui.
    assert_eq!(
        commands.contains(&Command::Visible(true)),
        !cfg!(target_os = "windows")
    );
}

#[test]
fn x11_show_uses_the_last_desktop_position_and_ignores_the_remap_frame() {
    use crate::services::countdown::CountdownCardGeometry;
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::X11);
    ctx.options_mut(|o| o.zoom_factor = 1.5);
    let saved = CountdownCardGeometry {
        x: -1050.,
        y: 90.,
        width: 960.,
        height: 720.,
    };
    app.context
        .countdown_service_mut()
        .update_app_window_geometry(saved);
    app.hidden_to_tray = true;
    let mut input = egui::RawInput::default();
    let centered = egui::Rect::from_min_size(egui::pos2(200., 150.), egui::vec2(640., 480.));
    let root = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
    root.inner_rect = Some(centered);
    root.outer_rect = Some(centered);
    let frame = ctx.run(input.clone(), |ctx| {
        app.request_main_window(ctx);
        app.capture_root_geometry(ctx);
    });
    let position = Command::OuterPosition(egui::pos2(-700., 60.));
    let commands = &frame.viewport_output[&ViewportId::ROOT].commands;
    assert!(!app.hidden_to_tray);
    assert!(commands.contains(&position));
    assert!(!commands.iter().any(|c| matches!(c, Command::InnerSize(_))));
    let next = ctx.run(input, |ctx| app.capture_root_geometry(ctx));
    assert!(next.viewport_output[&ViewportId::ROOT]
        .commands
        .contains(&position));
    assert_eq!(
        app.context.countdown_service().app_window_geometry(),
        Some(saved)
    );
}

#[test]
fn x11_tray_keeps_moves_on_a_smaller_display_without_replacing_the_original_layout() {
    use crate::services::countdown::CountdownCardGeometry;
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::X11);
    let saved = CountdownCardGeometry {
        x: 82.,
        y: 23.,
        width: 1541.,
        height: 1190.,
    };
    app.context
        .countdown_service_mut()
        .update_app_window_geometry(saved);
    app.state.pending_root_geometry = Some(saved);
    let mut input = egui::RawInput::default();
    let root = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
    root.monitor_size = Some(egui::vec2(1920., 1080.));
    let moved = egui::Rect::from_min_size(egui::pos2(212., 6.), egui::vec2(1541., 1000.));
    root.inner_rect = Some(moved);
    root.outer_rect = Some(moved);
    for _ in 0..5 {
        let _ = ctx.run(input.clone(), |ctx| {
            app.apply_pending_root_geometry(ctx);
            app.capture_root_geometry(ctx);
        });
    }
    app.hidden_to_tray = true;
    let show = ctx.run(input, |ctx| app.request_main_window(ctx));
    assert!(show.viewport_output[&ViewportId::ROOT]
        .commands
        .contains(&Command::OuterPosition(moved.min)));
    assert_eq!(
        app.context.countdown_service().app_window_geometry(),
        Some(saved)
    );
}

#[test]
fn x11_show_leaves_display_recovery_and_ordinary_minimise_alone() {
    use crate::services::countdown::CountdownCardGeometry;
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::X11);
    let saved = CountdownCardGeometry {
        x: 1500.,
        y: 20.,
        width: 900.,
        height: 600.,
    };
    app.context
        .countdown_service_mut()
        .update_app_window_geometry(saved);
    for hidden in [false, true] {
        app.hidden_to_tray = hidden;
        app.state.pending_root_geometry = hidden.then_some(saved);
        let frame = ctx.run(Default::default(), |ctx| app.request_main_window(ctx));
        let commands = &frame.viewport_output[&ViewportId::ROOT].commands;
        assert!(!commands
            .iter()
            .any(|c| matches!(c, Command::OuterPosition(_))));
        assert_eq!(app.state.pending_root_geometry, hidden.then_some(saved));
    }
}

#[test]
fn minimised_startup_orders_root_commands_once_and_keeps_cards_available() {
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::Wayland);
    let layout = app.context.countdown_service_mut();
    layout.set_app_window_maximized(true);
    layout.set_app_window_minimized(true);
    app.prepare_minimization();
    let mut changes = Vec::new();
    for focused in [true, false, false, true, false] {
        let mut input = egui::RawInput::default();
        let root = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
        root.focused = Some(focused);
        // Wayland reports false even after the compositor minimises the root.
        root.minimized = Some(false);
        let frame = ctx.run(input, |ctx| {
            app.observe_minimization(ctx);
            app.capture_root_geometry(ctx);
            app.restore_minimization(ctx);
        });
        for cmd in &frame.viewport_output[&ViewportId::ROOT].commands {
            if matches!(cmd, Command::Maximized(_) | Command::Minimized(_)) {
                changes.push(cmd.clone());
            }
        }
        assert!(!app.hidden_to_tray);
    }
    assert_eq!(
        changes,
        [Command::Maximized(true), Command::Minimized(true)]
    );
    // Losing focus to a countdown after being restored is not minimisation.
    assert!(app.state.minimization == super::super::minimization::Minimization::Visible);
}

#[test]
fn explicit_activation_cancels_pending_minimisation() {
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::Wayland);
    app.context
        .countdown_service_mut()
        .set_app_window_minimized(true);
    app.prepare_minimization();
    let frame = ctx.run(Default::default(), |ctx| {
        app.request_main_window(ctx);
        app.restore_minimization(ctx);
    });
    assert!(!frame.viewport_output[&ViewportId::ROOT]
        .commands
        .contains(&Command::Minimized(true)));
}

#[test]
fn normal_close_and_explicit_exit_bypass_tray() {
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::Wayland);
    for (setting, exiting) in [(false, false), (true, true)] {
        app.settings.minimize_to_tray = setting;
        app.exit_requested = exiting;
        let mut input = egui::RawInput::default();
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .events
            .push(egui::ViewportEvent::Close);
        let output = ctx.run(input, |ctx| app.handle_close_to_tray(ctx));
        assert!(!output.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&Command::CancelClose));
        assert!(!app.hidden_to_tray);
    }
}

#[test]
fn missing_tray_leaves_the_calendar_accessible() {
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::X11);
    let close = ctx.run(Default::default(), |ctx| app.minimise_or_hide(ctx));
    let commands = &close.viewport_output[&ViewportId::ROOT].commands;
    assert!(commands.contains(&Command::CancelClose));
    assert!(!commands.contains(&Command::Visible(false)));
    assert!(!app.hidden_to_tray);
    assert!(app.toast_manager.has_toasts());
}

#[test]
fn hidden_calendar_collects_completed_sync() {
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::X11);
    app.hidden_to_tray = true;
    app.calendar_sync_in_progress = true;
    let (tx, rx) = std::sync::mpsc::channel();
    app.calendar_sync_result_rx = Some(rx);
    tx.send(Ok(SchedulerTickResult {
        attempted_source_ids: vec![1],
        successful: vec![SyncRunResult {
            source_id: 1,
            created: 2,
            ..Default::default()
        }],
        ..Default::default()
    }))
    .unwrap();

    let _ = ctx.run(Default::default(), |ctx| app.handle_update(ctx));
    assert!(app.hidden_to_tray);
    assert!(!app.calendar_sync_in_progress);
    assert!(app.calendar_sync_result_rx.is_none());
    assert!(app.calendar_sync_poll_due_at.is_some());
    assert!(!app.calendar_sync_status_is_error);
}

#[test]
fn overdue_sync_after_sleep_is_collected_and_started_once_while_hidden() {
    use chrono::{Duration, Local};
    use std::{sync::mpsc, time::Duration as Wait};

    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::X11);
    app.hidden_to_tray = true;
    let before = Local::now();
    let due = before + Duration::minutes(15);
    let resumed = before + Duration::hours(2);
    let (tx, rx) = mpsc::channel();
    app.calendar_sync_in_progress = true;
    app.calendar_sync_result_rx = Some(rx);
    tx.send(Ok(SchedulerTickResult {
        next_due_in: Some(Wait::from_secs(900)),
        next_due_at: Some(due),
        ..Default::default()
    }))
    .unwrap();

    // The worker finished before sleep but its result hasn't reached the UI.
    app.run_calendar_sync_scheduler_at(&ctx, resumed);
    assert_eq!(app.calendar_sync_poll_due_at, Some(due));
    assert_eq!(app.calendar_sync_next_due_in, Some(Wait::ZERO));
    assert!(!app.calendar_sync_in_progress);

    // Hold the worker while two redraws are processed.
    let scheduler = app.calendar_sync_scheduler.clone();
    let lock = scheduler.lock().unwrap();
    app.run_calendar_sync_scheduler_at(&ctx, resumed);
    app.run_calendar_sync_scheduler_at(&ctx, resumed);
    assert!(app.hidden_to_tray);
    assert!(app.calendar_sync_in_progress);
    assert!(app.calendar_sync_next_due_in.is_none());
    assert_eq!(std::sync::Arc::strong_count(&scheduler), 3);
    drop(lock);
    app.calendar_sync_result_rx
        .take()
        .unwrap()
        .recv_timeout(Wait::from_secs(8))
        .unwrap()
        .unwrap();
}

#[test]
fn short_sleep_does_not_skip_the_remaining_delay() {
    use chrono::{Duration, Local};
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::Wayland);
    let now = Local::now();
    app.calendar_sync_poll_due_at = Some(now + Duration::minutes(15));
    app.run_calendar_sync_scheduler_at(&ctx, now + Duration::minutes(12));
    assert_eq!(
        app.calendar_sync_next_due_in,
        Some(std::time::Duration::from_secs(180))
    );
    assert!(!app.calendar_sync_in_progress);
}

#[test]
fn hidden_sync_updates_moved_cards_and_removes_deleted_ones_before_dismissal() {
    check_hidden_sync_cards(SchedulerTickResult {
        attempted_source_ids: vec![1],
        successful: vec![SyncRunResult {
            source_id: 1,
            updated: 1,
            deleted: 1,
            ..Default::default()
        }],
        ..Default::default()
    });
}

#[test]
fn hidden_sync_refreshes_cards_after_outlook_writes_and_a_failed_download() {
    check_hidden_sync_cards(SchedulerTickResult {
        attempted_source_ids: vec![1],
        failed_sources: vec![(1, "Incomplete download".into())],
        failed_after_possible_writes: true,
        ..Default::default()
    });
}

fn check_hidden_sync_cards(result: SchedulerTickResult) {
    use crate::models::event::Event;
    use chrono::{Duration, Local};
    use std::sync::mpsc;

    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::X11);
    app.hidden_to_tray = true;
    let past = Local::now() - Duration::hours(1);
    let future = past + Duration::days(4);
    let create = |title: &str, start| {
        app.context
            .event_service()
            .create(Event::new(title.to_string(), start, start + Duration::minutes(10)).unwrap())
            .unwrap()
    };
    let mut moved = create("Original", past);
    let cancelled = create("Deleted", future);
    let cards = app.context.countdown_service_mut();
    cards.auto_dismiss_defaults_mut().enabled = true;
    cards.auto_dismiss_defaults_mut().on_event_start = true;
    for event in [&moved, &cancelled] {
        cards.create_card(
            event.id,
            event.title.clone(),
            event.start,
            Some(event.start),
            Some(event.end),
            None,
            Some("My notes".into()),
            120.0,
            110.0,
        );
    }
    app.flush_countdowns().unwrap();
    moved.start = future;
    moved.end = future + Duration::minutes(25);
    moved.title = "New time".to_string();
    app.context.event_service().update(&moved).unwrap();
    app.context
        .event_service()
        .delete(cancelled.id.unwrap())
        .unwrap();

    let (tx, rx) = mpsc::channel();
    app.calendar_sync_result_rx = Some(rx);
    app.calendar_sync_in_progress = true;
    let failed = !result.failed_sources.is_empty();
    tx.send(Ok(result)).unwrap();
    let _ = ctx.run(Default::default(), |ctx| app.handle_update(ctx));
    assert_eq!(app.calendar_sync_status_is_error, failed);
    let persisted = crate::services::countdown::CountdownService::load_from_database(
        app.context.database().connection(),
    )
    .unwrap();
    for view in [app.context.countdown_service(), &persisted] {
        assert_eq!(view.cards().len(), 1);
        let card = &view.cards()[0];
        assert_eq!(card.event_id, moved.id);
        assert_eq!(card.start_at, future);
        assert_eq!(
            (card.event_start, card.event_end),
            (Some(future), Some(moved.end))
        );
        assert_eq!(card.event_title, "New time");
        assert_eq!(card.comment.as_deref(), Some("My notes"));
    }
}

#[test]
fn source_revision_idle_scheduler_stops_showing_running_and_a_countdown() {
    let ctx = Context::default();
    let (_dir, mut app) = test_app(&ctx, WindowBackend::Wayland);
    let (tx, rx) = std::sync::mpsc::channel();
    app.calendar_sync_status_message = Some("↻ Calendar sync running…".into());
    app.calendar_sync_in_progress = true;
    app.calendar_sync_result_rx = Some(rx);
    tx.send(Ok(SchedulerTickResult::default())).unwrap();
    for _ in 0..2 {
        app.run_calendar_sync_scheduler_at(&ctx, chrono::Local::now());
        assert!(!app.calendar_sync_in_progress);
        assert!(app.calendar_sync_status_message.is_none());
        assert!(app.calendar_sync_next_due_in.is_none());
    }
    app.state.settings_dialog_state.sync.sources_changed = true;
    app.run_calendar_sync_scheduler_at(&ctx, chrono::Local::now());
    assert!(app.calendar_sync_in_progress);
    let result = app
        .calendar_sync_result_rx
        .take()
        .unwrap()
        .recv_timeout(std::time::Duration::from_secs(8))
        .unwrap()
        .unwrap();
    assert!(result.next_due_at.is_none());
}
