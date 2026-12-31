use super::EventService;
use crate::models::event::Event;
use anyhow::{Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveTime};

#[cfg(test)]
mod boundary_tests;
mod daily;
mod monthly;
mod overrides;
mod parser;
pub(super) mod utils;
mod weekly;
mod yearly;

use parser::{detect_frequency, parse_count, parse_until, RecurrenceFrequency};

/// Inclusive local dates with an exclusive event end. Include fractional
/// seconds on the last day and resolve a skipped midnight consistently.
pub(crate) fn date_bounds(
    first: NaiveDate,
    last: NaiveDate,
) -> Result<(DateTime<Local>, DateTime<Local>)> {
    let start = utils::resolve_local_datetime(first, NaiveTime::MIN)
        .context("Invalid local start of day")?;
    let end = last
        .and_hms_nano_opt(23, 59, 59, 999_999_999)
        .unwrap()
        .and_local_timezone(Local)
        .latest()
        .context("Invalid local end of day")?;
    Ok((start, end))
}

impl<'a> EventService<'a> {
    /// Load one local calendar day for the Day view, agenda and event count.
    pub(crate) fn events_for_day(&self, date: NaiveDate) -> Result<Vec<Event>> {
        let (start, end) = date_bounds(date, date)?;
        self.expand_recurring_events(start, end)
    }

    /// Expand recurring events into individual occurrences within the date range.
    /// Events overlap the lower bound only while they are still in progress.
    pub fn expand_recurring_events(
        &self,
        start: DateTime<Local>,
        end: DateTime<Local>,
    ) -> Result<Vec<Event>> {
        let base_events = self.find_by_date_range(start, end)?;
        let mut expanded_events = Vec::new();
        // One lookup per range, with no extra work for non-recurring calendars.
        let overrides = if base_events.iter().any(Event::is_recurring) {
            overrides::load_dates(self.conn)?
        } else {
            Default::default()
        };

        for event in base_events {
            if event.is_recurring() {
                let occurrences = self.generate_occurrences(&event, start, end)?;
                let excluded = event.id.and_then(|id| overrides.get(&id));
                expanded_events.extend(occurrences.into_iter().filter(|occurrence| {
                    excluded.is_none_or(|dates| !dates.contains(&occurrence.start.date_naive()))
                }));
            } else {
                expanded_events.push(event);
            }
        }

        expanded_events.sort_by_key(|event| event.start);
        Ok(expanded_events)
    }

    /// Generate occurrences of a recurring event within a date range.
    pub(super) fn generate_occurrences(
        &self,
        event: &Event,
        range_start: DateTime<Local>,
        range_end: DateTime<Local>,
    ) -> Result<Vec<Event>> {
        let Some(ref rrule) = event.recurrence_rule else {
            return Ok(Vec::new());
        };

        let duration = event.end - event.start;
        let max_count = parse_count(rrule);
        let until_date = parse_until(rrule);

        let occurrences = match detect_frequency(rrule) {
            RecurrenceFrequency::Weekly => weekly::generate(
                event,
                rrule,
                range_start,
                range_end,
                duration,
                max_count,
                until_date,
            ),
            RecurrenceFrequency::Monthly => monthly::generate(
                event,
                rrule,
                range_start,
                range_end,
                duration,
                max_count,
                until_date,
            ),
            RecurrenceFrequency::Yearly => yearly::generate(
                event,
                rrule,
                range_start,
                range_end,
                duration,
                max_count,
                until_date,
            ),
            RecurrenceFrequency::Daily => daily::generate(
                event,
                rrule,
                range_start,
                range_end,
                duration,
                max_count,
                until_date,
            ),
        };

        Ok(occurrences)
    }
}
