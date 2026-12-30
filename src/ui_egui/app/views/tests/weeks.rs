//! Exercise both week views through the whole calendar window.
use super::*;
use crate::models::event::Event;
use chrono::{Datelike, Duration, Local, NaiveTime};

// The status bar always shows the selected date's ISO week independently
// of the optional week number beside the first column.
fn calendar_labels(
    ctx: &Context,
    app: &mut CalendarApp,
    width: f32,
    scale: f32,
) -> Vec<(String, Rect)> {
    let mut visible = labels_at_scale(ctx, app, width, 525., scale);
    visible.retain(|(_, rect)| rect.bottom() < 525. - 24.);
    visible
}

#[test]
fn week_headers_fit_and_stay_aligned_with_their_dates() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    app.current_view = ViewType::Week;
    app.settings.sidebar_width = 300.;
    app.settings.show_week_numbers = true;
    for (width, first, format, names, dates) in [
        (
            640.,
            0,
            "DD/MM/YYYY",
            ["Sun", "Wed", "Sat"],
            ["24/05", "27/05", "30/05"],
        ),
        (
            640.,
            1,
            "YYYY-MM-DD",
            ["Mon", "Thu", "Sun"],
            ["05/25", "05/28", "05/31"],
        ),
        (
            1280.,
            1,
            "YYYY-MM-DD",
            ["Monday", "Thursday", "Sunday"],
            ["2026/05/25", "2026/05/28", "2026/05/31"],
        ),
    ] {
        app.settings.first_day_of_week = first;
        app.settings.date_format = format.into();
        let visible = labels(&ctx, &mut app, width, 400.);
        let find = |label: &str| {
            visible
                .iter()
                .find(|(t, _)| t == label)
                .unwrap_or_else(|| panic!("{label} missing at {width}"))
                .1
        };
        for (name, date) in names.into_iter().zip(dates) {
            let day = find(name);
            let number = find(date);
            assert!(
                (day.center().x - number.center().x).abs() < 2.,
                "{day:?} {number:?}"
            );
            assert!(day.bottom() < number.top());
            assert!((number.center().y - find(dates[0]).center().y).abs() < 1.);
        }
    }
}

#[test]
fn scaled_week_headers_keep_dates_aligned_across_new_year() {
    for scale in [1., 1.25, 1.5, 2.] {
        let ctx = Context::default();
        let mut app = calendar(&ctx);
        app.settings.sidebar_width = 300.;
        app.settings.show_week_numbers = true;
        app.settings.date_format = "YYYY-MM-DD".into();
        app.current_date = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        // Sunday is in ISO week 52. Monday is already in week 1 of 2025.
        for (view, first, count, week) in [
            (ViewType::Week, 29, 7, "W52"),
            (ViewType::WorkWeek, 30, 5, "W1"),
        ] {
            app.current_view = view;
            for width in [640., 1280.] {
                let visible = calendar_labels(&ctx, &mut app, width, scale);
                let find = |label: &str| {
                    visible
                        .iter()
                        .find(|(s, _)| s == label)
                        .unwrap_or_else(|| {
                            panic!("{label} clipped in {view:?} at {width}, scale {scale}")
                        })
                        .1
                };
                let compact = view == ViewType::Week && width == 640.;
                let start = NaiveDate::from_ymd_opt(2024, 12, first).unwrap();
                let mut previous_x = find(week).center().x;
                let mut row_y = None;
                for i in 0..count {
                    let day = start + Duration::days(i);
                    let name = find(&day.format(if compact { "%a" } else { "%A" }).to_string());
                    let date = find(
                        &day.format(if compact { "%m/%d" } else { "%Y/%m/%d" })
                            .to_string(),
                    );
                    assert!(name.bottom() < date.top());
                    assert!(
                        (name.center().x - date.center().x).abs() < 2.,
                        "{name:?} {date:?}"
                    );
                    assert!(date.left() > previous_x);
                    previous_x = date.right();
                    let y = date.center().y;
                    assert!((y - *row_y.get_or_insert(y)).abs() < 1.);
                }
            }
        }
    }
}

#[test]
fn work_week_handles_partial_and_single_day_ranges_without_week_numbers() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    app.current_view = ViewType::WorkWeek;
    app.current_date = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
    app.settings.first_day_of_week = 3;
    app.settings.first_day_of_work_week = 2;
    app.settings.date_format = "DD/MM/YYYY".into();
    app.settings.show_week_numbers = false;
    app.settings.show_sidebar = false;
    for (last, dates) in [(4, &["01/01", "02/01", "07/01"][..]), (2, &["07/01"][..])] {
        app.settings.last_day_of_work_week = last;
        let visible = calendar_labels(&ctx, &mut app, 640., 1.25);
        let mut headers: Vec<_> = visible.iter().filter(|(s, _)| s.contains('/')).collect();
        headers.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        assert_eq!(
            headers.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            dates
        );
        assert!(!visible
            .iter()
            .any(|(s, _)| matches!(s.as_str(), "W1" | "W2")));
    }
}

