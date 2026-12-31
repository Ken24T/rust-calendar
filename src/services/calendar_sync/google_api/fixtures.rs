//! Synthetic provider responses. These fixtures need no database, account or HTTP client.
use super::{request, response};
use anyhow::{Context, Result};
use chrono::Utc;
use response::GoogleEventsSyncPayload;
use serde_json::json;

fn parse_event(body: &str, id: &str) -> Result<response::GoogleRemoteEvent> {
    response::parse_event(body.as_bytes(), id)?.context("Expected an active event")
}

#[test]
fn moved_and_deleted_instances_keep_the_original_slot() {
    let page = GoogleEventsSyncPayload::parse_events_response_body(
        r#"{
        "items": [
            {
                "id":"moved","iCalUID":"work","recurringEventId":"master",
                "originalStartTime":{"dateTime":"2026-12-31T22:00:00-05:00"},
                "start":{"dateTime":"2027-01-02T12:30:00+11:00"},
                "end":{"dateTime":"2027-01-02T13:30:00+11:00"}
            },
            {
                "id":"removed","status":"cancelled","recurringEventId":"master",
                "originalStartTime":{"dateTime":"2027-01-07T22:00:00-05:00"}
            },
            {"id":"gone","status":"cancelled"}
        ], "nextSyncToken":"cursor"
    }"#,
    )
    .unwrap();
    let [moved, removed, gone] = page.items.as_slice() else {
        panic!()
    };
    assert_eq!(
        moved.external_uid.as_deref(),
        Some("work::RID::20270101T030000Z")
    );
    let instance = moved.instance.as_ref().unwrap();
    assert_eq!(instance.parent_remote_id, "master");
    assert_eq!(instance.original_start, "20270101T030000Z");
    assert_eq!(
        moved.event.as_ref().unwrap().start.to_utc().to_rfc3339(),
        "2027-01-02T01:30:00+00:00"
    );
    assert_eq!(
        removed.instance.as_ref().unwrap().original_start,
        "20270108T030000Z"
    );
    assert!(gone.instance.is_none());
    for item in [removed, gone] {
        assert!(item.is_cancelled());
        assert!(item.event.is_none() && item.external_uid.is_none());
    }
    assert_eq!(page.next_sync_token.as_deref(), Some("cursor"));
}

#[test]
fn named_zone_applies_to_the_original_and_rescheduled_times() {
    let item = parse_event(
        r#"{
        "id":"moved","iCalUID":"class","recurringEventId":"series",
        "originalStartTime":{"dateTime":"2026-04-01T09:00:00","timeZone":"Australia/Sydney"},
        "start":{"dateTime":"2026-04-08T09:00:00.250","timeZone":"Australia/Sydney"},
        "end":{"dateTime":"2026-04-08T10:00:00","timeZone":"Australia/Sydney"}
    }"#,
        "moved",
    )
    .unwrap();
    assert_eq!(
        item.external_uid.as_deref(),
        Some("class::RID::20260331T220000Z")
    );
    let event = item.event.unwrap();
    assert!(!event.all_day);
    assert_eq!(
        event.start.with_timezone(&Utc).to_rfc3339(),
        "2026-04-07T23:00:00.250+00:00"
    );
    assert_eq!(
        event.end.with_timezone(&Utc).to_rfc3339(),
        "2026-04-08T00:00:00+00:00"
    );
}

fn series(exclusions: &[&str]) -> String {
    let mut recurrence = vec!["RRULE:FREQ=WEEKLY"];
    recurrence.extend_from_slice(exclusions);
    json!({
        "id":"series","iCalUID":"class",
        "start":{"dateTime":"2026-03-25T09:00:00+11:00","timeZone":"Australia/Sydney"},
        "end":{"dateTime":"2026-03-25T10:00:00+11:00","timeZone":"Australia/Sydney"},
        "recurrence":recurrence
    })
    .to_string()
}

