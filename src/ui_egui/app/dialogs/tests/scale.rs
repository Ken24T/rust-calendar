use super::*;
use egui::{Key, Modifiers};

#[test]
fn maximization_is_requested_once_and_ignores_transient_window_states() {
    use crate::services::countdown::CountdownCardGeometry;
    use egui::{ViewportCommand, ViewportId};

    let mut editor = Editor::new(vec2(1280., 720.));
    let normal = CountdownCardGeometry {
        x: -1050.,
        y: 20.,
        width: 960.,
        height: 720.,
    };
    let service = editor.app.context.countdown_service_mut();
    service.update_app_window_geometry(normal);
    service.set_app_window_maximized(true);
    editor.app.state.pending_root_geometry = Some(normal);
    editor.ctx.options_mut(|options| options.zoom_factor = 1.5);

    let mut requests = 0;
    for (time, maximized, minimized, fullscreen, saved) in [
        (0.0, Some(false), false, false, true),
        (0.1, Some(false), false, false, true),
        (0.3, Some(true), false, false, true),
        (1.0, Some(false), true, false, true),
        (2.0, Some(false), false, true, true),
        (3.0, None, false, false, true),
        (4.0, Some(false), false, false, false),
        (5.0, Some(true), false, false, true),
    ] {
        let mut input = RawInput {
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, editor.size)),
            ..Default::default()
        };
        let v = input.viewports.get_mut(&ViewportId::ROOT).unwrap();
        v.maximized = maximized;
        v.minimized = Some(minimized);
        v.fullscreen = Some(fullscreen);
        let output = editor.ctx.run(input, |ctx| {
            editor.app.apply_pending_root_geometry(ctx);
            editor.app.capture_root_geometry(ctx);
        });
        for command in &output.viewport_output[&ViewportId::ROOT].commands {
            if let ViewportCommand::Maximized(value) = command {
                assert!(*value);
                assert_eq!(time, 0.0);
                requests += 1;
            }
        }
        let service = editor.app.context.countdown_service();
        assert_eq!(service.app_window_maximized(), saved);
        assert_eq!(service.app_window_geometry(), Some(normal));
    }
    assert_eq!(requests, 1);
}

fn press(editor: &mut Editor, key: Key, modifiers: Modifiers) {
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, editor.size)),
        events: vec![Input::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }],
        ..Default::default()
    };
    let _ = editor.ctx.run(input, |ctx| {
        editor.app.handle_keyboard_shortcuts(ctx);
        editor.app.handle_dialogs(ctx);
    });
}

fn scale_button(editor: &mut Editor, row: &str, label: &str) {
    let y = editor.button(row).y;
    let pos = editor.button_on_row(label, Some(y));
    editor.click_at(pos);
}

fn check(editor: &mut Editor, shown: u16, saved: u16) {
    editor.frame(vec![]);
    assert_eq!(editor.ctx.zoom_factor(), f32::from(shown) / 100.0);
    assert_eq!(editor.app.settings.ui_scale_percent, saved);
    let settings = editor.app.context.settings_service().get().unwrap();
    assert_eq!(settings.ui_scale_percent, saved);
}

#[test]
fn interface_scale_previews_saves_and_restores() {
    let mut editor = Editor::new(vec2(1050., 850.));
    editor.app.show_settings_dialog = true;
    scale_button(&mut editor, "Calendar scale:", "+");
    check(&mut editor, 105, 100);
    scale_button(&mut editor, "Calendar scale:", "−");
    check(&mut editor, 100, 100);
    scale_button(&mut editor, "Calendar scale:", "+");
    editor.click("✖ Cancel");
    check(&mut editor, 100, 100);

    editor.app.show_settings_dialog = true;
    scale_button(&mut editor, "Calendar scale:", "100%");
    editor.click("125%");
    check(&mut editor, 125, 100);
    editor.click("💾 Save");
    check(&mut editor, 125, 125);
    let ctx = Context::default();
    let db = editor.app.context.database();
    editor.app = CalendarApp::load_ui(&ctx, db, WindowBackend::Wayland).unwrap();
    editor.ctx = ctx;
    assert_eq!(editor.ctx.zoom_factor(), 1.25);
    editor.app.show_settings_dialog = true;
    scale_button(&mut editor, "Calendar scale:", "Reset to 100%");
    check(&mut editor, 100, 125);
    press(&mut editor, Key::Escape, Modifiers::NONE);
    check(&mut editor, 125, 125);
}

#[test]
fn countdown_zoom_is_previewed_saved_and_cancelled_independently() {
    let mut editor = Editor::new(vec2(1100., 880.));
    let cards = |editor: &Editor| {
        editor
            .app
            .state
            .settings_dialog_state
            .countdown_scale(&editor.app.settings)
    };
    editor.app.show_settings_dialog = true;
    for _ in 0..10 {
        press(&mut editor, Key::Plus, Modifiers::CTRL);
    }
    check(&mut editor, 150, 100);
    scale_button(&mut editor, "Countdown scale:", "+");
    assert_eq!(cards(&editor), 105);
    check(&mut editor, 150, 100);
    editor.click("✖ Cancel");
    check(&mut editor, 100, 100);
    assert_eq!(cards(&editor), 100);
    editor.app.show_settings_dialog = true;
    scale_button(&mut editor, "Countdown scale:", "100%");
    editor.click("125%");
    editor.click("💾 Save");
    let ctx = Context::default();
    editor.app =
        CalendarApp::load_ui(&ctx, editor.app.context.database(), WindowBackend::Wayland).unwrap();
    editor.ctx = ctx;
    check(&mut editor, 100, 100);
    assert_eq!(cards(&editor), 125);
    press(&mut editor, Key::Plus, Modifiers::CTRL);
    check(&mut editor, 105, 105);
    assert_eq!(
        editor
            .app
            .context
            .settings_service()
            .get()
            .unwrap()
            .countdown_scale_percent,
        125
    );
    editor.app.show_settings_dialog = true;
    scale_button(&mut editor, "Countdown scale:", "Reset to 100%");
    assert_eq!(cards(&editor), 100);
    press(&mut editor, Key::Escape, Modifiers::NONE);
    assert_eq!(cards(&editor), 125);
}

