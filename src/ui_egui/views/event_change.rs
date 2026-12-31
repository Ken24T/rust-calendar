//! Calendar arithmetic for a drop. The preview and the saved change use the
//! same proposal, including the midnight boundary of the final time slot.
use super::{event_display_end_date, event_is_past, time_slots::TimeSlot};
use crate::models::event::Event;
use crate::ui_egui::{drag::local_time, resize::ResizeHandle};
use chrono::{DateTime, Duration, Local, NaiveDate};

#[derive(Clone, Copy, Debug)]
pub(super) enum Action {
    Move,
    Resize(ResizeHandle),
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Slot(TimeSlot),
    Ribbon(NaiveDate),
}

pub(super) fn editable(event: &Event, read_only: bool) -> bool {
    event.id.is_some() && !read_only && !event.is_recurring()
}

/// Returning no change is intentional for a drop on the original slot or
/// outside the relevant part of the calendar.
pub(super) fn propose(
    original: &Event,
    action: Action,
    target: Target,
    now: DateTime<Local>,
) -> Result<Option<Event>, &'static str> {
    use ResizeHandle::{Bottom, Left, Right, Top};

    let mut changed = original.clone();
    let resolve = |time| local_time(Local, time).ok_or("That time does not exist on this date.");
    match (action, target) {
        (Action::Move, Target::Slot(slot)) if !original.all_day => {
            changed.start = resolve(slot.start)?;
            changed.end = changed
                .start
                .checked_add_signed(original.end - original.start)
                .ok_or("The event would end outside the calendar.")?;
        }
        (Action::Resize(Top), Target::Slot(slot))
            if !original.all_day && slot.start.date() == original.start.date_naive() =>
        {
            changed.start = resolve(slot.start)?;
        }
        (Action::Resize(Bottom), Target::Slot(slot))
            if !original.all_day && slot.start.date() == event_display_end_date(original) =>
        {
            changed.end = resolve(slot.end)?;
        }
        (Action::Resize(Left), Target::Ribbon(day)) if original.all_day => {
            changed.start = resolve(day.and_time(chrono::NaiveTime::MIN))?;
        }
        (Action::Resize(Right), Target::Ribbon(day)) if original.all_day => {
            // The last visible day is inclusive, but iCalendar stores an exclusive end.
            let next = day
                .succ_opt()
                .ok_or("The event would end outside the calendar.")?;
            changed.end = resolve(next.and_time(chrono::NaiveTime::MIN))?;
        }
        _ => return Ok(None),
    }

    if changed.start == original.start && changed.end == original.end {
        return Ok(None);
    }
    if event_is_past(original, now) || original.is_recurring() {
        return Err("This event can no longer be moved or resized.");
    }
    let starts_in_past = if changed.all_day {
        changed.start.date_naive() < now.date_naive()
    } else {
        changed.start < now
    };
    if changed.start != original.start && starts_in_past {
        return Err("Choose a start in the future.");
    }
    if matches!(action, Action::Resize(_)) && changed.end - changed.start < Duration::minutes(15) {
        return Err(if changed.all_day {
            "The last day must be on or after the first day."
        } else {
            "Resize the event to at least 15 minutes."
        });
    }
    changed
        .validate()
        .map_err(|_| "This change would make the event invalid.")?;
    Ok(Some(changed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveTime, TimeZone};
    use chrono_tz::Australia::Sydney;
    use ResizeHandle::{Bottom, Top};

    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Local> {
        Local
            .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
            .unwrap()
    }

    fn slot(day: u32, hour: u32, minute: u32) -> Target {
        let start = at(day, hour, minute);
        Target::Slot(TimeSlot::new(start.date_naive(), start.time()))
    }

    #[test]
    fn resize_to_and_from_midnight_keeps_the_correct_date() {
        let now = at(1, 10, 0);
        let event = Event::new("Evening", at(2, 23, 0), at(2, 23, 30)).unwrap();
        let resize = |event: &Event, target| {
            propose(event, Action::Resize(Bottom), target, now)
                .unwrap()
                .unwrap()
        };
        let midnight = resize(&event, slot(2, 23, 45));
        assert_eq!(midnight.end, at(3, 0, 0));
        assert_eq!(resize(&midnight, slot(2, 23, 15)), event);
        let mut overnight = midnight;
        overnight.end = at(3, 1, 0);
        assert_eq!(resize(&overnight, slot(3, 1, 0)).end, at(3, 1, 15));
        assert!(
            propose(&overnight, Action::Resize(Bottom), slot(2, 1, 0), now)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn moves_preserve_elapsed_time_and_resizes_enforce_the_minimum() {
        let event = Event::new("Short visit", at(2, 12, 0), at(2, 12, 22)).unwrap();
        let now = at(2, 10, 0);
        let next = propose(&event, Action::Move, slot(2, 23, 45), now)
            .unwrap()
            .unwrap();
        assert_eq!((next.start, next.end), (at(2, 23, 45), at(3, 0, 7)));
        assert!(propose(&event, Action::Resize(Top), slot(2, 12, 15), now).is_err());
        assert!(propose(&event, Action::Move, slot(2, 9, 15), now).is_err());
        let minimum = propose(&event, Action::Resize(Bottom), slot(2, 12, 0), now)
            .unwrap()
            .unwrap();
        assert_eq!(minimum.end, at(2, 12, 15));
        assert!(propose(&event, Action::Move, slot(3, 12, 0), at(2, 13, 0)).is_err());
    }

    #[test]
    fn daylight_saving_gaps_are_rejected_and_folds_use_the_earlier_instant() {
        let target = |month, day| {
            let date = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
            date.and_time(NaiveTime::from_hms_opt(2, 30, 0).unwrap())
        };
        assert!(local_time(Sydney, target(10, 4)).is_none());
        let fold = local_time(Sydney, target(4, 5)).unwrap();
        assert_eq!(fold.to_rfc3339(), "2026-04-05T02:30:00+11:00");
    }
}
