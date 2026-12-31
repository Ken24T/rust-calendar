use super::*;
use crate::services::database::Database;
use chrono::TimeZone;

fn settings() -> Settings {
    Settings {
        show_sidebar: true,
        first_day_of_week: 1,
        first_day_of_work_week: 1,
        last_day_of_work_week: 5,
        ..Settings::default()
    }
}

fn noon() -> DateTime<Local> {
    Local
        .with_ymd_and_hms(2026, 12, 23, 12, 0, 0)
        .single()
        .unwrap()
}

#[test]
fn week_queries_span_the_first_and_last_displayed_days() {
    let selected = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
    let mut settings = settings();
    for start in 0..7 {
        settings.first_day_of_week = start;
        let full: Vec<_> = WeekKind::Full.dates(selected, &settings).collect();
        assert_eq!(full.len(), 7);
        assert_eq!(full[0].weekday().num_days_from_sunday(), u32::from(start));
        assert!(full.contains(&selected));
        assert!(full
            .windows(2)
            .all(|pair| pair[0].succ_opt() == Some(pair[1])));
        let week = Period::visible(ViewType::Week, selected, &settings).unwrap();
        assert_eq!(
            (week.start, week.end),
            date_bounds(full[0], full[6]).unwrap()
        );

        for first in 1..=5 {
            for last in first..=5 {
                settings.first_day_of_work_week = first;
                settings.last_day_of_work_week = last;
                let days: Vec<_> = WeekKind::Work.dates(selected, &settings).collect();
                assert_eq!(days.len(), usize::from(last - first + 1));
                assert!(days.windows(2).all(|pair| pair[0] < pair[1]));
                for date in &full {
                    let weekday = date.weekday().number_from_monday() as u8;
                    assert_eq!(days.contains(date), (first..=last).contains(&weekday));
                }
                let work = Period::visible(ViewType::WorkWeek, selected, &settings).unwrap();
                assert_eq!(
                    (work.start, work.end),
                    date_bounds(days[0], *days.last().unwrap()).unwrap()
                );
            }
        }
    }
}

#[test]
fn a_single_expansion_matches_separate_day_week_and_month_queries() {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    let service = EventService::new(db.connection());
    let now = noon();
    let day = now.date_naive();
    let mut series = Event::new(
        "Overnight",
        now - Duration::hours(13),
        now - Duration::hours(10),
    )
    .unwrap();
    series.recurrence_rule = Some("FREQ=DAILY;COUNT=30".into());
    service.create(series).unwrap();
    let midnight = date_bounds(day, day).unwrap().0;
    for (name, start, end) in [
        ("Ends at midnight", midnight - Duration::hours(1), midnight),
        (
            "Final second",
            midnight + Duration::days(1) - Duration::milliseconds(10),
            midnight + Duration::days(1),
        ),
        ("Later", now + Duration::hours(1), now + Duration::hours(2)),
    ] {
        service
            .create(Event::new(name, start, end).unwrap())
            .unwrap();
    }
    let agenda = service.events_for_day(day).unwrap();
    assert_eq!(agenda.len(), 4);
    for view in [
        ViewType::Day,
        ViewType::Week,
        ViewType::WorkWeek,
        ViewType::Month,
    ] {
        let mut calls = 0;
        let frame = FrameEvents::load(view, day, &settings(), now, |period| {
            calls += 1;
            service.expand_recurring_events(period.start, period.end)
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(frame.agenda, agenda);
        assert_eq!(frame.today_count, agenda.len());
        assert_eq!(frame.next, Some(("Later".to_string(), Duration::hours(1))));
        assert_eq!(frame.upcoming.len(), 10);
        let range = Period::visible(view, day, &settings()).unwrap();
        assert_eq!(
            frame.visible,
            service
                .expand_recurring_events(range.start, range.end)
                .unwrap()
        );
    }
}

#[test]
fn distant_navigation_keeps_queries_bounded_and_upcoming_relative_to_now() {
    let now = noon();
    let distant = NaiveDate::from_ymd_opt(2040, 2, 10).unwrap();
    let mut calls = 0;
    let frame = FrameEvents::load(ViewType::Month, distant, &settings(), now, |period| {
        calls += 1;
        assert!(period.end - period.start < Duration::days(32));
        let event_start = period.start + Duration::days(9);
        Ok(vec![Event::new(
            "Fixture",
            event_start,
            event_start + Duration::hours(1),
        )
        .unwrap()])
    })
    .unwrap();
    assert_eq!(calls, 2);
    assert_eq!(frame.visible[0].start.date_naive(), distant);
    assert_eq!(frame.upcoming.len(), 1);
    assert_eq!(frame.upcoming[0].start.year(), 2027);
    assert!(frame.next.is_none());
}

#[test]
fn selected_weekend_appears_in_agenda_only_and_edits_are_visible_next_frame() {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    let service = EventService::new(db.connection());
    let now = noon();
    let saturday = now + Duration::days(3);
    let load = || {
        FrameEvents::load(
            ViewType::WorkWeek,
            saturday.date_naive(),
            &settings(),
            now,
            |p| service.expand_recurring_events(p.start, p.end),
        )
        .unwrap()
    };
    assert!(load().agenda.is_empty());
    service
        .create(Event::new("Weekend", saturday, saturday + Duration::hours(1)).unwrap())
        .unwrap();
    let frame = load();
    assert!(frame.visible.is_empty());
    assert_eq!(frame.agenda.len(), 1);
    assert_eq!(frame.upcoming.len(), 1);
}