#[test]
fn interface_scale_stays_in_view_as_the_form_shrinks() {
    let window = vec2(784., 552.);
    let mut editor = Editor::new(window);
    editor.app.show_settings_dialog = true;
    for percent in (105..=150).step_by(5) {
        scale_button(&mut editor, "Calendar scale:", "+");
        editor.size = window / (f32::from(percent) / 100.0);
        check(&mut editor, percent, 100);
        // Allow egui to finish any automatic scroll in the resized form.
        for _ in 0..20 {
            editor.frame(vec![]);
        }
        editor.button("Reset to 100%");
    }
    scale_button(&mut editor, "Calendar scale:", "Reset to 100%");
    check(&mut editor, 100, 100);
}

#[test]
fn interface_scale_shortcuts_share_limits_and_respect_the_draft() {
    let mut editor = Editor::new(vec2(800., 600.));
    assert!(!editor.ctx.options(|options| options.zoom_with_keyboard));
    for _ in 0..5 {
        press(&mut editor, Key::Minus, Modifiers::CTRL);
    }
    check(&mut editor, 80, 80);
    press(&mut editor, Key::Num0, Modifiers::CTRL);
    check(&mut editor, 100, 100);
    press(&mut editor, Key::Equals, Modifiers::CTRL);
    check(&mut editor, 105, 105);
    editor.app.show_settings_dialog = true;
    for _ in 0..10 {
        press(
            &mut editor,
            Key::Plus,
            Modifiers::COMMAND | Modifiers::SHIFT,
        );
    }
    check(&mut editor, 150, 105);
    editor.size = vec2(640., 400.) / 1.5;
    editor.button("💾 Save");
    editor.click("✖ Cancel");
    check(&mut editor, 105, 105);
}

#[test]
fn interface_scale_preserves_the_saved_window_on_a_scaled_desktop() {
    use crate::services::countdown::CountdownCardGeometry;
    let mut editor = Editor::new(vec2(960., 720.));
    let saved = CountdownCardGeometry {
        x: -1050.,
        y: 20.,
        width: 960.,
        height: 720.,
    };
    editor
        .app
        .context
        .countdown_service_mut()
        .update_app_window_geometry(saved);
    editor.app.state.pending_root_geometry = Some(saved);
    for percent in [100, 125, 150, 80, 100] {
        let zoom = percent as f32 / 100.0;
        editor.ctx.set_zoom_factor(zoom);
        for _ in 0..9 {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, editor.size / zoom)),
                ..Default::default()
            };
            let info = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            info.native_pixels_per_point = Some(1.25);
            info.monitor_size = Some(vec2(1500., 1000.) / zoom);
            let _ = editor.ctx.run(input, |ctx| {
                editor.app.apply_pending_root_geometry(ctx);
                editor.app.capture_root_geometry(ctx);
            });
        }
        assert_eq!(editor.ctx.pixels_per_point(), 1.25 * zoom);
        assert_eq!(
            editor.app.context.countdown_service().app_window_geometry(),
            Some(saved)
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
fn cinnamon_scale_change_waits_for_the_destination_work_area() {
    use crate::services::countdown::CountdownCardGeometry;
    use egui::{ViewportCommand, ViewportId};

    let mut editor = Editor::new(vec2(1440., 900.));
    let saved = CountdownCardGeometry {
        x: 1320.,
        y: 50.,
        width: 1440.,
        height: 900.,
    };
    editor
        .app
        .context
        .countdown_service_mut()
        .update_app_window_geometry(saved);
    editor.app.cinnamon = Some(Default::default());
    let mut resize = |scale, limit| {
        editor.app.cinnamon.as_mut().unwrap().root_content_limit = Some(limit);
        let mut input = RawInput::default();
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(scale);
        let out = editor
            .ctx
            .run(input, |ctx| editor.app.apply_pending_root_geometry(ctx));
        out.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .find_map(|cmd| match cmd {
                ViewportCommand::InnerSize(size) => Some(*size),
                _ => None,
            })
    };

    let large = [1920, 1045];
    let small = [1280, 725];
    assert_eq!(resize(1., large), Some(vec2(1440., 900.)));
    // Muffin has already shrunk the window. Replaying the old size here
    // would briefly cover the panel until the new monitor data arrives.
    assert_eq!(resize(1.5, large), None);
    assert_eq!(resize(1.5, small), Some(vec2(1280., 725.)));
    assert_eq!(resize(1., small), None);
    assert_eq!(resize(1., large), Some(vec2(1440., 900.)));
    assert_eq!(
        editor.app.context.countdown_service().app_window_geometry(),
        Some(saved)
    );
}