#[test]
fn explicit_date_time_exclusions_use_the_named_zone_across_dst() {
    let body = series(&[
        "EXDATE;VALUE=DATE-TIME;TZID=Australia/Sydney:20260408T090000,20260401T090000",
        "EXDATE:20260331T220000Z",
    ]);
    let event = parse_event(&body, "series").unwrap().event.unwrap();
    let dates = event.recurrence_exceptions.unwrap();
    let utc: Vec<_> = dates.iter().map(|dt| dt.to_utc().to_rfc3339()).collect();
    assert_eq!(
        utc,
        ["2026-03-31T22:00:00+00:00", "2026-04-07T23:00:00+00:00"]
    );
}

#[test]
fn an_unknown_exclusion_zone_cannot_silently_use_the_desktop_zone() {
    let body = series(&["EXDATE;TZID=Invalid/Example:20260401T090000"]);
    assert!(parse_event(&body, "series").is_err());
}

#[test]
fn an_invalid_queued_exception_cannot_be_silently_dropped() {
    let payload = json!({
        "start":"2026-03-10T09:00:00+00:00","end":"2026-03-10T10:00:00+00:00",
        "recurrence_rule":"FREQ=WEEKLY",
        "recurrence_exceptions":["2026-03-17T09:00:00+00:00",false]
    });
    assert!(request::event_body(&payload.to_string()).is_err());
}

#[test]
fn parse_google_events_response_maps_master_and_cancelled_items() {
    let body = r#"{
            "items": [
                {
                    "id": "remote-1",
                    "etag": "\"abc\"",
                    "status": "confirmed",
                    "summary": "API Event",
                    "description": "From Google",
                    "iCalUID": "uid-1",
                    "start": { "dateTime": "2026-03-10T09:00:00Z" },
                    "end": { "dateTime": "2026-03-10T10:00:00Z" }
                },
                {
                    "id": "remote-2",
                    "status": "cancelled",
                    "iCalUID": "uid-2"
                }
            ],
            "nextSyncToken": "sync-token-2"
        }"#;

    let parsed = GoogleEventsSyncPayload::parse_events_response_body(body).unwrap();
    assert_eq!(parsed.items.len(), 2);
    assert_eq!(parsed.next_sync_token.as_deref(), Some("sync-token-2"));
    assert_eq!(parsed.items[0].external_uid.as_deref(), Some("uid-1"));
    assert!(parsed.items[0].event.is_some());
    assert!(parsed.items[1].is_cancelled());
}

#[test]
fn parse_google_events_response_builds_instance_uid() {
    let body = r#"{
            "items": [
                {
                    "id": "remote-instance",
                    "status": "confirmed",
                    "iCalUID": "series-uid",
                    "originalStartTime": { "dateTime": "2026-03-11T09:00:00-05:00" },
                    "start": { "dateTime": "2026-03-11T12:00:00-05:00" },
                    "end": { "dateTime": "2026-03-11T13:00:00-05:00" },
                    "summary": "Moved Instance"
                }
            ]
        }"#;

    let parsed = GoogleEventsSyncPayload::parse_events_response_body(body).unwrap();
    assert_eq!(parsed.items.len(), 1);
    assert_eq!(
        parsed.items[0].external_uid.as_deref(),
        Some("series-uid::RID::20260311T140000Z")
    );
}

