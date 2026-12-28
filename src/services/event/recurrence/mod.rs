use super::EventService;
use crate::models::event::Event;
use anyhow::{Context, Result};
use chrono::{DateTime, Local, NaiveDate, NaiveTime};

mod daily;
mod monthly;
mod parser;
mod utils;
mod weekly;
mod yearly;

use parser::{detect_frequency, parse_count, parse_until, RecurrenceFrequency};

impl<'a> EventService<'a> {
    /// Load one local calendar day for the Day view, agenda and event count.
    pub(crate) fn events_for_day(&self, date: NaiveDate) -> Result<Vec<Event>> {
        let start = utils::resolve_local_datetime(date, NaiveTime::MIN)
            .context("Invalid local start of day")?;
        let end = date
            .and_hms_opt(23, 59, 59)
            .unwrap()
            .and_local_timezone(Local)
            .latest()
            .context("Invalid local end of day")?;
        self.expand_recurring_events(start, end)
    }

    /// Expand recurring events into individual occurrences within the date range.
    /// All-day events include overlapping days and exclude their midnight end.
    pub fn expand_recurring_events(
        &self,
        start: DateTime<Local>,
        end: DateTime<Local>,
    ) -> Result<Vec<Event>> {
        let base_events = self.find_by_date_range(start, end)?;
        let mut expanded_events = Vec::new();

        for event in base_events {
            if event
                .recurrence_rule
                .as_deref()
                .is_some_and(|rule| !rule.is_empty() && rule != "None")
            {
                expanded_events.extend(self.generate_occurrences(&event, start, end)?);
            } else if !event.all_day || event.end > start {
                // The database query includes events ending exactly at the
                // lower bound. For all-day events that midnight is exclusive.
                expanded_events.push(event);
            }
        }

        expanded_events.sort_by(|a, b| a.start.cmp(&b.start));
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
