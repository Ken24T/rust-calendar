//! Verify template reads while driving real Month menus against in-memory SQLite.
use super::*;
use crate::{
    models::{event::Event, template::EventTemplate},
    services::template::TemplateService,
};
use chrono::{Duration, Local};
use std::sync::{
    atomic::{AtomicUsize, Ordering::Relaxed},
    Arc,
};

fn traced_month(ctx: &Context) -> (CalendarApp, Arc<AtomicUsize>) {
    let mut db = Database::new(":memory:").unwrap();
    let reads = Arc::new(AtomicUsize::new(0));
    let counter = reads.clone();
    db.trace_statements(move |sql| {
        if sql.contains("FROM event_templates") {
            counter.fetch_add(1, Relaxed);
        }
    });
    let mut app = calendar_with_database(ctx, db);
    app.settings.show_sidebar = false;
    TemplateService::new(app.context.database().connection())
        .create(EventTemplate::new("Check-in", "Team meeting", 30))
        .unwrap();
    reads.store(0, Relaxed);
    (app, reads)
}

#[test]
fn month_reads_templates_only_for_the_open_create_menu() {
    let ctx = Context::default();
    let (mut app, reads) = traced_month(&ctx);
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1220., 900.));
    frame(&ctx, &mut app, bounds, vec![]);
    assert_eq!(reads.load(Relaxed), 0);

    click_label(&ctx, &mut app, bounds, "12", PointerButton::Secondary);
    assert_eq!(reads.swap(0, Relaxed), 1);
    frame(&ctx, &mut app, bounds, vec![]);
    assert_eq!(reads.swap(0, Relaxed), 1);
    click_label(
        &ctx,
        &mut app,
        bounds,
        "📋 From Template",
        PointerButton::Primary,
    );
    click_label(&ctx, &mut app, bounds, "Check-in", PointerButton::Primary);
    frame(&ctx, &mut app, bounds, vec![]);
    let dialog = app.event_dialog_state.as_ref().expect("template selection");
    assert_eq!(dialog.title, "Team meeting");
    assert_eq!(dialog.date, NaiveDate::from_ymd_opt(2026, 5, 12).unwrap());
    reads.store(0, Relaxed);
    frame(&ctx, &mut app, bounds, vec![]);
    assert_eq!(reads.load(Relaxed), 0);
}

#[test]
fn existing_event_menu_does_not_read_templates() {
    let ctx = Context::default();
    let (mut app, reads) = traced_month(&ctx);
    let start = app
        .current_date
        .and_hms_opt(11, 0, 0)
        .unwrap()
        .and_local_timezone(Local)
        .unwrap();
    let event = Event::new("Planning", start, start + Duration::hours(1)).unwrap();
    app.context.event_service().create(event).unwrap();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1220., 900.));
    click_label(&ctx, &mut app, bounds, "30", PointerButton::Secondary);
    let visible = labels(&ctx, &mut app, bounds.width(), bounds.height());
    assert!(visible.iter().any(|(label, _)| label == "Event: Planning"));
    assert_eq!(reads.load(Relaxed), 0);
}
