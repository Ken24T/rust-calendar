use crate::models::event::Event;
use chrono::{
    DateTime, Datelike, Duration, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime,
    TimeZone, Weekday,
};

const MAX_DST_FORWARD_ADJUSTMENT_MINUTES: i64 = 180;

/// Earliest local date worth visiting for a calendar-based rule. A counted
/// rule must still visit earlier candidates, including exclusions, because
/// a month can have zero, one or several matching dates.
pub(super) fn first_candidate_date(
    event: &Event,
    range_start: DateTime<Local>,
    max_count: Option<usize>,
) -> NaiveDate {
    let first = event.start.date_naive();
    if max_count.is_some() {
        return first;
    }
    let earliest = if event.all_day {
        // All-day spans count calendar dates, even across daylight saving.
        range_start
            .date_naive()
            .checked_sub_signed(event.end.date_naive() - first)
    } else {
        // Timed spans count elapsed time. Allow an extra date for a local
        // offset transition or a start shifted out of a gap.
        range_start
            .checked_sub_signed(event.end - event.start)
            .and_then(|time| time.date_naive().pred_opt())
    };
    earliest.unwrap_or(first).max(first)
}

fn is_valid_occurrence(event: &Event, occurrence_start: DateTime<Local>) -> bool {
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
    // COUNT applies to the generated series before excluded dates are removed.
    if start > range_end || !is_valid_occurrence(event, start) {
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

    // Include earlier starts still in progress. The end is exclusive.
    if end > range_start {
        let mut occurrence = event.clone();
        occurrence.start = start;
        occurrence.end = end;
        occurrences.push(occurrence);
    }
}

pub(in crate::services::event) fn resolve_local_datetime(
    date: NaiveDate,
    time: NaiveTime,
) -> Option<DateTime<Local>> {
    resolve_datetime_in_timezone(&Local, date.and_time(time))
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

pub(super) fn select_month_boundary(first: NaiveDate, day: i32) -> Option<NaiveDate> {
    match day {
        1..=31 => first.with_day(day as u32),
        -31..=-1 => first
            .checked_add_months(chrono::Months::new(1))?
            .checked_add_signed(Duration::days(i64::from(day)))
            .filter(|date| date.month() == first.month()),
        _ => None,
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
        let last = select_month_boundary(current_date, -1)?;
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
