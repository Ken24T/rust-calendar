//! Whole-window calendar tests and shared input helpers.
use super::super::{windowing::WindowBackend, CalendarApp, ViewType};
use crate::services::database::Database;
use chrono::NaiveDate;
use egui::{vec2, Context, Event as Input, FullOutput, PointerButton, Pos2, RawInput, Rect, Shape};

mod gestures;
mod month_templates;
mod weeks;

fn calendar(ctx: &Context) -> CalendarApp {
    calendar_with_database(ctx, Database::new(":memory:").unwrap())
}

fn calendar_with_database(ctx: &Context, db: Database) -> CalendarApp {
    let db = Box::leak(Box::new(db));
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
    frame_at_scale(ctx, app, bounds, events, 1.25)
}

fn frame_at_scale(
    ctx: &Context,
    app: &mut CalendarApp,
    bounds: Rect,
    events: Vec<Input>,
    scale: f32,
) -> FullOutput {
    let mut input = RawInput {
        screen_rect: Some(bounds),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    ctx.run(input, |ctx| app.render_calendar_window(ctx))
}

fn labels(ctx: &Context, app: &mut CalendarApp, width: f32, height: f32) -> Vec<(String, Rect)> {
    labels_at_scale(ctx, app, width, height, 1.25)
}

fn labels_at_scale(
    ctx: &Context,
    app: &mut CalendarApp,
    width: f32,
    height: f32,
    scale: f32,
) -> Vec<(String, Rect)> {
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
    // Wait for the panels and popups to settle after a resize or click.
    for _ in 0..3 {
        frame_at_scale(ctx, app, bounds, vec![], scale);
    }
    frame_at_scale(ctx, app, bounds, vec![], scale)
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
fn calendar_heading_shows_only_the_month_and_year_in_every_view() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    app.settings.show_sidebar = false;
    for view in [
        ViewType::Day,
        ViewType::Week,
        ViewType::WorkWeek,
        ViewType::Month,
    ] {
        app.current_view = view;
        let visible = labels(&ctx, &mut app, 1024., 720.);
        assert!(visible.iter().any(|(text, _)| text == "May 2026"));
        assert!(!visible.iter().any(|(text, _)| text.contains("View - ")));
    }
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

fn click_label(
    ctx: &Context,
    app: &mut CalendarApp,
    bounds: Rect,
    label: &str,
    button: PointerButton,
) {
    // The mini calendar also shows dates. Pick the one furthest right.
    let pos = labels(ctx, app, bounds.width(), bounds.height())
        .into_iter()
        .filter(|(text, _)| text == label)
        .map(|(_, r)| r.center())
        .max_by(|a, b| a.x.total_cmp(&b.x))
        .unwrap_or_else(|| panic!("{label} is outside the visible window"));
    click_at(ctx, app, bounds, pos, button);
}

fn click_at(ctx: &Context, app: &mut CalendarApp, bounds: Rect, pos: Pos2, button: PointerButton) {
    let pointer = |pressed| Input::PointerButton {
        pos,
        pressed,
        button,
        modifiers: egui::Modifiers::NONE,
    };
    frame(
        ctx,
        app,
        bounds,
        vec![Input::PointerMoved(pos), pointer(true)],
    );
    frame(ctx, app, bounds, vec![pointer(false)]);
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
        click_label(&ctx, app, bounds, label, PointerButton::Primary);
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
fn status_text_is_larger_than_small_print_and_smaller_than_menus() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1280., 525.));
    for zoom in [0.8, 1.0, 1.35, 1.5] {
        ctx.set_zoom_factor(zoom);
        frame(&ctx, &mut app, bounds, vec![]);
        let output = frame(&ctx, &mut app, bounds, vec![]);
        let small = egui::TextStyle::Small.resolve(&ctx.style()).size;
        let mut menu = None;
        let mut sizes = Vec::new();
        for shape in output.shapes {
            if let Shape::Text(text) = shape.shape {
                let size = text.galley.job.sections[0].format.font_id.size;
                if text.galley.text() == "File" {
                    menu = Some(size);
                } else if text.visual_bounding_rect().center().y > bounds.bottom() - 24. {
                    sizes.push(size);
                }
            }
        }
        assert!(sizes.len() >= 7);
        let menu = menu.expect("File menu");
        assert!(
            sizes.iter().all(|&size| small < size && size < menu),
            "{sizes:?}"
        );
    }
}

