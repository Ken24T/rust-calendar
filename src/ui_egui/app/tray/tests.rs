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
