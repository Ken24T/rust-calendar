use super::*;
use chrono::{Duration, TimeZone};
use egui::{pos2, vec2, Context, Event as Input, RawInput, Rect, Shape};

fn check_last_day(height: f32, week_numbers: bool) {
    let ctx = Context::default();
    let db = Box::leak(Box::new(Database::new(":memory:").unwrap()));
    db.initialize_schema().unwrap();
    let settings = Settings {
        first_day_of_week: 1,
        show_week_numbers: week_numbers,
        ..Default::default()
    };
    // March starts on a Sunday, putting the 31st in a sixth week.
    let last = Local.with_ymd_and_hms(2026, 3, 31, 10, 0, 0).unwrap();
    let events: Vec<_> = (1..=5)
        .map(|i| Event::new(format!("Entry {i}"), last, last + Duration::minutes(30)).unwrap())
        .collect();
    let bounds = Rect::from_min_size(pos2(0., 0.), vec2(790., height));
    let frame = |input| {
        let mut action = MonthViewAction::None;
        let output = ctx.run(
            RawInput {
                screen_rect: Some(bounds),
                events: input,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    action = MonthView::show(
                        ui,
                        &mut last.date_naive(),
                        db,
                        events.clone(),
                        &settings,
                        &CalendarTheme::dark(),
                        &mut false,
                        &mut None,
                        &mut None,
                        &mut None,
                        &mut vec![],
                        &HashSet::new(),
                        None,
                        false,
                        None,
                    )
                    .action;
                });
            },
        );
        (output, action)
    };
    for _ in 0..4 {
        frame(vec![]);
    }
    let (output, _) = frame(vec![]);
    let labels: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|s| {
            let Shape::Text(t) = &s.shape else {
                return None;
            };
            let r = t.visual_bounding_rect();
            s.clip_rect
                .intersect(bounds)
                .contains_rect(r)
                .then_some((t.galley.text(), r))
        })
        .collect();
    assert!(
        labels.iter().any(|(label, _)| *label == "31"),
        "last week clipped"
    );
    let visible = labels
        .iter()
        .filter(|(label, _)| label.starts_with("Entry "))
        .count();
    let (more_label, more) = labels
        .iter()
        .find(|(label, _)| label.starts_with('+'))
        .expect("no overflow link");
    assert_eq!(*more_label, format!("+{} more", 5 - visible));
    let pos = more.center();
    let click = |pressed| Input::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    frame(vec![Input::PointerMoved(pos), click(true)]);
    let (_, action) = frame(vec![click(false)]);
    assert!(matches!(action, MonthViewAction::SwitchToDayView(day) if day==last.date_naive()));
}

#[test]
fn short_month_view_keeps_last_week_and_overflow_in_reach() {
    check_last_day(335., true);
}

#[test]
fn overflow_link_opens_day_view() {
    check_last_day(750., false);
}
