use super::*;
use crate::services::database::Database;
use chrono::{Duration, FixedOffset, TimeZone};

fn at(year: i32, month: u32, day: u32, hour: u32) -> DateTime<Local> {
    Local
        .with_ymd_and_hms(year, month, day, hour, 0, 0)
        .single()
        .unwrap()
}

fn database() -> Database {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    db
}

#[test]
fn an_excluded_slot_still_uses_one_of_the_counted_occurrences() {
    let db = database();
    let events = EventService::new(db.connection());
    let start = at(2026, 12, 1, 9);
    for (frequency, skipped, last) in [
        ("DAILY", at(2026, 12, 2, 9), at(2026, 12, 3, 9)),
        ("WEEKLY", at(2026, 12, 8, 9), at(2026, 12, 15, 9)),
        ("MONTHLY", at(2027, 1, 1, 9), at(2027, 2, 1, 9)),
        ("YEARLY", at(2027, 12, 1, 9), at(2028, 12, 1, 9)),
    ] {
        let mut event = Event::new("Series", start, start + Duration::hours(1)).unwrap();
        event.recurrence_rule = Some(format!("FREQ={frequency};COUNT=3"));
        event.recurrence_exceptions = Some(vec![skipped]);
        let instances = events
            .generate_occurrences(&event, start, at(2031, 12, 1, 9))
            .unwrap();
        assert_eq!(
            instances.iter().map(|e| e.start).collect::<Vec<_>>(),
            [start, last],
            "{frequency}"
        );
        assert!(events
            .generate_occurrences(&event, last + Duration::days(1), at(2031, 12, 1, 9))
            .unwrap()
            .is_empty());
    }
}

#[test]
fn overnight_events_overlap_the_next_day_but_end_exclusively() {
    let db = database();
    let events = EventService::new(db.connection());
    let start = at(2026, 12, 1, 23);
    let day = at(2026, 12, 2, 0);
    for recurrence in [None, Some("FREQ=DAILY;COUNT=2".to_string())] {
        for (name, hours) in [("Overnight", 3), ("Midnight", 1)] {
            let mut event = Event::new(name, start, start + Duration::hours(hours)).unwrap();
            event.recurrence_rule = recurrence.clone();
            events.create(event).unwrap();
        }
    }
    let result = events
        .expand_recurring_events(day, day + Duration::hours(1))
        .unwrap();
    assert_eq!(result.len(), 2);
    assert!(result
        .iter()
        .all(|e| e.title == "Overnight" && e.start == start));
    assert!(events
        .expand_recurring_events(day + Duration::hours(2), day + Duration::hours(3))
        .unwrap()
        .is_empty());
}

#[test]
fn stored_offsets_preserve_instants_for_timed_events_and_dates_for_all_day() {
    let db = database();
    let conn = db.connection();
    let events = EventService::new(conn);
    let start = at(2026, 12, 1, 10);
    let end = at(2026, 12, 1, 11);
    let offset = if start.offset().local_minus_utc() >= 0 {
        FixedOffset::west_opt(12 * 3600)
    } else {
        FixedOffset::east_opt(14 * 3600)
    }
    .unwrap();
    let id = events
        .create(Event::new("Timed", start, end).unwrap())
        .unwrap()
        .id
        .unwrap();
    conn.execute(
        "UPDATE events SET start_datetime=?1,end_datetime=?2 WHERE id=?3",
        rusqlite::params![
            start.with_timezone(&offset).to_rfc3339(),
            end.with_timezone(&offset).to_rfc3339(),
            id
        ],
    )
    .unwrap();
    let matches = events
        .find_by_date_range(start + Duration::minutes(10), end)
        .unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].start, start);

    let stamp = |day| {
        offset
            .with_ymd_and_hms(2026, 12, day, 0, 0, 0)
            .unwrap()
            .to_rfc3339()
    };
    conn.execute(
        "UPDATE events SET is_all_day=1, start_datetime=?1, end_datetime=?2,
          recurrence_exceptions=?3 WHERE id=?4",
        rusqlite::params![
            stamp(1),
            stamp(2),
            serde_json::to_string(&[stamp(3)]).unwrap(),
            id
        ],
    )
    .unwrap();
    // Reopening a calendar in another zone also runs the legacy migration.
    db.initialize_schema().unwrap();
    assert_eq!(
        conn.query_row("SELECT end_datetime FROM events WHERE id=?1", [id], |row| {
            row.get::<_, String>(0)
        })
        .unwrap(),
        stamp(2)
    );
    let event = events.get(id).unwrap().unwrap();
    assert_eq!(event.start, at(2026, 12, 1, 0));
    assert_eq!(event.end, at(2026, 12, 2, 0));
    assert_eq!(event.recurrence_exceptions, Some(vec![at(2026, 12, 3, 0)]));
    assert_eq!(
        events.events_for_day(start.date_naive()).unwrap(),
        vec![event]
    );
    assert!(events
        .events_for_day(at(2026, 12, 2, 0).date_naive())
        .unwrap()
        .is_empty());
}

