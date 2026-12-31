use crate::models::event::Event;
use chrono::{DateTime, Duration, Local, NaiveDate};

use super::parser::parse_interval;
use super::utils::{push_if_in_range, resolve_local_datetime};

pub(super) fn generate(
    event: &Event,
    rrule: &str,
    range_start: DateTime<Local>,
    range_end: DateTime<Local>,
    duration: Duration,
    max_count: Option<usize>,
    until_date: Option<NaiveDate>,
) -> Vec<Event> {
    let mut occurrences = Vec::new();
    let interval = parse_interval(rrule, 1);
    // Skip old slots without losing COUNT or a span already in progress.
    // Leave one extra day for a UTC offset change during a timed event.
    let elapsed = (range_start.date_naive() - event.start.date_naive()).num_days();
    let span = (event.end.date_naive() - event.start.date_naive()).num_days();
    let mut index = ((elapsed - span - 1).max(0) / interval) as usize;
    let mut date = event.start.date_naive() + Duration::days(index as i64 * interval);

    while date <= range_end.date_naive()
        && max_count.is_none_or(|count| index < count)
        && until_date.is_none_or(|until| date <= until)
    {
        // Always anchor to the original wall time, even after a DST gap.
        let start = if index == 0 {
            Some(event.start)
        } else {
            resolve_local_datetime(date, event.start.time())
        };
        if let Some(start) = start {
            push_if_in_range(
                &mut occurrences,
                event,
                start,
                duration,
                range_start,
                range_end,
            );
        }
        index += 1;
        let Some(next) = date.checked_add_days(chrono::Days::new(interval as u64)) else {
            break;
        };
        date = next;
    }
    occurrences
}
