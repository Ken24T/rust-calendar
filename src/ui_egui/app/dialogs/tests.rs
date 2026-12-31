use super::*;
use crate::services::database::Database;
use crate::ui_egui::app::{confirm::ConfirmAction, windowing::WindowBackend};
use chrono::Duration;
use egui::{vec2, Context, Event as Input, FullOutput, Pos2, RawInput, Rect, Vec2};

mod alignment;
mod outlook;
mod scale;
mod spacing;
mod themes;

struct Editor {
    ctx: Context,
    app: CalendarApp,
    size: Vec2,
    event: Event,
    _profile: tempfile::TempDir,
}

impl Editor {
    fn new(size: Vec2) -> Self {
        let ctx = Context::default();
        let profile = tempfile::tempdir().unwrap();
        let db = Database::open_calendar(&profile.path().join("calendar.db"))
            .unwrap()
            .unwrap();
        let app =
            CalendarApp::load_ui(&ctx, Box::leak(Box::new(db)), WindowBackend::Wayland).unwrap();
        let start = (Local::now() + Duration::days(14))
            .date_naive()
            .and_hms_opt(10, 0, 0)
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        let event = app
            .context
            .event_service()
            .create(Event::new("Original", start, start + Duration::hours(2)).unwrap())
            .unwrap();
        Self {
            ctx,
            app,
            size,
            event,
            _profile: profile,
        }
    }

    fn edit(&mut self) {
        self.app.event_to_edit = self.event.id;
        self.app.show_event_dialog = true;
    }

    fn frame(&mut self, events: Vec<Input>) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        self.ctx.run(input, |ctx| {
            self.app.handle_dialogs(ctx);
            self.app.handle_confirm_dialog(ctx);
        })
    }

    // Use the rendered label so a button outside the visible clip cannot pass.
    fn button(&mut self, label: &str) -> Pos2 {
        self.button_on_row(label, None)
    }

    fn button_on_row(&mut self, label: &str, row: Option<f32>) -> Pos2 {
        self.label_rect(label, row).center()
    }

    fn label_rect(&mut self, label: &str, row: Option<f32>) -> Rect {
        for _ in 0..4 {
            self.frame(vec![]);
        }
        let screen = Rect::from_min_size(Pos2::ZERO, self.size);
        let output = self.frame(vec![]);
        output
            .shapes
            .iter()
            .rev()
            .find_map(|s| {
                if let egui::Shape::Text(text) = &s.shape {
                    let rect = text.visual_bounding_rect();
                    // The source's Cancel and the Settings footer's ✖ Cancel are distinct.
                    if text.galley.text() == label
                        && row.is_none_or(|y| (y - rect.center().y).abs() < 8.0)
                        && s.clip_rect.intersect(screen).contains_rect(rect)
                    {
                        return Some(rect);
                    }
                }
                None
            })
            .unwrap_or_else(|| panic!("{label} is outside the visible dialog at {:?}", self.size))
    }

    fn click(&mut self, label: &str) {
        let pos = self.button(label);
        self.click_at(pos);
    }

    fn click_at(&mut self, pos: Pos2) {
        let pointer = |pressed| Input::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        self.frame(vec![Input::PointerMoved(pos), pointer(true)]);
        self.frame(vec![pointer(false)]);
    }
}

#[test]
fn quick_shortcuts_use_the_modifier_at_keydown() {
    use egui::{Key, Modifiers};
    let mut editor = Editor::new(vec2(890., 480.));
    let mut press = |key, at_press, at_redraw| {
        let input = RawInput {
            modifiers: at_redraw,
            events: vec![
                Input::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: at_press,
                },
                Input::Key {
                    key,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                    modifiers: at_redraw,
                },
            ],
            ..Default::default()
        };
        let _ = editor
            .ctx
            .run(input, |ctx| editor.app.handle_keyboard_shortcuts(ctx));
        (
            editor.app.show_event_dialog,
            editor.app.show_settings_dialog,
        )
    };
    assert_eq!(
        press(Key::N, Modifiers::NONE, Modifiers::CTRL),
        (false, false)
    );
    assert_eq!(
        press(Key::N, Modifiers::CTRL, Modifiers::NONE),
        (true, false)
    );
    assert_eq!(
        press(Key::Escape, Modifiers::NONE, Modifiers::NONE),
        (false, false)
    );
    assert_eq!(
        press(Key::S, Modifiers::CTRL, Modifiers::NONE),
        (false, true)
    );
}

