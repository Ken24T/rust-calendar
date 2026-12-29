//! Google timestamps, original occurrence identities and iCalendar EXDATEs.
use anyhow::{bail, ensure, Context, Result};
use chrono::{
    DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone, Utc,
};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

// The serialised field order also participates in the stored provider hash.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GoogleEventDateTime {
    date: Option<String>,
    date_time: Option<String>,
    time_zone: Option<String>,
}

enum EventTime {
    Date(NaiveDate),
    Instant(DateTime<Utc>),
}

impl GoogleEventDateTime {
    fn parse(&self) -> Result<EventTime> {
        match (self.date.as_deref(), self.date_time.as_deref()) {
            (Some(date), None) => Ok(EventTime::Date(
                NaiveDate::parse_from_str(date, "%Y-%m-%d").context("Invalid Google event date")?,
            )),
            (None, Some(time)) => {
                // An explicit offset disambiguates repeated local times.
                if let Ok(dt) = DateTime::parse_from_rfc3339(time) {
                    return Ok(EventTime::Instant(dt.to_utc()));
                }
                let zone = self
                    .time_zone
                    .as_deref()
                    .context("Google event time needs an offset or time zone")?;
                let local = NaiveDateTime::parse_from_str(time, "%Y-%m-%dT%H:%M:%S%.f")
                    .context("Invalid Google event time")?;
                Ok(EventTime::Instant(in_zone(local, zone)?))
            }
            _ => bail!("Expected exactly one Google event date or dateTime"),
        }
    }

    pub fn to_local_datetime(&self) -> Result<(DateTime<Local>, bool)> {
        match self.parse()? {
            EventTime::Date(day) => Ok((midnight(day)?, true)),
            EventTime::Instant(time) => Ok((time.with_timezone(&Local), false)),
        }
    }

    pub fn recurrence_id_token(&self) -> Result<String> {
        Ok(match self.parse()? {
            EventTime::Date(date) => date.format("%Y%m%d").to_string(),
            EventTime::Instant(time) => time.format("%Y%m%dT%H%M%SZ").to_string(),
        })
    }
}

fn midnight(date: NaiveDate) -> Result<DateTime<Local>> {
    date.and_time(NaiveTime::MIN)
        .and_local_timezone(Local)
        .earliest()
        .context("Invalid local date for Google event")
}

fn in_zone(local: NaiveDateTime, zone: &str) -> Result<DateTime<Utc>> {
    let zone = zone
        .parse::<Tz>()
        .ok()
        .context("Unknown Google time zone")?;
    // RFC 5545 section 3.3.5 uses the first instant in a repeated hour
    // and the offset immediately before a forward clock change in a gap.
    if let Some(dt) = zone.from_local_datetime(&local).earliest() {
        return Ok(dt.to_utc());
    }
    // The gap can be shorter or longer than an hour. A skipped calendar
    // day still has a valid preceding offset within the previous two days.
    for hours in 1..=48 {
        let before = local
            .checked_sub_signed(Duration::hours(hours))
            .context("Invalid Google time")?;
        if let Some(dt) = zone.from_local_datetime(&before).latest() {
            return local
                .and_local_timezone(dt.offset().fix())
                .single()
                .map(|dt| dt.to_utc())
                .context("Invalid Google time in clock change");
        }
    }
    bail!("Invalid Google time in named time zone")
}

pub(super) fn parse_google_recurrence_exceptions(
    recurrence: &[String],
) -> Result<Option<Vec<DateTime<Local>>>> {
    let mut exceptions = Vec::new();
    for entry in recurrence {
        let (key, values) = entry.split_once(':').unwrap_or((entry, ""));
        let mut fields = key.split(';');
        if !fields
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("EXDATE"))
        {
            continue;
        }
        ensure!(!values.is_empty(), "Missing Google EXDATE values");
        let mut date_only = false;
        let mut zone = None;
        for field in fields {
            let (name, value) = field
                .split_once('=')
                .context("Invalid Google EXDATE parameter")?;
            if name.eq_ignore_ascii_case("VALUE") {
                date_only = value.eq_ignore_ascii_case("DATE");
                ensure!(
                    date_only || value.eq_ignore_ascii_case("DATE-TIME"),
                    "Invalid Google EXDATE type"
                );
            } else if name.eq_ignore_ascii_case("TZID") {
                zone = Some(value.trim_matches('"'));
            }
        }
        for value in values.split(',').map(str::trim) {
            let date = if date_only {
                midnight(
                    NaiveDate::parse_from_str(value, "%Y%m%d")
                        .context("Invalid Google recurrence date")?,
                )?
            } else {
                parse_google_datetime_with_tzid(value, zone)?
            };
            exceptions.push(date);
        }
    }
    exceptions.sort_unstable();
    exceptions.dedup();
    Ok((!exceptions.is_empty()).then_some(exceptions))
}

fn parse_google_datetime_with_tzid(value: &str, zone: Option<&str>) -> Result<DateTime<Local>> {
    let time =
        NaiveDateTime::parse_from_str(value.strip_suffix('Z').unwrap_or(value), "%Y%m%dT%H%M%S")
            .context("Invalid Google recurrence datetime")?;
    if value.ends_with('Z') {
        return Ok(time.and_utc().with_timezone(&Local));
    }
    if let Some(zone) = zone {
        return Ok(in_zone(time, zone)?.with_timezone(&Local));
    }
    // Only a floating exclusion without TZID uses the desktop zone.
    Local
        .from_local_datetime(&time)
        .earliest()
        .context("Invalid local Google recurrence datetime")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_exclusions_resolve_repeated_and_skipped_hours() {
        let zone = Some("America/New_York");
        for (local, expected) in [
            ("20260308T023000", "2026-03-08T07:30:00+00:00"),
            ("20261101T013000", "2026-11-01T05:30:00+00:00"),
        ] {
            let time = parse_google_datetime_with_tzid(local, zone).unwrap();
            assert_eq!(time.to_utc().to_rfc3339(), expected);
        }
        let time = parse_google_datetime_with_tzid("20261004T021500", Some("Australia/Lord_Howe"))
            .unwrap();
        assert_eq!(time.to_utc().to_rfc3339(), "2026-10-03T15:45:00+00:00");
    }

    #[test]
    fn a_supplied_offset_selects_the_second_occurrence_of_a_repeated_hour() {
        let time: GoogleEventDateTime = serde_json::from_str(
            r#"{"dateTime":"2026-11-01T01:30:00-05:00","timeZone":"America/New_York"}"#,
        )
        .unwrap();
        assert_eq!(time.recurrence_id_token().unwrap(), "20261101T063000Z");
    }

    #[test]
    fn invalid_times_do_not_use_the_desktop_zone() {
        for body in [
            r#"{"dateTime":"2026-11-01T01:30:00"}"#,
            r#"{"dateTime":"2026-11-01T01:30:00","timeZone":"Invalid/Zone"}"#,
            r#"{"dateTime":"2026-11-01T01:30:00Z","date":"2026-11-01"}"#,
            "{}",
        ] {
            let input: GoogleEventDateTime = serde_json::from_str(body).unwrap();
            assert!(input.to_local_datetime().is_err());
            assert!(input.recurrence_id_token().is_err());
        }
    }

    #[test]
    fn malformed_google_exception_returns_an_error() {
        assert!(super::parse_google_datetime_with_tzid("202€1202T120000Z", None).is_err());
    }
}