#[test]
fn monthly_and_yearly_dates_stay_anchored_after_short_months_and_leap_years() {
    let db = database();
    let events = EventService::new(db.connection());
    for (rule, expected) in [
        (
            "MONTHLY",
            [at(2026, 1, 31, 9), at(2026, 3, 31, 9), at(2026, 5, 31, 9)],
        ),
        (
            "MONTHLY;BYMONTHDAY=-1",
            [at(2026, 1, 31, 9), at(2026, 2, 28, 9), at(2026, 3, 31, 9)],
        ),
        (
            "YEARLY",
            [at(2024, 2, 29, 9), at(2028, 2, 29, 9), at(2032, 2, 29, 9)],
        ),
        (
            "YEARLY",
            [at(2023, 5, 1, 9), at(2024, 5, 1, 9), at(2025, 5, 1, 9)],
        ),
        (
            "WEEKLY;BYDAY=WE,MO,WE",
            [at(2026, 3, 2, 9), at(2026, 3, 4, 9), at(2026, 3, 9, 9)],
        ),
    ] {
        let start = expected[0];
        let mut event = Event::new("Series", start, start + Duration::hours(1)).unwrap();
        event.recurrence_rule = Some(format!("FREQ={rule};COUNT=3"));
        let result = events
            .generate_occurrences(&event, start, at(2033, 1, 1, 0))
            .unwrap();
        assert_eq!(
            result.iter().map(|e| e.start).collect::<Vec<_>>(),
            expected,
            "{rule}"
        );
    }
}

#[test]
fn long_running_daily_series_keeps_the_wall_time_and_overlap_across_dst() {
    let db = database();
    let events = EventService::new(db.connection());
    let start = at(2000, 1, 1, 23);
    let mut event = Event::new("Night", start, start + Duration::hours(5)).unwrap();
    event.recurrence_rule = Some("FREQ=DAILY".into());
    for (month, day) in [(3, 8), (4, 5), (10, 4), (11, 1)] {
        let midnight = at(2026, month, day, 0);
        let result = events
            .generate_occurrences(&event, midnight, at(2026, month, day, 23))
            .unwrap();
        assert_eq!(result.len(), 2);
        assert_eq!(result[0].start, midnight - Duration::hours(1));
        assert_eq!(result[1].start, at(2026, month, day, 23));
        assert_eq!(result[0].end - result[0].start, Duration::hours(5));
    }
}

#[test]
fn distant_queries_match_expansion_from_the_original_calendar_date() {
    let db = database();
    let service = EventService::new(db.connection());
    for (rule, start, finish) in [
        (
            "WEEKLY;INTERVAL=2;BYDAY=WE,SA,SU",
            at(2012, 2, 29, 23),
            at(2012, 3, 1, 3),
        ),
        (
            "WEEKLY;INTERVAL=3;BYDAY=MO,FR;UNTIL=20240315",
            at(2012, 1, 2, 23),
            at(2012, 2, 1, 7),
        ),
        (
            "MONTHLY;INTERVAL=3;BYDAY=2TU,-1FR",
            at(2012, 1, 10, 9),
            at(2012, 1, 10, 10),
        ),
        ("MONTHLY", at(2012, 1, 31, 9), at(2012, 3, 5, 9)),
        ("YEARLY;INTERVAL=4", at(2012, 2, 29, 23), at(2012, 3, 1, 4)),
        ("YEARLY", at(2012, 12, 31, 23), at(2013, 1, 1, 5)),
    ] {
        let mut series = Event::new("Long running", start, finish).unwrap();
        series.recurrence_rule = Some(format!("FREQ={rule}"));
        series.recurrence_exceptions = Some(vec![at(2024, 3, 31, 0)]);
        let all = service
            .generate_occurrences(&series, start, at(2025, 1, 31, 0))
            .unwrap();
        for first in [
            at(2024, 1, 1, 0),
            at(2024, 3, 1, 0),
            at(2024, 4, 1, 0),
            at(2024, 10, 1, 0),
            at(2025, 1, 1, 0),
        ] {
            let last = first + Duration::days(29);
            let expected: Vec<_> = all
                .iter()
                .filter(|e| e.start <= last && e.end > first)
                .cloned()
                .collect();
            assert_eq!(
                service.generate_occurrences(&series, first, last).unwrap(),
                expected,
                "{rule} from {first}"
            );
        }
    }
}

#[test]
fn multi_day_series_can_start_in_a_previous_month_or_year() {
    let db = database();
    let service = EventService::new(db.connection());
    let start = at(2010, 12, 30, 0);
    let mut event = Event::new("Break", start, at(2011, 1, 4, 0)).unwrap();
    event.all_day = true;
    for rule in ["MONTHLY;INTERVAL=3", "YEARLY;INTERVAL=2"] {
        event.recurrence_rule = Some(format!("FREQ={rule}"));
        let events = service
            .generate_occurrences(&event, at(2025, 1, 1, 0), at(2025, 1, 3, 0))
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].start, at(2024, 12, 30, 0));
        assert_eq!(events[0].end, at(2025, 1, 4, 0));
    }
}

#[test]
fn large_intervals_stop_at_the_first_out_of_range_date() {
    let db = database();
    let events = EventService::new(db.connection());
    let start = at(2026, 1, 1, 9);
    let mut event = Event::new("Large", start, start + Duration::hours(1)).unwrap();
    for freq in ["DAILY", "WEEKLY", "MONTHLY", "YEARLY"] {
        event.recurrence_rule = Some(format!("FREQ={freq};INTERVAL={}", i64::MAX));
        assert_eq!(
            events
                .generate_occurrences(&event, start, at(2027, 1, 1, 0))
                .unwrap(),
            [event.clone()]
        );
    }
}
