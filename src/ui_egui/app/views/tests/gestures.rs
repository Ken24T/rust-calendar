//! Drive the real calendar with pointer events at 125% using an in-memory database.
use super::*;
use crate::models::event::Event;
use chrono::{Datelike, Duration, Local};
use egui::{Color32, Modifiers, PointerButton};

const VIEWS: [ViewType; 3] = [ViewType::Day, ViewType::Week, ViewType::WorkWeek];

struct Grid {
    ctx: Context,
    app: CalendarApp,
    original: Event,
}

impl Grid {
    fn new(view: ViewType) -> Self {
        Self::at(view, 2, 0)
    }

    fn at(view: ViewType, hour: u32, minute: u32) -> Self {
        let ctx = Context::default();
        let mut app = calendar(&ctx);
        app.current_view = view;
        app.settings.show_sidebar = false;
        app.pending_focus = None;
        let today = Local::now().date_naive();
        // Tuesday in a future week, visible in all three views.
        app.current_date =
            today + Duration::days(15 - i64::from(today.weekday().num_days_from_monday()));
        let start = app
            .current_date
            .and_hms_opt(hour, minute, 0)
            .unwrap()
            .and_local_timezone(Local)
            .unwrap();
        let mut event = Event::new("Test appointment", start, start + Duration::hours(1)).unwrap();
        event.color = Some("#197B43".into());
        let original = app.context.event_service().create(event).unwrap();
        Self { ctx, app, original }
    }

    fn draw(&mut self, events: Vec<Input>) -> FullOutput {
        frame(
            &self.ctx,
            &mut self.app,
            Rect::from_min_size(Pos2::ZERO, vec2(1220., 900.)),
            events,
        )
    }

    fn painted_bar(&mut self) -> Option<Rect> {
        for _ in 0..3 {
            self.draw(vec![]);
        }
        self.draw(vec![])
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Rect(r)
                    if r.fill == Color32::from_rgb(25, 123, 67) && r.rect.width() > 20. =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
    }

    fn bar(&mut self) -> Rect {
        self.painted_bar().expect("visible test appointment")
    }

    fn slot(&self) -> f32 {
        if self.app.current_view == ViewType::Day {
            40.
        } else {
            30.
        }
    }

    fn current(&self) -> Event {
        self.app
            .context
            .event_service()
            .get(self.original.id.unwrap())
            .unwrap()
            .unwrap()
    }

    fn button(&mut self, pos: Pos2, pressed: bool) {
        self.draw(vec![
            Input::PointerMoved(pos),
            Input::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]);
    }

    fn start(&mut self, pos: Pos2) {
        self.button(pos, true);
        self.draw(vec![Input::PointerMoved(pos + vec2(11., 0.))]);
    }

    fn drop_at(&mut self, pos: Pos2) {
        self.draw(vec![Input::PointerMoved(pos)]);
        self.button(pos, false);
        self.draw(vec![]);
    }

    fn link_card(&mut self) {
        let event = &self.original;
        self.app.context.countdown_service_mut().create_card(
            event.id,
            &event.title,
            event.end,
            Some(event.start),
            Some(event.end),
            None,
            None,
            180.,
            120.,
        );
    }

    fn check_window(&self, start_delta: i64, end_delta: i64) {
        let expected = (
            self.original.start + Duration::minutes(start_delta),
            self.original.end + Duration::minutes(end_delta),
        );
        let event = self.current();
        let card = &self.app.context.countdown_service().cards()[0];
        assert_eq!(
            (event.start, event.end),
            expected,
            "{:?}",
            self.app.current_view
        );
        assert_eq!(
            (card.event_start, card.event_end),
            (Some(expected.0), Some(expected.1))
        );
        assert_eq!(card.start_at, expected.1);
    }

