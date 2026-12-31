//! Only fields the appointment editor can round-trip. Never accept a raw
//! request body from SQLite, or replace a meeting body or attendee list.
use crate::models::event::Event;
use anyhow::{anyhow, ensure, Context, Result};
use chrono::{DateTime, FixedOffset, Local, NaiveTime};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub(super) fn validate(event: &Event) -> Result<()> {
    event.validate().map_err(anyhow::Error::msg)?;
    ensure!(
        event.recurrence_rule.is_none() && event.recurrence_exceptions.is_none(),
        "Use Outlook to edit recurring events."
    );
    ensure!(
        event.description.is_none() && event.category.is_none() && event.color.is_none(),
        "Outlook appointments support title, location, date and time only."
    );
    ensure!(
        !event.all_day
            || (event.start.time() == NaiveTime::MIN && event.end.time() == NaiveTime::MIN),
        "All-day appointments must start and end at midnight."
    );
    Ok(())
}

fn time(value: DateTime<Local>, all_day: bool) -> Value {
    // Graph requires both all-day boundaries to be midnight in one zone.
    // Use the date as displayed, never the previous day's UTC instant.
    let naive = if all_day {
        value.naive_local()
    } else {
        value.naive_utc()
    };
    json!({"dateTime":naive.format("%Y-%m-%dT%H:%M:%S%.f").to_string(),"timeZone":"UTC"})
}

pub(super) fn same(a: &Event, b: &Event) -> bool {
    a.title == b.title
        && a.location == b.location
        && a.all_day == b.all_day
        && a.start == b.start
        && a.end == b.end
}

pub(super) fn fields(event: &Event, previous: Option<&Event>) -> Result<Value> {
    validate(event)?;
    let mut body = json!({});
    if previous.is_none_or(|p| p.title != event.title) {
        body["subject"] = json!(event.title);
    }
    if previous.is_none_or(|p| p.location != event.location) {
        body["location"] = json!({"displayName":event.location.as_deref().unwrap_or_default()});
    }
    if previous
        .is_none_or(|p| p.start != event.start || p.end != event.end || p.all_day != event.all_day)
    {
        body["isAllDay"] = json!(event.all_day);
        body["start"] = time(event.start, event.all_day);
        body["end"] = time(event.end, event.all_day);
    }
    Ok(body)
}

#[derive(Serialize, Deserialize)]
struct Original {
    title: String,
    location: Option<String>,
    start: DateTime<FixedOffset>,
    end: DateTime<FixedOffset>,
    all_day: bool,
}

pub(super) fn backup(event: &Event) -> Result<String> {
    Ok(serde_json::to_string(&Original {
        title: event.title.clone(),
        location: event.location.clone(),
        start: event.start.fixed_offset(),
        end: event.end.fixed_offset(),
        all_day: event.all_day,
    })?)
}

pub(super) fn restore(saved: &str, id: i64) -> Result<Event> {
    let saved: Original =
        serde_json::from_str(saved).map_err(|_| anyhow!("Invalid saved Outlook appointment."))?;
    let time = |t: DateTime<FixedOffset>| {
        if saved.all_day {
            t.naive_local()
                .and_local_timezone(Local)
                .earliest()
                .context("Invalid local date.")
        } else {
            Ok(t.with_timezone(&Local))
        }
    };
    let mut event = Event::new(saved.title, time(saved.start)?, time(saved.end)?)
        .map_err(anyhow::Error::msg)?;
    event.id = Some(id);
    event.location = saved.location;
    event.all_day = saved.all_day;
    Ok(event)
}
