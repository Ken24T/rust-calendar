//! Regression coverage for the calendar's all-day display rules.

use super::{
    day_view::DayView,
    palette::EventPalette,
    week_view::{WeekKind, WeekView},
};
use crate::models::{event::Event, settings::Settings};
use crate::services::{database::Database, event::EventService};
use crate::ui_egui::theme::CalendarTheme;
use chrono::{DateTime, Duration, Local, NaiveDate, TimeZone};
use egui::{Color32, Shape};

fn midnight(day: u32) -> DateTime<Local> {
    Local.with_ymd_and_hms(2026, 3, day, 0, 0, 0).unwrap()
}

fn all_day(title: &str, first: u32, exclusive_end: u32) -> Event {
    let mut event = Event::new(title, midnight(first), midnight(exclusive_end)).unwrap();
    event.all_day = true;
    event
}

fn calendar() -> &'static Database {
    let db = Box::leak(Box::new(Database::new(":memory:").unwrap()));
    db.initialize_schema().unwrap();
    db
}

#[test]
fn all_day_dim_changes_at_midnight_after_the_last_visible_day() {
    for first in [3, 5] {
        let mut event = all_day("Holiday", first, 6);
        event.color = Some("#2080F0".into());
        for now in [
            midnight(2),
            midnight(first),
            midnight(6) - Duration::seconds(1),
        ] {
            let colors = EventPalette::for_event(&event, now);
            assert!(!colors.is_past);
            assert_eq!(colors.background, Color32::from_rgb(32, 128, 240));
            assert_eq!(colors.text, Color32::WHITE);
        }
        let past = EventPalette::for_event(&event, midnight(6));
        assert!(past.is_past);
        assert!(past.background.a() < 255);
        assert!(past.text.a() < 255);
    }
}

#[test]
fn all_day_uses_the_whole_local_date_but_timed_events_use_the_end_time() {
    let now = midnight(4) + Duration::hours(14);
    let mut event = all_day("Imported", 3, 5);
    event.end = midnight(4) + Duration::hours(12);
    assert!(!EventPalette::for_event(&event, now).is_past);
    assert!(EventPalette::for_event(&event, midnight(5)).is_past);
    event.all_day = false;
    assert!(EventPalette::for_event(&event, now).is_past);
}