    fn map(&self, capability: &str) {
        let db = self.app.context.database().connection();
        db.execute("INSERT INTO calendar_sources (id, name, source_type, ics_url, enabled, poll_interval_minutes, sync_capability)
        VALUES (1, 'Test calendar', 'google_ics', '', 1, 15, ?1)", [capability]).unwrap();
        db.execute("INSERT INTO event_sync_map (source_id, external_uid, local_event_id, created_at, updated_at)
            VALUES (1, 'fixture', ?1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)", [self.original.id.unwrap()]).unwrap();
    }

    fn queued(&self) -> i64 {
        self.app
            .context
            .database()
            .connection()
            .query_row("SELECT COUNT(*) FROM outbound_sync_operations", [], |row| {
                row.get(0)
            })
            .unwrap()
    }
}

#[test]
fn offscreen_appointment_is_skipped_until_focused_and_can_then_be_moved() {
    for view in VIEWS {
        let mut grid = Grid::at(view, 21, 0);

        // Inspect the shapes before clipping. The 21:00 bar should cost no paint work.
        assert!(grid.painted_bar().is_none(), "{view:?}");
        grid.app.focus_on_event(&grid.original);
        // Advance past egui's scroll animation at the synthetic 60 Hz frame rate.
        for _ in 0..20 {
            grid.draw(vec![]);
        }
        assert!(grid.app.pending_focus.is_none(), "{view:?}");
        let pos = grid.bar().center();
        grid.start(pos);
        grid.drop_at(pos + vec2(0., grid.slot() * 2.));
        assert_eq!(
            grid.current().start,
            grid.original.start + Duration::minutes(30),
            "{view:?}"
        );
    }
}

#[test]
fn scrolling_to_the_last_slot_keeps_its_overnight_event_menu_attached() {
    for view in VIEWS {
        let mut grid = Grid::at(view, 23, 45);
        grid.draw(vec![]);
        let bounds = grid.ctx.screen_rect();
        grid.draw(vec![
            Input::PointerMoved(bounds.center()),
            Input::MouseWheel {
                unit: egui::MouseWheelUnit::Page,
                delta: vec2(0., -6.),
                modifiers: Modifiers::NONE,
            },
        ]);
        let pos = grid.bar().center();
        assert!(bounds.contains(pos), "{view:?}");
        // Opening a popup switches from clipped rows to the full grid. The slot
        // must retain its widget ID for the menu to work on subsequent frames.
        click_at(
            &grid.ctx,
            &mut grid.app,
            bounds,
            pos,
            PointerButton::Secondary,
        );
        click_label(
            &grid.ctx,
            &mut grid.app,
            bounds,
            "✏ Edit",
            PointerButton::Primary,
        );
        assert!(grid.app.show_event_dialog, "{view:?}");
        assert_eq!(grid.app.event_to_edit, grid.original.id, "{view:?}");
    }
}

#[test]
fn sync_during_drag_keeps_the_newer_event() {
    for view in VIEWS {
        let mut grid = Grid::new(view);
        grid.map("read_write");
        let pos = grid.bar().center();
        grid.start(pos);
        let mut imported = grid.current();
        imported.start += Duration::minutes(15);
        imported.end += Duration::minutes(15);
        grid.app.context.event_service().update(&imported).unwrap();
        grid.drop_at(pos + vec2(0., grid.slot() * 5.));
        assert_eq!(grid.current().start, imported.start, "{view:?}");
        assert_eq!(grid.queued(), 0);
        assert!(grid.app.toast_manager.has_toasts());
        assert!(!grid.app.undo_manager.can_undo());
    }
}

#[test]
fn moves_use_the_same_slot_and_duration_in_every_view() {
    for view in VIEWS {
        let mut grid = Grid::new(view);
        let pos = grid.bar().center();
        grid.start(pos);
        grid.drop_at(pos + vec2(0., grid.slot() * 5.));
        assert_eq!(
            grid.current().start,
            grid.original.start + Duration::minutes(75),
            "{view:?}"
        );
        assert_eq!(
            grid.current().end,
            grid.original.end + Duration::minutes(75)
        );
    }
}

#[test]
fn resizing_either_end_updates_the_countdown_and_one_undo_entry() {
    for view in VIEWS {
        for top in [true, false] {
            let mut grid = Grid::new(view);
            grid.link_card();
            let bar = grid.bar();
            let edge = bar.center_top() + vec2(0., if top { 3. } else { grid.slot() * 4. - 8. });
            grid.start(edge);
            let offset = if top { -2. } else { 2. };
            // The pointer moves another slot on the release frame itself.
            grid.draw(vec![Input::PointerMoved(
                edge + vec2(0., grid.slot() * offset / 2.),
            )]);
            grid.button(edge + vec2(0., grid.slot() * offset), false);
            let (start, end) = if top { (-30, 0) } else { (0, 30) };
            grid.check_window(start, end);
            grid.app.perform_undo();
            grid.check_window(0, 0);
            assert!(!grid.app.undo_manager.can_undo());
            grid.app.perform_redo();
            grid.check_window(start, end);
        }
    }
}

#[test]
fn changing_write_access_or_failing_the_write_leaves_history_and_cards_alone() {
    for failure in [
        "UPDATE calendar_sources SET sync_capability='read_only'",
        "CREATE TEMP TRIGGER reject_enqueue BEFORE INSERT ON outbound_sync_operations
            BEGIN SELECT RAISE(ABORT,'queue blocked'); END;",
    ] {
        let mut grid = Grid::new(ViewType::Week);
        grid.map("read_write");
        grid.link_card();
        let edge = grid.bar().center_top() + vec2(0., 4.);
        grid.start(edge);
        grid.app
            .context
            .database()
            .connection()
            .execute_batch(failure)
            .unwrap();
        grid.drop_at(edge - vec2(0., grid.slot()));
        grid.check_window(0, 0);
        assert!(grid.app.toast_manager.has_toasts());
        assert!(!grid.app.undo_manager.can_undo());
        assert_eq!(grid.queued(), 0);
    }
}

#[test]
fn cross_day_moves_queue_one_writable_edit() {
    for view in [ViewType::Week, ViewType::WorkWeek] {
        let mut grid = Grid::new(view);
        grid.map("read_write");
        grid.link_card();
        let bar = grid.bar();
        let pos = bar.center() - vec2(55., 0.);
        grid.start(pos);
        grid.drop_at(pos + vec2(bar.width() + 3., grid.slot()));
        grid.check_window(1455, 1455);
        assert_eq!(grid.queued(), 1);
        grid.app.perform_undo();
        grid.check_window(0, 0);
    }
}

#[test]
fn adjacent_work_week_columns_can_move_an_appointment_from_friday_to_monday() {
    let mut grid = Grid::new(ViewType::WorkWeek);
    grid.app.settings.first_day_of_week = 3; // Wed, Thu, Fri, Mon, Tue
    let friday = grid.app.current_date + Duration::days(3);
    grid.app.current_date = friday;
    let mut event = grid.original.clone();
    event.start = friday
        .and_time(event.start.time())
        .and_local_timezone(Local)
        .unwrap();
    event.end = event.start + Duration::hours(1);
    grid.app.context.event_service().update(&event).unwrap();
    let bar = grid.bar();
    let pos = bar.center() - vec2(55., 0.);
    grid.start(pos);
    grid.drop_at(pos + vec2(bar.width() + 3., 0.));
    let moved = grid.current();
    assert_eq!(moved.start.date_naive(), friday + Duration::days(3));
    assert_eq!(moved.start.time(), event.start.time());
    grid.app.perform_undo();
    assert_eq!(grid.current().start, event.start);
}

#[test]
fn switching_between_week_views_cancels_a_drag() {
    let mut grid = Grid::new(ViewType::Week);
    let pos = grid.bar().center();
    grid.start(pos);
    grid.app.current_view = ViewType::WorkWeek;
    grid.drop_at(pos + vec2(0., 4. * grid.slot()));
    assert_eq!(grid.current().start, grid.original.start);
    assert!(!grid.app.undo_manager.can_undo());
}

#[test]
fn read_only_and_recurring_bars_cannot_move_or_resize() {
    for recurring in [false, true] {
        let mut grid = Grid::new(ViewType::WorkWeek);
        if recurring {
            let mut event = grid.original.clone();
            event.recurrence_rule = Some("FREQ=WEEKLY;COUNT=3".into());
            grid.app.context.event_service().update(&event).unwrap();
        } else {
            grid.map("read_only");
        }
        let before = grid.current();
        let bar = grid.bar();
        for pos in [
            bar.center() - vec2(55., 0.),
            bar.center_top() + vec2(0., 4.),
        ] {
            grid.start(pos);
            grid.drop_at(pos - vec2(0., grid.slot()));
            assert_eq!(grid.current(), before);
            assert_eq!(grid.queued(), 0);
            assert!(!grid.app.undo_manager.can_undo());
        }
    }
}

#[test]
fn outside_or_unchanged_drops_leave_the_event_untouched() {
    let mut grid = Grid::new(ViewType::Day);
    let pos = grid.bar().center();
    let before = grid.current();
    for target in [Pos2::ZERO, pos] {
        grid.start(pos);
        grid.draw(vec![Input::PointerMoved(pos + vec2(0., grid.slot() * 2.))]);
        grid.button(target, false);
        assert_eq!(grid.current(), before);
        assert!(!grid.app.undo_manager.can_undo());
    }
}

#[test]
fn all_day_edges_move_independently_in_both_week_views() {
    for view in [ViewType::Week, ViewType::WorkWeek] {
        for left in [true, false] {
            let mut grid = Grid::new(view);
            grid.app.show_ribbon = true;
            grid.app.settings.show_ribbon = true;
            let mut event = grid.original.clone();
            event.all_day = true;
            event.start = event
                .start
                .date_naive()
                .and_time(chrono::NaiveTime::MIN)
                .and_local_timezone(Local)
                .unwrap();
            event.end = event.start + Duration::days(1);
            grid.app.context.event_service().update(&event).unwrap();
            let bar = grid.bar();
            let edge = if left {
                bar.left_center() + vec2(1., 0.)
            } else {
                bar.right_center() - vec2(1., 0.)
            };
            grid.start(edge);
            grid.drop_at(bar.center() + vec2(if left { -bar.width() } else { bar.width() }, 0.));
            let expected = if left {
                (event.start - Duration::days(1), event.end)
            } else {
                (event.start, event.end + Duration::days(1))
            };
            let updated = grid.current();
            assert_eq!(
                (updated.start, updated.end),
                expected,
                "{view:?}, left {left}"
            );
            grid.app.perform_undo();
            let restored = grid.current();
            assert_eq!((restored.start, restored.end), (event.start, event.end));
        }
    }
}

#[test]
fn hovering_before_a_fast_drag_keeps_the_pressed_event() {
    for view in VIEWS {
        let mut grid = Grid::new(view);
        let pos = grid.bar().center();
        grid.draw(vec![Input::PointerMoved(pos)]);
        grid.button(pos, true);
        let target = pos - vec2(0., grid.slot() * 2.);
        grid.drop_at(target);
        assert_eq!(
            grid.current().start,
            grid.original.start - Duration::minutes(30),
            "{view:?}"
        );
    }
}

#[test]
fn an_early_press_captures_the_version_even_before_drag_detection() {
    let mut grid = Grid::new(ViewType::Day);
    let edge = grid.bar().center_top() + vec2(0., 3.);
    grid.button(edge, true);
    let mut changed = grid.current();
    changed.title = "Arrived during press".into();
    grid.app.context.event_service().update(&changed).unwrap();
    grid.drop_at(edge - vec2(0., grid.slot()));
    let saved = grid.current();
    assert_eq!(saved.title, changed.title);
    assert_eq!(saved.start, changed.start);
    assert!(grid.app.toast_manager.has_toasts());
    assert!(!grid.app.undo_manager.can_undo());
}

#[test]
fn escape_and_same_cell_drops_preserve_off_grid_minutes() {
    let mut grid = Grid::new(ViewType::Week);
    let mut event = grid.current();
    event.start += Duration::minutes(7);
    grid.app.context.event_service().update(&event).unwrap();
    let pos = grid.bar().center();
    let before = grid.current();
    grid.start(pos);
    grid.drop_at(pos);
    assert_eq!(grid.current(), before);
    grid.start(pos);
    grid.draw(vec![Input::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    grid.drop_at(pos + vec2(0., grid.slot() * 2.));
    assert_eq!(grid.current(), before);
    assert!(!grid.app.undo_manager.can_undo());
}
