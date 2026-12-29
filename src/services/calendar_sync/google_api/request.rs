//! Map queued edits and local sync ranges to Google request data.
use crate::models::calendar_source::CalendarSource;
use anyhow::{Context, Result};
use chrono::{DateTime, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde::Deserialize;
use serde_json::{json, Value};

pub(in crate::services::calendar_sync) fn initial_sync_window(
    source: &CalendarSource,
    now: DateTime<Local>,
) -> Result<Option<(String, String)>> {
    if source.api_sync_token.is_some() {
        return Ok(None);
    }
    let start = Duration::try_days(source.sync_past_days.max(0))
        .and_then(|duration| now.checked_sub_signed(duration))
        .context("Invalid Google sync start date")?;
    let end = Duration::try_days(source.sync_future_days.max(1))
        .and_then(|duration| now.checked_add_signed(duration))
        .context("Invalid Google sync end date")?;
    Ok(Some((start.to_rfc3339(), end.to_rfc3339())))
}

/// A detached occurrence keeps the original slot in its external UID.
pub(super) fn instance_window(uid: &str) -> Result<(String, String)> {
    let (_, token) = uid
        .split_once("::RID::")
        .context("Missing detached recurrence token")?;
    if token.len() == 8 {
        let date = NaiveDate::parse_from_str(token, "%Y%m%d").context("Invalid detached date")?;
        let midnight = |day: NaiveDate| {
            day.and_time(NaiveTime::MIN)
                .and_local_timezone(Local)
                .earliest()
                .context("Invalid local date for detached occurrence")
        };
        // Advance the date rather than adding 24 hours across daylight saving.
        let next = date.succ_opt().context("Invalid detached date")?;
        return Ok((midnight(date)?.to_rfc3339(), midnight(next)?.to_rfc3339()));
    }

    let time = NaiveDateTime::parse_from_str(token, "%Y%m%dT%H%M%SZ")
        .context("Invalid detached recurrence time")?
        .and_utc();
    let half_day = Duration::hours(12);
    Ok((
        (time - half_day).to_rfc3339(),
        (time + half_day).to_rfc3339(),
    ))
}

/// Only the fields that can be sent to Google. A malformed exclusion must
/// fail the update, as discarding one could reinstate a deleted occurrence.
#[derive(Deserialize)]
struct QueuedEvent {
    title: Option<String>,
    description: Option<String>,
    location: Option<String>,
    start: String,
    end: String,
    #[serde(default)]
    all_day: bool,
    recurrence_rule: Option<String>,
    recurrence_exceptions: Option<Vec<DateTime<FixedOffset>>>,
}

pub(super) fn event_body(payload_json: &str) -> Result<Value> {
    let event: QueuedEvent =
        serde_json::from_str(payload_json).context("Failed to parse outbound calendar edit")?;
    let endpoint = |value: &str| -> Result<Value> {
        let time = DateTime::parse_from_rfc3339(value).context("Invalid outbound event time")?;
        // A queued edit may be sent from a different time zone. Keep the
        // calendar date from the original offset and the exclusive end.
        Ok(if event.all_day {
            json!({"date": time.date_naive()})
        } else {
            json!({"dateTime": value})
        })
    };
    let mut body = json!({
        "summary": event.title.as_deref().unwrap_or("Untitled event"),
        "start": endpoint(&event.start)?,
        "end": endpoint(&event.end)?,
    });
    for (key, value) in [
        ("description", event.description),
        ("location", event.location),
    ] {
        if let Some(value) = value.filter(|s| !s.trim().is_empty()) {
            body[key] = Value::String(value);
        }
    }

    let mut recurrence = Vec::new();
    if let Some(rule) = event.recurrence_rule.filter(|s| !s.trim().is_empty()) {
        recurrence.push(format!("RRULE:{rule}"));
    }
    if let Some(dates) = event.recurrence_exceptions.filter(|v| !v.is_empty()) {
        let prefix = if event.all_day {
            "EXDATE;VALUE=DATE"
        } else {
            "EXDATE"
        };
        let values: Vec<_> = dates
            .iter()
            .map(|date| {
                if event.all_day {
                    date.format("%Y%m%d").to_string()
                } else {
                    date.to_utc().format("%Y%m%dT%H%M%SZ").to_string()
                }
            })
            .collect();
        recurrence.push(format!("{prefix}:{}", values.join(",")));
    }
    if !recurrence.is_empty() {
        body["recurrence"] = json!(recurrence);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::{event_body, instance_window};
    use chrono::DateTime;
    use serde_json::json;

    #[test]
    fn timed_edit_preserves_offsets_and_omits_local_and_blank_fields() {
        let payload = json!({
            "title":"Review", "description":"Notes", "location":" ",
            "event_id":37, "category":"Private", "color":"#ffa000",
            "start":"2026-04-01T09:00:00+11:00", "end":"2026-04-01T10:00:00+11:00",
            "recurrence_rule":"FREQ=WEEKLY",
            "recurrence_exceptions":["2026-04-01T09:00:00+11:00","2026-04-08T09:00:00+10:00"]
        });
        assert_eq!(
            event_body(&payload.to_string()).unwrap(),
            json!({
                "summary":"Review", "description":"Notes",
                "start":{"dateTime":"2026-04-01T09:00:00+11:00"},
                "end":{"dateTime":"2026-04-01T10:00:00+11:00"},
                "recurrence":["RRULE:FREQ=WEEKLY","EXDATE:20260331T220000Z,20260407T230000Z"]
            })
        );
    }

    #[test]
    fn all_day_lookup_uses_consecutive_local_midnights() {
        let (first, next) = instance_window("series::RID::20261004").unwrap();
        for (time, expected) in [(first, "20261004T000000"), (next, "20261005T000000")] {
            let value = DateTime::parse_from_rfc3339(&time).unwrap();
            assert_eq!(value.format("%Y%m%dT%H%M%S").to_string(), expected);
        }
        assert!(instance_window("series").is_err());
        assert!(instance_window("series::RID::20260230").is_err());
    }

    #[test]
    fn build_google_event_request_body_includes_recurrence_and_exdates() {
        let body = event_body(
            r#"{
                "title":"Recurring",
                "start":"2026-03-10T09:00:00+00:00",
                "end":"2026-03-10T10:00:00+00:00",
                "all_day":false,
                "recurrence_rule":"FREQ=WEEKLY;BYDAY=TU",
                "recurrence_exceptions":["2026-03-17T09:00:00+00:00"]
            }"#,
        )
        .unwrap();

        assert_eq!(body["summary"], "Recurring");
        assert_eq!(body["start"]["dateTime"], "2026-03-10T09:00:00+00:00");
        assert_eq!(body["recurrence"][0], "RRULE:FREQ=WEEKLY;BYDAY=TU");
        assert_eq!(body["recurrence"][1], "EXDATE:20260317T090000Z");
    }

    #[test]
    fn build_google_event_request_body_includes_all_day_exdates() {
        let body = event_body(
            r#"{
                "title":"All Day Series",
                "start":"2026-03-04T00:00:00+00:00",
                "end":"2026-03-05T00:00:00+00:00",
                "all_day":true,
                "recurrence_rule":"FREQ=WEEKLY;BYDAY=WE",
                "recurrence_exceptions":["2026-03-11T00:00:00+00:00","2026-03-18T00:00:00+00:00"]
            }"#,
        )
        .unwrap();

        assert_eq!(body["start"]["date"], "2026-03-04");
        assert_eq!(body["end"]["date"], "2026-03-05");
        assert_eq!(body["recurrence"][0], "RRULE:FREQ=WEEKLY;BYDAY=WE");
        assert_eq!(body["recurrence"][1], "EXDATE;VALUE=DATE:20260311,20260318");
    }

    #[test]
    fn all_day_push_preserves_the_original_dates_across_offsets() {
        for offset in ["+14:00", "-12:00"] {
            let payload = serde_json::json!({
                "start":format!("2026-12-31T00:00:00{offset}"),
                "end":format!("2027-01-01T00:00:00{offset}"),
                "all_day":true,
                "recurrence_rule":"FREQ=DAILY",
                "recurrence_exceptions":[format!("2027-01-03T00:00:00{offset}")],
            });
            let body = event_body(&payload.to_string()).unwrap();
            assert_eq!(body["start"]["date"], "2026-12-31");
            assert_eq!(body["end"]["date"], "2027-01-01");
            assert_eq!(body["recurrence"][1], "EXDATE;VALUE=DATE:20270103");
        }
    }

    #[test]
    fn detached_instance_window_handles_timed_tokens() {
        let (time_min, time_max) = instance_window("series::RID::20260407T090000Z").unwrap();
        assert_eq!(time_min, "2026-04-06T21:00:00+00:00");
        assert_eq!(time_max, "2026-04-07T21:00:00+00:00");
    }
}
