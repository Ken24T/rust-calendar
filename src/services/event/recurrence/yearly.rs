use crate::models::event::Event;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};

use super::parser::parse_interval;
use super::utils::{first_candidate_date, push_if_in_range, resolve_local_datetime};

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
    let interval = i32::try_from(parse_interval(rrule, 1)).ok();
    let mut year = event.start.year();
    if let Some(step) = interval {
        let earliest = first_candidate_date(event, range_start, max_count);
        year += (earliest.year() - year) / step * step;
    }
    let mut occurrence_count = 0;

    while year <= range_end.year() && max_count.is_none_or(|max| occurrence_count < max) {
        // Derive each anniversary from the original date. A missing leap day
        // must not shift later anniversaries or consume a counted occurrence.
        if let Some(date) = event.start.date_naive().with_year(year) {
            if until_date.is_some_and(|until| date > until) {
                break;
            }
            if let Some(start) = resolve_local_datetime(date, event.start.time()) {
                occurrence_count += 1;
                push_if_in_range(
                    &mut occurrences,
                    event,
                    start,
                    duration,
                    range_start,
                    range_end,
                );
            }
        }
        let Some(next) = interval.and_then(|step| year.checked_add(step)) else {
            break;
        };
        year = next;
    }
    occurrences
}
