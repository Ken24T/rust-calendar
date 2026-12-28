//! Exercise the whole window: a wide toolbar must not enlarge the calendar below it.
use super::super::{windowing::WindowBackend, CalendarApp, ViewType};
use crate::services::database::Database;
use chrono::NaiveDate;
use egui::{vec2, Context, Event as Input, FullOutput, Pos2, RawInput, Rect, Shape};

mod gestures;

fn calendar(ctx: &Context) -> CalendarApp {
    let db = Box::leak(Box::new(Database::new(":memory:").unwrap()));
    db.initialize_schema().unwrap();
    let mut app = CalendarApp::load_ui(ctx, db, WindowBackend::Wayland).unwrap();
    app.settings.show_sidebar = true;
    app.current_view = ViewType::Month;
    // Six weeks with a Sunday start. The 30th is in the final column.
    app.current_date = NaiveDate::from_ymd_opt(2026, 5, 30).unwrap();
    app.settings.first_day_of_week = 0;
    app
}

fn frame(ctx: &Context, app: &mut CalendarApp, bounds: Rect, events: Vec<Input>) -> FullOutput {
    let mut input = RawInput {
        screen_rect: Some(bounds),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(1.25);
    ctx.run(input, |ctx| app.render_calendar_window(ctx))
}

fn labels(ctx: &Context, app: &mut CalendarApp, width: f32, height: f32) -> Vec<(String, Rect)> {
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
    // Wait for the panels and popups to settle after a resize or click.
    for _ in 0..3 {
        frame(ctx, app, bounds, vec![]);
    }
    frame(ctx, app, bounds, vec![])
        .shapes
        .into_iter()
        .filter_map(|shape| {
            let Shape::Text(text) = shape.shape else {
                return None;
            };
            let rect = text.visual_bounding_rect();
            let clip = shape.clip_rect.intersect(bounds);
            clip.contains_rect(rect)
                .then(|| (text.galley.text().to_owned(), rect))
        })
        .collect()
}

#[test]
fn narrow_month_keeps_filters_and_every_column_inside_the_calendar() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    for (width, height, sidebar, right) in [
        (784., 525., 180., false),
        (640., 400., 300., true),
        (1024., 576., 240., false),
        (1280., 720., 300., true),
    ] {
        app.settings.sidebar_width = sidebar;
        app.settings.my_day_position_right = right;
        app.settings.show_week_numbers = right;
        let visible = labels(&ctx, &mut app, width, height);
        let find = |title: &str| {
            visible
                .iter()
                .find(|(text, _)| text == title)
                .unwrap_or_else(|| panic!("{title} clipped at {width}×{height}"))
        };
        for title in [
            "Sun",
            "Mon",
            "Tue",
            "Wed",
            "Thu",
            "Fri",
            "Sat",
            "Today",
            "Work Week",
            "All synced",
        ] {
            find(title);
        }
        let sat = find("Sat").1.center();
        let column_width = sat.x - find("Fri").1.center().x;
        assert!(
            visible.iter().any(|(text, r)| text == "30"
                && r.center().y > sat.y
                && (r.center().x - sat.x).abs() < column_width / 2.),
            "last Saturday at {width}"
        );
        assert!(
            visible.iter().any(|(text, r)| text == "31"
                && r.center().y > sat.y
                && (r.center().x - find("Sun").1.center().x).abs() < column_width / 2.),
            "sixth row at {width}"
        );
        assert_eq!(app.settings.sidebar_width, sidebar);
    }
}

fn add_calendar(app: &CalendarApp, name: &str) {
    app.context
        .database()
        .connection()
        .execute(
            "INSERT INTO calendar_sources (id, name, ics_url) VALUES (1, ?1, '')",
            [name],
        )
        .unwrap();
}

#[test]
fn small_window_accepts_clicks_on_calendar_filter_and_last_day_column() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    app.settings.sidebar_width = 300.;
    app.settings.current_view = "Day".into();
    add_calendar(&app, "Garden days");
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(640., 400.));
    let click = |app: &mut CalendarApp, label: &str| {
        // The mini calendar also shows dates. Pick the one furthest right.
        let pos = labels(&ctx, app, bounds.width(), bounds.height())
            .into_iter()
            .filter(|(text, _)| text == label)
            .map(|(_, r)| r.center())
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .unwrap_or_else(|| panic!("{label} is outside the visible window"));
        let pointer = |pressed| Input::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &ctx,
            app,
            bounds,
            vec![Input::PointerMoved(pos), pointer(true)],
        );
        frame(&ctx, app, bounds, vec![pointer(false)]);
    };
    click(&mut app, "All synced");
    click(&mut app, "Garden days");
    assert_eq!(app.selected_synced_source_id, Some(1));
    click(&mut app, "23");
    assert_eq!(
        app.current_date,
        NaiveDate::from_ymd_opt(2026, 5, 23).unwrap()
    );
    assert_eq!(app.current_view, ViewType::Day);
}

#[test]
fn selecting_a_long_source_does_not_resize_the_grid() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    add_calendar(&app, &"Shared appointments and birthdays ".repeat(8));
    for width in [640., 784., 920., 1200.] {
        let mut saturday = |source| {
            app.selected_synced_source_id = source;
            let visible = labels(&ctx, &mut app, width, 400.);
            assert_eq!(app.selected_synced_source_id, source);
            visible
                .iter()
                .find(|(text, _)| text == "Sat")
                .expect("Saturday clipped")
                .1
                .center()
        };
        assert_eq!(saturday(None), saturday(Some(1)), "width {width}");
    }
}

#[test]
fn status_text_does_not_overlap_on_scaled_displays() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    let start = chrono::Local::now() + chrono::Duration::days(1);
    let event = crate::models::event::Event::new(
        "Upcoming conference with a long title",
        start,
        start + chrono::Duration::hours(1),
    )
    .unwrap();
    app.context.event_service().create(event).unwrap();
    app.calendar_sync_status_message = Some("⚠ Calendar sync: 0 succeeded, 2 failed".into());
    app.calendar_sync_status_is_error = true;
    app.calendar_sync_next_due_in = Some(std::time::Duration::from_secs(5400));
    for width in [640., 784., 1024., 1280., 1600.] {
        let mut row: Vec<_> = labels(&ctx, &mut app, width, 525.)
            .into_iter()
            .filter(|(_, r)| r.center().y > 501.)
            .collect();
        row.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
        for expected in ["May", "today", "Saved"] {
            assert!(
                row.iter().any(|(text, _)| text.contains(expected)),
                "{expected} at {width}: {row:?}"
            );
        }
        assert!(row.iter().any(|(text, _)| text.contains("sync")), "{row:?}");
        if width >= 1280.0 {
            assert!(
                row.iter()
                    .any(|(text, _)| text.contains("Upcoming conference")),
                "{row:?}"
            );
            assert!(
                row.iter().any(|(text, _)| text.contains("Ctrl+N")),
                "{row:?}"
            );
        }
        for pair in row.windows(2) {
            assert!(
                !pair[0].1.intersects(pair[1].1),
                "overlap at {width}: {pair:?}"
            );
        }
    }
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