fn work_week(ctx: &Context) -> CalendarApp {
    let mut app = calendar(ctx);
    app.current_view = ViewType::WorkWeek;
    app.settings.show_sidebar = false;
    app.show_ribbon = true;
    app.settings.show_ribbon = true;
    app.settings.first_day_of_week = 3; // Wednesday to Tuesday includes a hidden weekend.
    assert_eq!(app.current_date.weekday(), chrono::Weekday::Sat);
    app
}

fn add_all_day(app: &CalendarApp, title: &str, start: i64, end: i64) {
    let midnight = |days| {
        (app.current_date + Duration::days(days))
            .and_time(NaiveTime::MIN)
            .and_local_timezone(Local)
            .unwrap()
    };
    let mut event = Event::new(title, midnight(start), midnight(end)).unwrap();
    event.all_day = true;
    app.context.event_service().create(event).unwrap();
}

#[test]
fn hidden_weekend_events_do_not_reserve_empty_work_week_ribbons() {
    let ctx = Context::default();
    let mut app = work_week(&ctx);
    let grid_top = |app: &mut CalendarApp| {
        labels(&ctx, app, 960., 650.)
            .into_iter()
            .find(|(s, _)| s == "00:00")
            .unwrap()
            .1
            .top()
    };
    let before = grid_top(&mut app);
    add_all_day(&app, "Saturday only", 0, 1);
    assert_eq!(grid_top(&mut app), before);
    app.current_view = ViewType::Week;
    assert!(grid_top(&mut app) > before);
    app.show_ribbon = false;
    assert_eq!(grid_top(&mut app), before);
}

#[test]
fn ribbons_can_share_a_row_when_the_only_overlap_is_hidden() {
    let ctx = Context::default();
    let mut app = work_week(&ctx);
    add_all_day(&app, "Trip", -1, 2); // Friday through Sunday
    add_all_day(&app, "Leave", 0, 3); // Saturday through Monday
    let visible = labels(&ctx, &mut app, 960., 650.);
    let centre = |name: &str| visible.iter().find(|(s, _)| s == name).unwrap().1.center();
    assert!((centre("Trip").x - centre("Friday").x).abs() < 10.);
    assert!((centre("Leave").x - centre("Monday").x).abs() < 10.);
    assert!((centre("Trip").y - centre("Leave").y).abs() < 1.);
    app.current_view = ViewType::Week;
    let visible = labels(&ctx, &mut app, 960., 650.);
    let row = |name: &str| {
        visible
            .iter()
            .find(|(s, _)| s == name)
            .unwrap()
            .1
            .center()
            .y
    };
    assert!(row("Trip") < row("Leave"));
}

#[test]
fn timed_booking_uses_the_ribbon_across_new_year_and_keeps_its_times() {
    use chrono::TimeZone;
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    app.settings.show_sidebar = false;
    app.settings.first_day_of_week = 1;
    app.settings.time_format = "12h".into();
    app.show_ribbon = true;
    app.settings.show_ribbon = true;
    let start = Local.with_ymd_and_hms(2027, 12, 24, 15, 0, 0).unwrap();
    let end = Local.with_ymd_and_hms(2028, 1, 1, 11, 0, 0).unwrap();
    let service = app.context.event_service();
    service
        .create(Event::new("Trip", start, end).unwrap())
        .unwrap();
    let within = NaiveDate::from_ymd_opt(2027, 12, 29).unwrap();

    for (view, date, columns, endpoint) in [
        (ViewType::Week, start.date_naive(), 3, "3:00 pm"),
        (ViewType::Week, within, 6, "11:00 am"),
        (ViewType::WorkWeek, within, 5, ""),
        (
            ViewType::Day,
            within,
            1,
            "24 Dec 2027, 3:00 pm – 1 Jan 2028, 11:00 am",
        ),
    ] {
        app.current_view = view;
        app.current_date = date;
        let visible = labels(&ctx, &mut app, 1440., 650.);
        let top = visible.iter().find(|(s, _)| s == "00:00").unwrap().1.top();
        let trip: Vec<_> = visible.iter().filter(|(s, _)| s.contains("Trip")).collect();
        assert_eq!(trip.len(), columns, "{view:?} {date} {trip:?}");
        assert!(trip.iter().all(|(_, r)| r.bottom() < top), "{trip:?}");
        assert!(trip.iter().any(|(s, _)| s.contains(endpoint)), "{trip:?}");
    }

    app.settings.time_format = "24h".into();
    let shown = labels(&ctx, &mut app, 1200., 650.);
    assert!(shown
        .iter()
        .any(|(s, _)| s.contains("24 Dec 2027, 15:00 – 1 Jan 2028, 11:00")));
    app.settings.show_ribbon = false;
    app.show_ribbon = false;
    for view in [ViewType::Day, ViewType::Week, ViewType::WorkWeek] {
        app.current_view = view;
        let hidden = labels(&ctx, &mut app, 1440., 650.);
        assert!(
            hidden.iter().any(|(s, _)| s == "Trip"),
            "{view:?} missing from grid"
        );
        assert!(!hidden
            .iter()
            .any(|(s, _)| s.contains("Trip") && s.contains("15:00")));
    }
    let saved = app.context.event_service().events_for_day(within).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(
        (saved[0].start, saved[0].end, saved[0].all_day),
        (start, end, false)
    );
}
