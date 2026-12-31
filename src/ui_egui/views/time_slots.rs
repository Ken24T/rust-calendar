//! Shared slot boundaries for Day, Week and Work Week.
use super::{event_time_segment_for_date, week_shared::SLOT_INTERVAL};
use crate::models::event::Event;
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};

#[derive(Clone, Copy)]
pub(super) struct TimeSlot {
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
}

impl TimeSlot {
    pub fn new(date: NaiveDate, time: NaiveTime) -> Self {
        let start = date.and_time(time);
        Self {
            start,
            end: start + Duration::minutes(SLOT_INTERVAL),
        }
    }

    /// The focus API uses times on one date. Event overlap and gestures
    /// use the full timestamp so the last slot ends at the next midnight.
    pub fn end_time(&self) -> NaiveTime {
        if self.end.date() == self.start.date() {
            self.end.time()
        } else {
            NaiveTime::from_hms_opt(23, 59, 59).unwrap()
        }
    }

    /// Give each day's first visible segment a label, even when the event
    /// began yesterday. Only the original endpoints get resize handles.
    pub fn events<'a>(&self, events: &'a [Event]) -> (Vec<&'a Event>, Vec<&'a Event>) {
        let mut starting = Vec::new();
        let mut continuing = Vec::new();
        for event in events {
            let Some((start, end)) = event_time_segment_for_date(event, self.start.date()) else {
                continue;
            };
            if start < self.end && end > self.start {
                if start >= self.start {
                    starting.push(event);
                } else {
                    continuing.push(event);
                }
            }
        }
        (starting, continuing)
    }

    pub fn starts_in_slot(&self, event: &Event) -> bool {
        (self.start..self.end).contains(&event.start.naive_local())
    }

    pub fn ends_in_slot(&self, event: &Event) -> bool {
        let end = event.end.naive_local();
        self.start < end && end <= self.end
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Local, TimeZone};

    #[test]
    fn overnight_labels_repeat_but_resize_handles_do_not() {
        let start = Local.with_ymd_and_hms(2026, 12, 1, 23, 0, 0).unwrap();
        let midnight = start + Duration::hours(1);
        let overnight = Event::new("Overnight", start, midnight + Duration::hours(2)).unwrap();
        let evening = Event::new("Evening", start, midnight).unwrap();
        let events = [overnight, evening];
        let at = |minutes| {
            let dt = midnight + Duration::minutes(minutes);
            TimeSlot::new(dt.date_naive(), dt.time())
        };
        assert_eq!(at(-60).events(&events).0.len(), 2);
        assert!(at(-60).starts_in_slot(&events[0]));
        assert_eq!(at(-15).events(&events).1.len(), 2);
        assert!(at(-15).ends_in_slot(&events[1]));
        assert!(!at(-15).ends_in_slot(&events[0]));
        assert!(!super::super::event_covers_date(
            &events[1],
            midnight.date_naive()
        ));
        assert!(super::super::event_covers_date(
            &events[0],
            midnight.date_naive()
        ));
        assert_eq!(at(0).events(&events).0, vec![&events[0]]);
        assert!(!at(0).starts_in_slot(&events[0]));
        assert!(at(105).ends_in_slot(&events[0]));
        assert_eq!(at(120).events(&events), (vec![], vec![]));
    }
}