#[test]
fn parse_google_events_response_preserves_timed_exdates() {
    let body = r#"{
            "items": [
                {
                    "id": "remote-master",
                    "status": "confirmed",
                    "iCalUID": "series-uid",
                    "summary": "Series With Exceptions",
                    "recurrence": [
                        "RRULE:FREQ=WEEKLY;BYDAY=TU",
                        "EXDATE:20260317T090000Z,20260324T090000Z"
                    ],
                    "start": { "dateTime": "2026-03-10T09:00:00Z" },
                    "end": { "dateTime": "2026-03-10T10:00:00Z" }
                }
            ]
        }"#;

    let parsed = GoogleEventsSyncPayload::parse_events_response_body(body).unwrap();
    let event = parsed.items[0].event.as_ref().unwrap();
    let exceptions = event.recurrence_exceptions.as_ref().unwrap();

    assert_eq!(exceptions.len(), 2);
    assert_eq!(
        exceptions[0].with_timezone(&Utc).to_rfc3339(),
        "2026-03-17T09:00:00+00:00"
    );
    assert_eq!(
        exceptions[1].with_timezone(&Utc).to_rfc3339(),
        "2026-03-24T09:00:00+00:00"
    );
}

#[test]
fn parse_google_events_response_preserves_all_day_exdates() {
    let body = r#"{
            "items": [
                {
                    "id": "remote-all-day",
                    "status": "confirmed",
                    "iCalUID": "all-day-uid",
                    "summary": "All Day Series",
                    "recurrence": [
                        "RRULE:FREQ=DAILY;COUNT=3",
                        "EXDATE;VALUE=DATE:20260311"
                    ],
                    "start": { "date": "2026-03-10" },
                    "end": { "date": "2026-03-11" }
                }
            ]
        }"#;

    let parsed = GoogleEventsSyncPayload::parse_events_response_body(body).unwrap();
    let event = parsed.items[0].event.as_ref().unwrap();
    let exceptions = event.recurrence_exceptions.as_ref().unwrap();

    assert!(event.all_day);
    assert_eq!(exceptions.len(), 1);
    assert_eq!(exceptions[0].format("%Y%m%d").to_string(), "20260311");
}

#[test]
fn all_day_instance_lookup_checks_the_parent_and_skips_deleted_slots() {
    let body = br#"{"items":[
        {"id":"cancelled","status":"cancelled","iCalUID":"shared","recurringEventId":"master",
         "originalStartTime":{"date":"2027-01-04"}},
        {"id":"other","iCalUID":"shared","recurringEventId":"another",
         "originalStartTime":{"date":"2027-01-05"},
         "start":{"date":"2027-01-06"},"end":{"date":"2027-01-07"}},
        {"id":"moved","iCalUID":"shared","recurringEventId":"master",
         "originalStartTime":{"date":"2027-01-05"},
         "start":{"date":"2027-01-07"},"end":{"date":"2027-01-08"}}
    ]}"#;
    let find = |uid| {
        response::parse_page(body)
            .unwrap()
            .into_instance("master", uid)
    };
    let moved = find("shared::RID::20270105").unwrap();
    assert_eq!(moved.remote_event_id, "moved");
    let event = moved.event.unwrap();
    assert!(event.all_day);
    assert_eq!(event.start.date_naive().to_string(), "2027-01-07");
    assert_eq!(event.end.date_naive().to_string(), "2027-01-08");
    assert!(find("shared::RID::20270104").is_err());
    assert!(find("shared::RID::20270107").is_err());
}

#[test]
fn a_single_lookup_checks_the_requested_id_even_for_a_deletion() {
    let deleted = br#"{"id":"gone","status":"cancelled"}"#;
    assert!(response::parse_event(deleted, "gone").unwrap().is_none());
    assert!(response::parse_event(deleted, "another").is_err());
    let active = series(&[]);
    assert!(response::parse_event(active.as_bytes(), "another").is_err());
    let lookup = parse_event(&active, "series").unwrap();
    let page = format!(r#"{{"items":[{active}]}}"#);
    let list = GoogleEventsSyncPayload::parse_events_response_body(&page).unwrap();
    assert_eq!(list.items, [lookup]);
}

#[test]
fn mixed_date_and_time_endpoints_fail_conversion() {
    let event = r#"{"id":"mixed","iCalUID":"event","start":{"date":"2027-01-01"},
                    "end":{"dateTime":"2027-01-03T12:00:00Z"}}"#;
    assert!(parse_event(event, "mixed").is_err());
}
