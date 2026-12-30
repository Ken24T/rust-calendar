//! Decide where to display an event without changing its stored time or all-day flag.
use super::{event_display_end_date, is_ribbon_event};
use crate::models::event::Event;
use chrono::{DateTime, Local, NaiveDate, NaiveTime};

/// Keep true all-day events out of the grid even with the ribbon hidden.
/// Timed bookings fall back to the grid when the ribbon is off.
pub(super) fn split_events(events: Vec<Event>, show_ribbon: bool) -> (Vec<Event>, Vec<Event>) {
    events.into_iter().partition(|event| {
        if show_ribbon {
            is_ribbon_event(event)
        } else {
            event.all_day
        }
    })
}

pub(super) struct RibbonSegment<'a> {
    pub event: &'a Event,
    /// Day view shows the entire range. Week views draw a cell per visible date.
    pub column: Option<NaiveDate>,
    pub time_format: &'a str,
}

impl RibbonSegment<'_> {
    fn clock(&self, value: DateTime<Local>) -> String {
        let pattern = if self.time_format == "24h" {
            "%H:%M"
        } else {
            "%-I:%M %P"
        };
        value.format(pattern).to_string()
    }

    fn range(&self) -> String {
        let stamp =
            |time: DateTime<Local>| format!("{}, {}", time.format("%-d %b %Y"), self.clock(time));
        format!("{} – {}", stamp(self.event.start), stamp(self.event.end))
    }

    pub fn title(&self) -> String {
        let event = self.event;
        if event.all_day {
            return event.title.clone();
        }
        let Some(date) = self.column else {
            return format!("{} · {}", event.title, self.range());
        };
        if date == event.start.date_naive() {
            format!("{} · {}", self.clock(event.start), event.title)
        } else if date == event_display_end_date(event) {
            // Midnight belongs to the next date, which has no ribbon cell.
            let finish = if event.end.time() == NaiveTime::MIN {
                "midnight".to_owned()
            } else {
                self.clock(event.end)
            };
            format!("Until {finish} · {}", event.title)
        } else {
            event.title.clone()
        }
    }

    /// Include both dates even when a week boundary or hidden weekend clips a booking.
    pub fn tooltip(&self, now: DateTime<Local>, read_only: bool) -> String {
        let event = self.event;
        let mut lines = vec![event.title.clone()];
        if !event.all_day {
            lines.push(self.range());
        }
        if event.start > now {
            let days = (event.start.date_naive() - now.date_naive()).num_days();
            lines.push(match days {
                0 => "Today".into(),
                1 => "Tomorrow".into(),
                _ => format!("{days} days from now"),
            });
        }
        if read_only {
            lines.push("🔒 Synced read-only event".into());
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(day: u32, hour: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2027, 12, day, hour, 0, 0).unwrap()
    }

    #[test]
    fn a_complete_local_date_counts_even_at_either_endpoint() {
        for (start, end, ribbon) in [
            (at(24, 0), at(25, 0), false),
            (at(24, 12), at(25, 12), false),
            (at(24, 15), at(25, 11), false),
            (at(24, 15), at(25, 16), false),
            (at(24, 0), at(25, 11), true),
            (at(24, 15), at(26, 0), true),
            (at(24, 15), at(26, 11), true),
        ] {
            let event = Event::new("Stay", start, end).unwrap();
            assert_eq!(is_ribbon_event(&event), ribbon, "{start} to {end}");
        }
    }

    #[test]
    fn noon_to_noon_over_three_dates_goes_entirely_in_one_ribbon_lane() {
        let booking = Event::new("Stay", at(27, 12), at(29, 12)).unwrap();
        let (ribbon, grid) = split_events(vec![booking], true);
        assert!(grid.is_empty());
        let dates = [26, 27, 28, 29, 30].map(|day| at(day, 0).date_naive());
        let lanes = super::super::week_view::ribbon_lanes(&dates, &ribbon);
        let trip = Some(&ribbon[0]);
        assert_eq!(lanes, [vec![None, trip, trip, trip, None]]);
        let titles = [27, 28, 29].map(|day| {
            RibbonSegment {
                event: &ribbon[0],
                column: Some(at(day, 0).date_naive()),
                time_format: "12h",
            }
            .title()
        });
        assert_eq!(titles, ["12:00 pm · Stay", "Stay", "Until 12:00 pm · Stay"]);
        assert_eq!((ribbon[0].start, ribbon[0].end), (at(27, 12), at(29, 12)));
    }

    #[test]
    fn midnight_end_is_exclusive_and_the_tooltip_keeps_both_timestamps() {
        let event = Event::new("Stay", at(24, 15), at(26, 0)).unwrap();
        let segment = RibbonSegment {
            event: &event,
            column: Some(at(25, 0).date_naive()),
            time_format: "24h",
        };
        assert_eq!(segment.title(), "Until midnight · Stay");
        let tooltip = segment.tooltip(at(25, 8), true);
        assert!(tooltip.contains("24 Dec 2027, 15:00 – 26 Dec 2027, 00:00"));
        assert!(tooltip.contains("Synced read-only event"));
        let dates = [24, 25, 26].map(|day| at(day, 0).date_naive());
        let events = [event];
        let lanes = super::super::week_view::ribbon_lanes(&dates, &events);
        assert_eq!(lanes[0], [Some(&events[0]), Some(&events[0]), None]);
    }
}