/// Render the real Day view without opening a desktop window. Only count
/// labels inside their scroll area's clip rectangle.
fn day_labels(
    db: &'static Database,
    mut date: NaiveDate,
    show_ribbon: bool,
    category: Option<&str>,
    synced_only: bool,
) -> Vec<String> {
    let settings = Settings {
        show_ribbon,
        ..Settings::default()
    };
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(800.0, 600.0),
        )),
        ..Default::default()
    };
    let output = egui::Context::default().run(input, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let events = EventService::new(db.connection())
                .events_for_day(date)
                .unwrap();
            DayView::show(
                ui,
                &mut date,
                db,
                events,
                &settings,
                &CalendarTheme::light(),
                &mut false,
                &mut None,
                &mut None,
                &mut None,
                &mut Vec::new(),
                &Default::default(),
                &mut None,
                category,
                synced_only,
                None,
            );
        });
    });
    output
        .shapes
        .into_iter()
        .filter_map(|clipped| match clipped.shape {
            Shape::Text(text) if clipped.clip_rect.intersects(text.visual_bounding_rect()) => {
                Some(text.galley.text().to_owned())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn day_ribbon_respects_filters_toggle_and_exclusive_ends() {
    let db = calendar();
    let service = EventService::new(db.connection());
    let date = midnight(4).date_naive();
    let mut holiday = all_day("Holiday", 4, 5);
    holiday.category = Some("Personal".into());
    service.create(holiday).unwrap();
    service.create(all_day("Trip", 3, 6)).unwrap();
    service.create(all_day("Yesterday", 3, 4)).unwrap();
    service
        .create(Event::new("Meeting", midnight(4), midnight(4) + Duration::hours(1)).unwrap())
        .unwrap();

    // The agenda and status bar must agree with the three visible events.
    assert_eq!(service.events_for_day(date).unwrap().len(), 3);
    let labels = day_labels(db, date, true, None, false);
    for title in ["All day", "Holiday", "Trip", "Meeting"] {
        assert_eq!(
            labels.iter().filter(|text| *text == title).count(),
            1,
            "{labels:?}"
        );
    }
    assert!(!labels.iter().any(|text| text == "Yesterday"));
    let hidden = day_labels(db, date, false, None, false);
    assert!(!hidden
        .iter()
        .any(|text| matches!(text.as_str(), "All day" | "Holiday" | "Trip")));
    assert!(hidden.iter().any(|text| text == "Meeting"));
    let personal = day_labels(db, date, true, Some("Personal"), false);
    assert!(personal.iter().any(|text| text == "Holiday"));
    assert!(!personal.iter().any(|text| text == "Trip"));
    assert!(!day_labels(db, date, true, None, true)
        .iter()
        .any(|text| text == "All day"));
}

#[test]
fn busy_ribbon_leaves_room_for_the_time_grid() {
    let db = calendar();
    let service = EventService::new(db.connection());
    for n in 0..30 {
        service
            .create(all_day(&format!("Holiday {n}"), 4, 5))
            .unwrap();
    }
    let labels = day_labels(db, midnight(4).date_naive(), true, None, false);
    let visible = labels
        .iter()
        .filter(|text| text.starts_with("Holiday"))
        .count();
    assert!((1..30).contains(&visible));
    assert!(labels.iter().any(|text| text == "00:00"));
}

#[test]
fn week_ribbons_split_overlaps_and_reuse_a_row_after_midnight() {
    let dates = [16, 17, 18].map(|day| midnight(day).date_naive());
    let events = [
        all_day("Event A", 16, 18),
        all_day("Event B", 17, 18),
        all_day("Event C", 18, 19),
    ];
    let lanes = super::week_view::ribbon_lanes(&dates, &events);
    assert_eq!(lanes.len(), 2);
    let [a, b, c] = events.each_ref().map(Some);
    assert_eq!(lanes[0], [a, a, c]);
    assert_eq!(lanes[1], [None, b, None]);
}

#[test]
fn empty_days_keep_week_ribbons_under_the_correct_date() {
    let db = calendar();
    let events = [all_day("Holiday", 4, 5)]; // Wednesday after two empty columns
    let settings = Settings {
        first_day_of_week: 1,
        show_ribbon: true,
        ..Settings::default()
    };
    for kind in [WeekKind::Full, WeekKind::Work] {
        let output = egui::Context::default().run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1024.0, 700.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    WeekView {
                        kind,
                        date: midnight(4).date_naive(),
                        database: db,
                        settings: &settings,
                        theme: &CalendarTheme::light(),
                        show_ribbon: true,
                        category_filter: None,
                        synced_only: false,
                        synced_source_id: None,
                        show_event_dialog: &mut false,
                        event_dialog_date: &mut None,
                        event_dialog_time: &mut None,
                        event_dialog_recurrence: &mut None,
                        countdown_requests: &mut Vec::new(),
                        active_countdown_events: &Default::default(),
                        focus_request: &mut None,
                    }
                    .show(ui, events.to_vec());
                });
            },
        );
        let centre = |title: &str| {
            output
                .shapes
                .iter()
                .find_map(|clipped| match &clipped.shape {
                    Shape::Text(text) if text.galley.text() == title => {
                        Some(text.visual_bounding_rect().center().x)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let half_column = (centre("Thursday") - centre("Wednesday")) / 2.0;
        assert!((centre("Holiday") - centre("Wednesday")).abs() < half_column);
    }
}

#[test]
fn recurring_all_day_span_covers_the_second_day_but_excludes_the_end() {
    let db = calendar();
    let mut event = all_day("Festival", 1, 3);
    event.recurrence_rule = Some("FREQ=WEEKLY;COUNT=2".into());
    let service = EventService::new(db.connection());
    service.create(event).unwrap();
    let second_day = service.events_for_day(midnight(9).date_naive()).unwrap();
    assert_eq!(second_day.len(), 1);
    assert_eq!(second_day[0].start, midnight(8));
    assert_eq!(second_day[0].end, midnight(10));
    for day in [8, 9, 10] {
        let labels = day_labels(db, midnight(day).date_naive(), true, None, false);
        assert_eq!(
            labels.iter().any(|text| text == "Festival"),
            day < 10,
            "{day}: {labels:?}"
        );
    }
}

#[test]
fn day_view_labels_the_overnight_segment_after_midnight() {
    let db = calendar();
    let service = EventService::new(db.connection());
    let start = midnight(4) - Duration::hours(1);
    for (title, end) in [
        ("Overnight", midnight(4) + Duration::hours(2)),
        ("Evening", midnight(4)),
    ] {
        let mut event = Event::new(title, start, end).unwrap();
        event.recurrence_rule = Some("FREQ=DAILY;COUNT=2".into());
        service.create(event).unwrap();
    }
    let labels = day_labels(db, midnight(4).date_naive(), true, None, false);
    assert_eq!(labels.iter().filter(|s| *s == "Overnight").count(), 1);
    assert!(!labels.iter().any(|s| s == "Evening"));
}
