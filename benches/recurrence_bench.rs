//! Measure the same SQLite lookup and recurrence expansion used by calendar views.
use chrono::{Duration, Local, TimeZone};
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use rust_calendar::models::event::Event;
use rust_calendar::services::{database::Database, event::EventService};
use std::hint::black_box;

fn expand_series(c: &mut Criterion) {
    // Four weeks always contain 28 daily and two fortnightly occurrences.
    // Both quarterly series have their January occurrence on the first.
    let start = Local.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap();
    let end = Local.with_ymd_and_hms(2026, 1, 28, 23, 59, 59).unwrap();
    let mut group = c.benchmark_group("expand_four_weeks");
    for (name, rule, expected) in [
        ("daily", "FREQ=DAILY", 28),
        ("fortnightly", "FREQ=WEEKLY;INTERVAL=2", 2),
        ("quarterly", "FREQ=MONTHLY;INTERVAL=3", 1),
    ] {
        for year in [2026, 2016] {
            let db = Database::new(":memory:").unwrap();
            db.initialize_schema().unwrap();
            let service = EventService::new(db.connection());
            let first = Local.with_ymd_and_hms(year, 1, 1, 9, 0, 0).unwrap();
            let mut event = Event::new(name, first, first + Duration::hours(1)).unwrap();
            event.recurrence_rule = Some(rule.into());
            service.create(event).unwrap();

            let expand = || {
                service
                    .expand_recurring_events(black_box(start), black_box(end))
                    .unwrap()
            };
            assert_eq!(expand().len(), expected, "{name} starting in {year}");
            group.bench_function(BenchmarkId::new(name, year), |b| b.iter(expand));
        }
    }
    group.finish();
}

criterion_group!(benches, expand_series);
criterion_main!(benches);
