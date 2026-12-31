//! Reproducible whole-window timing. No network, display server or real calendar.
use super::{windowing::WindowBackend, CalendarApp, ViewType};
use crate::models::event::Event;
use crate::services::{database::Database, event::EventService};
use chrono::{Duration, Local};
use std::time::Instant;

#[test]
#[ignore = "manual benchmark: cargo test --lib profile_populated_calendar -- --ignored --nocapture"]
fn profile_populated_calendar() {
    let db = Box::leak(Box::new(Database::new(":memory:").unwrap()));
    db.initialize_schema().unwrap();
    let service = EventService::new(db.connection());
    let now = Local::now();
    let tx = db.connection().unchecked_transaction().unwrap();
    for i in 0..2000 {
        let start = now + Duration::hours((i - 1000) * 8);
        service
            .create(Event::new(format!("Fixture {i}"), start, start + Duration::hours(1)).unwrap())
            .unwrap();
    }
    for i in 0..12 {
        let start = now - Duration::days(3650) + Duration::hours(i);
        let mut series =
            Event::new(format!("Series {i}"), start, start + Duration::minutes(30)).unwrap();
        series.recurrence_rule = Some("FREQ=DAILY".into());
        service.create(series).unwrap();
    }
    tx.commit().unwrap();

    let ctx = egui::Context::default();
    let mut app = CalendarApp::load_ui(&ctx, db, WindowBackend::X11).unwrap();
    app.settings.show_sidebar = true;
    app.settings.show_ribbon = true;
    app.show_ribbon = true;
    for view in [
        ViewType::Day,
        ViewType::Week,
        ViewType::WorkWeek,
        ViewType::Month,
    ] {
        app.current_view = view;
        let mut elapsed = Vec::new();
        for _ in 0..21 {
            let start = Instant::now();
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| app.render_calendar_window(ctx));
            elapsed.push(start.elapsed());
            assert!(!output.shapes.is_empty());
        }
        elapsed.remove(0);
        elapsed.sort_unstable();
        eprintln!("{view:?} median {:?}", elapsed[elapsed.len() / 2]);
    }
}