#[test]
fn short_screen_keeps_settings_and_event_actions_reachable() {
    let mut editor = Editor::new(vec2(890., 480.));
    editor.app.show_settings_dialog = true;
    editor.button("💾 Save");
    editor.click("✖ Cancel");
    assert!(!editor.app.show_settings_dialog);
    editor.edit();
    editor.button("Delete");
    editor.button("Save");
    editor.click("Cancel");
    assert!(!editor.app.show_event_dialog);
}

#[test]
fn delete_in_the_editor_requires_confirmation() {
    let mut editor = Editor::new(vec2(1200., 1000.));
    let id = editor.event.id.unwrap();
    editor.edit();
    editor.click("Delete");
    assert!(
        matches!(editor.app.confirm_dialog.pending_action(), Some(ConfirmAction::DeleteEvent{event_id,..}) if *event_id==id)
    );
    editor.click("Cancel");
    assert!(!editor.app.confirm_dialog.is_open());
    assert!(editor
        .app
        .context
        .event_service()
        .get(id)
        .unwrap()
        .is_some());
    editor.edit();
    editor.click("Delete");
    editor.click("Delete");
    assert!(editor
        .app
        .context
        .event_service()
        .get(id)
        .unwrap()
        .is_none());
}

#[test]
fn editing_the_title_keeps_card_targets_and_custom_labels() {
    for at_end in [true, false] {
        let mut editor = Editor::new(vec2(1200., 1000.));
        let e = &editor.event;
        let target = if at_end {
            e.end
        } else {
            e.start - Duration::days(1)
        };
        let cards = editor.app.context.countdown_service_mut();
        let id = cards.create_card(
            e.id,
            e.title.clone(),
            target,
            Some(e.start),
            Some(e.end),
            None,
            Some("Personal notes".into()),
            200.,
            180.,
        );
        cards.set_title_override(id, Some("Personal".into()));
        editor.edit();
        editor.frame(vec![]);
        editor.app.event_dialog_state.as_mut().unwrap().title = "Updated".into();
        editor.click("Save");
        assert!(!editor.app.show_event_dialog);
        let event = editor
            .app
            .context
            .event_service()
            .get(editor.event.id.unwrap())
            .unwrap()
            .unwrap();
        assert_eq!(event.title, "Updated");
        let card = &editor.app.context.countdown_service().cards()[0];
        assert_eq!(card.start_at, target);
        assert_eq!(card.title_override.as_deref(), Some("Personal"));
        assert_eq!(card.comment.as_deref(), Some("Personal notes"));
    }
}

mod history;
mod subscriptions;

#[test]
fn closing_search_releases_results_and_keeps_the_query_for_reopening() {
    let mut editor = Editor::new(vec2(900., 650.));
    editor.app.state.search_dialog_state.query = "Original".into();
    for escape in [false, true] {
        editor.app.state.show_search_dialog = true;
        editor.frame(vec![]);
        assert_eq!(editor.app.state.search_dialog_state.results.len(), 1);
        if escape {
            let _ = editor.ctx.run(
                RawInput {
                    events: vec![Input::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ctx| editor.app.handle_keyboard_shortcuts(ctx),
            );
        } else {
            editor.click("Close");
        }
        assert!(!editor.app.state.show_search_dialog);
        assert_eq!(editor.app.state.search_dialog_state.results.capacity(), 0);
        assert_eq!(editor.app.state.search_dialog_state.query, "Original");
    }
}
