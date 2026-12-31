use super::*;

#[test]
fn theme_click_survives_preview_close_and_relaunch() {
    let mut editor = Editor::new(vec2(900., 720.));
    editor.app.settings.use_system_theme = true;
    editor.app.state.theme_dialog_state.open("Light");
    editor.click("Green Dark");
    assert_eq!(editor.app.active_theme.name, "Green Dark");
    let saved = editor.app.context.settings_service().get().unwrap();
    assert_eq!(saved.theme, "Green Dark");
    assert!(!saved.use_system_theme);
    let db = editor.app.context.database();
    let writes = db.connection().total_changes();
    let red = editor.button("Red Light");
    editor.frame(vec![Input::PointerMoved(red)]);
    assert_eq!(editor.app.active_theme.name, "Red Light");
    assert_eq!(editor.app.settings.theme, "Green Dark");
    editor.click("Close");
    assert!(!editor.app.state.theme_dialog_state.is_open);
    assert_eq!(editor.app.active_theme.name, "Green Dark");
    assert_eq!(db.connection().total_changes(), writes);
    let reopened = CalendarApp::load_ui(&Context::default(), db, WindowBackend::Wayland).unwrap();
    assert_eq!(reopened.active_theme.name, "Green Dark");
    assert!(reopened.active_theme.is_dark);
}

#[test]
fn escape_discards_theme_preview_without_touching_saved_settings() {
    let mut editor = Editor::new(vec2(890., 650.));
    editor.app.state.theme_dialog_state.open("Light");
    let db = editor.app.context.database();
    let writes = db.connection().total_changes();
    let pink = editor.button("Pink Dark");
    editor.frame(vec![Input::PointerMoved(pink)]);
    assert_eq!(editor.app.active_theme.name, "Pink Dark");
    let input = RawInput {
        events: vec![Input::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    let _ = editor
        .ctx
        .run(input, |ctx| editor.app.handle_keyboard_shortcuts(ctx));
    assert!(!editor.app.state.theme_dialog_state.is_open);
    assert_eq!(editor.app.active_theme.name, "Light");
    assert_eq!(db.connection().total_changes(), writes);
}
