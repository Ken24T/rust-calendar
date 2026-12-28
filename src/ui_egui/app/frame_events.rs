//! Share expanded occurrences across the status bar, sidebar and view for
//! just one frame. Filters belong to the view and never change the raw counts.
use super::{CalendarApp, ViewType};
use crate::models::{event::Event, settings::Settings};
use crate::services::event::{recurrence::date_bounds, EventService};
use crate::ui_egui::views::{
    utils::days_in_month, week_view::WeekView, workweek_view::WorkWeekView,
};
use anyhow::{Context, Result};
use chrono::{DateTime, Datelike, Duration, Local, NaiveDate};

#[derive(Clone, Copy)]
struct Period {
    start: DateTime<Local>,
    end: DateTime<Local>,
}

impl Period {
    fn dates(first: NaiveDate, last: NaiveDate) -> Result<Self> {
        let (start, end) = date_bounds(first, last)?;
        Ok(Self { start, end })
    }

    fn visible(view: ViewType, date: NaiveDate, settings: &Settings) -> Result<Self> {
        match view {
            ViewType::Day => Self::dates(date, date),
            ViewType::Week => {
                let start = WeekView::get_week_start(date, settings.first_day_of_week);
                Self::dates(start, start + Duration::days(6))
            }
            ViewType::WorkWeek => {
                let start = WorkWeekView::get_week_start(date, settings.first_day_of_week);
                let days = WorkWeekView::get_work_week_dates(start, settings);
                Self::dates(
                    *days.first().context("Empty work week")?,
                    *days.last().unwrap(),
                )
            }
            ViewType::Month => {
                let last = days_in_month(date.year(), date.month());
                Self::dates(date.with_day(1).unwrap(), date.with_day(last).unwrap())
            }
        }
    }

    fn includes(self, event: &Event) -> bool {
        event.start <= self.end && event.end > self.start
    }

    fn union(self, other: Self) -> Self {
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
        }
    }
}

#[derive(Default)]
pub(super) struct FrameEvents {
    selection: Option<(ViewType, NaiveDate)>,
    pub(super) today_count: usize,
    pub(super) visible: Vec<Event>,
    agenda: Vec<Event>,
    pub(super) upcoming: Vec<Event>,
    pub(super) next: Option<(String, Duration)>,
}

impl FrameEvents {
    fn load(
        view: ViewType,
        date: NaiveDate,
        settings: &Settings,
        now: DateTime<Local>,
        mut query: impl FnMut(Period) -> Result<Vec<Event>>,
    ) -> Result<Self> {
        let today = Period::dates(now.date_naive(), now.date_naive())?;
        let visible = Period::visible(view, date, settings)?;
        let agenda = Period::dates(date, date)?;
        // A selected weekend can be outside the work week.
        let display = if settings.show_sidebar {
            visible.union(agenda)
        } else {
            visible
        };
        let near = Period {
            start: today.start,
            end: now + Duration::days(if settings.show_sidebar { 30 } else { 7 }),
        };

        // Never expand years of intervening recurrences to view a distant month.
        let (current, separate) = if display.start <= near.end && display.end >= near.start {
            (query(near.union(display))?, None)
        } else {
            (query(near)?, Some(query(display)?))
        };
        let today_count = current.iter().filter(|event| today.includes(event)).count();
        let upcoming: Vec<_> = current
            .iter()
            .filter(|event| event.start > now && event.start <= near.end)
            .take(10)
            .cloned()
            .collect();
        let next = upcoming
            .first()
            .filter(|event| event.start <= now + Duration::days(7))
            .map(|event| (event.title.clone(), event.start - now));

        let mut events = separate.unwrap_or(current);
        let agenda = if settings.show_sidebar {
            events
                .iter()
                .filter(|event| agenda.includes(event))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        events.retain(|event| visible.includes(event));
        Ok(Self {
            selection: Some((view, date)),
            today_count,
            visible: events,
            agenda,
            upcoming,
            next,
        })
    }
}

impl CalendarApp {
    pub(super) fn load_frame_events(&self) -> FrameEvents {
        let service = self.context.event_service();
        FrameEvents::load(
            self.current_view,
            self.current_date,
            &self.settings,
            Local::now(),
            |period| service.expand_recurring_events(period.start, period.end),
        )
        .unwrap_or_else(|error| {
            log::warn!("Could not load calendar events: {error}");
            FrameEvents::default()
        })
    }

    pub(super) fn agenda_events(&mut self) -> Vec<Event> {
        // The mini calendar can change the selection during this same frame.
        if self
            .frame_events
            .selection
            .is_some_and(|(_, day)| day == self.current_date)
        {
            std::mem::take(&mut self.frame_events.agenda)
        } else {
            self.context
                .event_service()
                .events_for_day(self.current_date)
                .unwrap_or_default()
        }
    }

    pub(super) fn visible_events(&mut self) -> Vec<Event> {
        if self.frame_events.selection == Some((self.current_view, self.current_date)) {
            return std::mem::take(&mut self.frame_events.visible);
        }
        // Navigation can also change the view after the status bar has drawn.
        Period::visible(self.current_view, self.current_date, &self.settings)
            .and_then(|p| {
                EventService::new(self.context.database().connection())
                    .expand_recurring_events(p.start, p.end)
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
