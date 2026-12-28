use crate::models::event::Event;
use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime,
    TimeZone, Weekday,
};

const MAX_DST_FORWARD_ADJUSTMENT_MINUTES: i64 = 180;

pub(super) fn is_valid_occurrence(event: &Event, occurrence_start: DateTime<Local>) -> bool {
    if occurrence_start < event.start {
        return false;
    }

    if let Some(ref exceptions) = event.recurrence_exceptions {
        if exceptions
            .iter()
            .any(|ex| ex.date_naive() == occurrence_start.date_naive())
        {
            return false;
        }
    }

    true
}

pub(super) fn push_if_in_range(
    occurrences: &mut Vec<Event>,
    event: &Event,
    start: DateTime<Local>,
    duration: Duration,
    range_start: DateTime<Local>,
    range_end: DateTime<Local>,
) {
    if start > range_end {
        return;
    }

    let end = if event.all_day {
        // Preserve the original number of calendar days across offset changes.
        // A local midnight-to-midnight occurrence can span 23 or 25 hours.
        let span = event.end.date_naive() - event.start.date_naive();
        let end_date = start.date_naive() + span;
        if end_date < range_start.date_naive() {
            return;
        }
        resolve_local_datetime(end_date, event.end.time()).unwrap_or(start + duration)
    } else {
        start + duration
    };

    // Include an all-day span already in progress when the visible range
    // starts, but never repeat it on its exclusive end date.
    if start >= range_start || (event.all_day && end > range_start) {
        let mut occurrence = event.clone();
        occurrence.start = start;
        occurrence.end = end;
        occurrences.push(occurrence);
    }
}

pub(super) fn resolve_local_datetime(date: NaiveDate, time: NaiveTime) -> Option<DateTime<Local>> {
    resolve_datetime_in_timezone(&Local, date.and_time(time))
}

pub(super) fn advance_days_preserving_local_time(
    current_start: DateTime<Local>,
    interval_days: i64,
) -> DateTime<Local> {
    let next_date = current_start.date_naive() + Duration::days(interval_days);
    resolve_local_datetime(next_date, current_start.time())
        .unwrap_or(current_start + Duration::days(interval_days))
}

fn resolve_datetime_in_timezone<Tz>(timezone: &Tz, naive: NaiveDateTime) -> Option<DateTime<Tz>>
where
    Tz: TimeZone,
    Tz::Offset: Copy,
{
    match timezone.from_local_datetime(&naive) {
        LocalResult::Single(datetime) => Some(datetime),
        LocalResult::Ambiguous(earliest, _) => Some(earliest),
        LocalResult::None => {
            for minutes in 1..=MAX_DST_FORWARD_ADJUSTMENT_MINUTES {
                let adjusted = naive + Duration::minutes(minutes);
                match timezone.from_local_datetime(&adjusted) {
                    LocalResult::Single(datetime) => return Some(datetime),
                    LocalResult::Ambiguous(earliest, _) => return Some(earliest),
                    LocalResult::None => continue,
                }
            }

            None
        }
    }
}

pub(super) fn advance_month(current_date: NaiveDate, interval: i64) -> NaiveDate {
    let new_month = current_date.month() as i64 + interval;
    let years_to_add = (new_month - 1) / 12;
    let final_month = ((new_month - 1) % 12 + 1) as u32;
    let final_year = current_date.year() as i64 + years_to_add;

    NaiveDate::from_ymd_opt(final_year as i32, final_month, current_date.day().min(28))
        .unwrap_or(current_date + Duration::days(30))
}

pub(super) fn select_month_boundary(current_date: NaiveDate, flag: i32) -> Option<NaiveDate> {
    if flag == 1 {
        NaiveDate::from_ymd_opt(current_date.year(), current_date.month(), 1)
    } else if flag == -1 {
        let next = advance_month(current_date, 1);
        next.pred_opt()
    } else {
        Some(current_date)
    }
}

pub(super) fn select_positional_weekday(
    current_date: NaiveDate,
    position: i32,
    weekday: Weekday,
) -> Option<NaiveDate> {
    if position == 1 {
        let first = NaiveDate::from_ymd_opt(current_date.year(), current_date.month(), 1)?;
        let first_weekday = first.weekday();
        let days_until_target = ((weekday.num_days_from_monday() as i32
            - first_weekday.num_days_from_monday() as i32
            + 7)
            % 7) as i64;
        Some(first + Duration::days(days_until_target))
    } else if position == -1 {
        let next = advance_month(current_date, 1);
        let last = next.pred_opt()?;
        let last_weekday = last.weekday();
        let days_back_to_target = ((last_weekday.num_days_from_monday() as i32
            - weekday.num_days_from_monday() as i32
            + 7)
            % 7) as i64;
        Some(last - Duration::days(days_back_to_target))
    } else {
        None
    }
}

pub(super) fn all_weekdays_in_month(current_date: NaiveDate, weekday: Weekday) -> Vec<NaiveDate> {
    let mut dates = Vec::new();
    let Some(mut cursor) = NaiveDate::from_ymd_opt(current_date.year(), current_date.month(), 1)
    else {
        return dates;
    };

    while cursor.month() == current_date.month() {
        if cursor.weekday() == weekday {
            dates.push(cursor);
        }

        let Some(next) = cursor.succ_opt() else {
            break;
        };
        cursor = next;
    }

    dates
}

#[cfg(test)]
mod tests {
    use super::resolve_datetime_in_timezone;
    use chrono::{NaiveDate, TimeZone, Utc};
    use chrono_tz::America::New_York;

    #[test]
    fn resolves_nonexistent_local_time_to_first_valid_minute() {
        let naive = NaiveDate::from_ymd_opt(2026, 3, 8)
            .unwrap()
            .and_hms_opt(2, 30, 0)
            .unwrap();

        let resolved = resolve_datetime_in_timezone(&New_York, naive).unwrap();

        assert_eq!(
            resolved.naive_local(),
            naive.date().and_hms_opt(3, 0, 0).unwrap()
        );
    }

    #[test]
    fn resolves_ambiguous_local_time_to_earlier_offset() {
        let naive = NaiveDate::from_ymd_opt(2026, 11, 1)
            .unwrap()
            .and_hms_opt(1, 30, 0)
            .unwrap();

        let resolved = resolve_datetime_in_timezone(&New_York, naive).unwrap();

        assert_eq!(resolved.naive_local(), naive);
        assert_eq!(
            resolved.with_timezone(&Utc),
            Utc.with_ymd_and_hms(2026, 11, 1, 5, 30, 0).unwrap()
        );
    }
}