#[test]
fn sidebar_event_details_match_the_status_bar_at_live_zoom() {
    use crate::models::event::Event;
    use chrono::{Duration, Local};

    let ctx = Context::default();
    let mut app = calendar(&ctx);
    let now = Local::now();
    app.current_date = now.date_naive();
    let (start, end) =
        crate::services::event::recurrence::date_bounds(app.current_date, app.current_date)
            .unwrap();
    let events = app.context.event_service();
    for i in 1..=6 {
        let mut today = Event::new(format!("Visit {i}"), start, end).unwrap();
        today.all_day = true;
        events.create(today).unwrap();
    }
    let long_title = "A long workshop title that must fit on just one line in the sidebar";
    for day in 1..=10 {
        let start = now + Duration::days(day);
        let title = if day == 1 {
            long_title.to_owned()
        } else {
            format!("Meeting {day}")
        };
        events
            .create(Event::new(title, start, start + Duration::hours(1)).unwrap())
            .unwrap();
    }
    let when = (now + Duration::days(1)).format("%b %d, %H:%M").to_string();
    let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1280., 840.));
    for (zoom, scale, width, right) in [
        (0.8, 1.25, 150., false),
        (1., 2., 300., true),
        (1.2, 1., 180., false),
        (1.5, 1.25, 150., true),
    ] {
        app.settings.sidebar_width = width;
        app.settings.my_day_position_right = right;
        ctx.set_zoom_factor(zoom);
        frame_at_scale(&ctx, &mut app, bounds, vec![], scale);
        let output = frame_at_scale(&ctx, &mut app, bounds, vec![], scale);
        let text = |label: &str| {
            output
                .shapes
                .iter()
                .find_map(|shape| {
                    let Shape::Text(text) = &shape.shape else {
                        return None;
                    };
                    let rect = text.visual_bounding_rect();
                    let x = if right {
                        bounds.right() - rect.center().x
                    } else {
                        rect.center().x
                    };
                    (text.galley.text() == label
                        && (x < width || rect.top() > bounds.bottom() - 24.)
                        && shape.clip_rect.contains_rect(rect))
                    .then_some(&text.galley)
                })
                .unwrap_or_else(|| panic!("{label} clipped at zoom {zoom}, scale {scale}"))
        };
        let size = |label: &str| text(label).job.sections[0].format.font_id.size;
        let status = size(&format!("{:.0}%", zoom * 100.));
        for label in [
            "Visit 1",
            "All day",
            "...and 1 more",
            long_title,
            &when,
            "Meeting 10",
        ] {
            assert_eq!(size(label), status, "{label} at zoom {zoom}");
        }
        assert!(text(long_title).elided);
        assert!(!text(&when).elided);
        assert!(size("📆 Upcoming Events") > status);
    }
}

#[test]
fn status_bar_tracks_live_calendar_zoom_on_scaled_displays() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    app.current_view = ViewType::WorkWeek;
    app.settings.countdown_scale_percent = 125;
    // A settings preview changes the live zoom before Save. Cancel restores it.
    for percent in [100, 105, 130, 135, 150, 80, 100] {
        let zoom = percent as f32 / 100.;
        ctx.set_zoom_factor(zoom);
        let expected = format!("{percent}%");
        for (width, scale) in [(640., 1.25), (1024., 2.), (1541., 1.)] {
            let visible = labels_at_scale(&ctx, &mut app, width / zoom, 400., scale);
            let mut row: Vec<_> = visible
                .iter()
                .filter(|(_, rect)| rect.center().y > 376.)
                .collect();
            row.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
            assert_eq!(row.last().unwrap().0, expected, "{width}: {row:?}");
            for label in ["May", "today", "Saved"] {
                assert!(row.iter().any(|(text, _)| text.contains(label)), "{row:?}");
            }
            if width == 640. && percent == 150 {
                assert!(!row.iter().any(|(text, _)| text.ends_with("in view")));
                assert!(row.iter().any(|(text, _)| text.contains("Sync idle")));
            }
            for pair in row.windows(2) {
                assert!(!pair[0].1.intersects(pair[1].1), "{pair:?}");
            }
        }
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
        for expected in ["May", "today", "Saved", "100%"] {
            assert!(
                row.iter().any(|(text, _)| text.contains(expected)),
                "{expected} at {width}: {row:?}"
            );
        }
        assert!(row.iter().any(|(text, _)| text.contains("sync")), "{row:?}");
        for hint in ["Ctrl+N", "D/W/M", "Arrows", "Esc: Close"] {
            assert!(!row.iter().any(|(text, _)| text.contains(hint)), "{row:?}");
        }
        if width >= 1280.0 {
            assert!(
                row.iter()
                    .any(|(text, _)| text.contains("Upcoming conference")),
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
fn status_bar_shows_the_close_hint_only_while_a_dialog_is_open() {
    let ctx = Context::default();
    let mut app = calendar(&ctx);
    for open in [true, false] {
        app.show_event_dialog = open;
        let visible = labels(&ctx, &mut app, 1280., 525.);
        assert_eq!(
            visible
                .iter()
                .any(|(text, rect)| text == "Esc: Close" && rect.center().y > 501.),
            open
        );
    }
}
