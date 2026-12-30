use super::*;
use chrono::Timelike;

#[test]
fn complete_view_expands_occurrences_once_masks_private_data_and_skips_cancelled() {
    let next = format!("https://graph.microsoft.com{PATH}?$skiptoken=abc%2Bdef");
    let mut second = appointment("two", "Confidential title");
    second["type"] = json!("exception");
    second["sensitivity"] = json!("private");
    let mut calls = 0;
    let events = graph::view(
        &mut |url| {
            calls += 1;
            let page = if calls == 1 {
                assert_eq!(url.path(), PATH);
                let query: std::collections::HashMap<_, _> = url.query_pairs().collect();
                assert!(query["startDateTime"].ends_with('Z'));
                assert!(query["endDateTime"].ends_with('Z'));
                for key in ["body", "attendees", "attachments"] {
                    assert!(!query["$select"].contains(key));
                }
                json!({"value":[appointment("one","Normal")],"@odata.nextLink":next})
            } else {
                assert_eq!(url.as_str(), next);
                json!({"value":[second,{"id":"gone","type":"occurrence","isCancelled":true}]})
            };
            Ok(page.to_string().into_bytes())
        },
        "primary",
        window(),
    )
    .unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(calls, 2);
    let first = &events[0].1;
    assert_eq!(first.title, "Normal");
    assert_eq!(first.location.as_deref(), Some("Office"));
    assert!(first.description.is_none() && first.recurrence_rule.is_none());
    assert_eq!(first.end - first.start, Span::hours(1));
    let zone = chrono_tz::Australia::Sydney;
    assert_eq!(first.start.with_timezone(&zone).hour(), 2);
    assert_eq!(first.end.with_timezone(&zone).hour(), 2);
    assert_eq!(events[1].1.title, "Private appointment");
    assert!(events[1].1.location.is_none());
}

#[test]
fn all_day_events_keep_their_original_dates_over_sydney_daylight_saving() {
    for (start, end) in [
        ("2026-04-04T13:00:00", "2026-04-05T14:00:00"),
        ("2026-04-05T00:00:00", "2026-04-06T00:00:00"),
    ] {
        let mut day = appointment("all-day", "Holiday");
        day["isAllDay"] = json!(true);
        day["originalStartTimeZone"] = json!("AUS Eastern Standard Time");
        day["start"]["dateTime"] = json!(start);
        day["end"]["dateTime"] = json!(end);
        let (_, event) = serde_json::from_value::<events::Occurrence>(day)
            .unwrap()
            .into_event()
            .unwrap()
            .unwrap();
        assert!(event.all_day);
        assert_eq!(event.start.date_naive().to_string(), "2026-04-05");
        assert_eq!(event.end.date_naive().to_string(), "2026-04-06");
        assert_eq!(event.start.time(), chrono::NaiveTime::MIN);
    }
}

#[test]
fn pages_cannot_redirect_credentials_switch_calendars_or_loop() {
    for next in [
        format!("https://graph.microsoft.com.evil.example{PATH}?secret"),
        format!("https://graph.microsoft.com@evil.example{PATH}?secret"),
        format!("http://graph.microsoft.com{PATH}?secret"),
        "https://graph.microsoft.com/v1.0/me/calendars/other/calendarView?secret".into(),
        "https://graph.microsoft.com/v1.0/me/messages?secret".into(),
        "not a url?secret".into(),
    ] {
        let mut calls = 0;
        let err = graph::view(
            &mut |_| {
                calls += 1;
                Ok(json!({"value":[],"@odata.nextLink":next})
                    .to_string()
                    .into_bytes())
            },
            "primary",
            window(),
        )
        .unwrap_err();
        assert_eq!(calls, 1);
        assert!(!format!("{err:?}").contains("secret"));
    }
    let mut count = 0;
    assert!(graph::view(
        &mut |url| {
            count += 1;
            Ok(json!({"value":[],"@odata.nextLink":url.as_str()})
                .to_string()
                .into_bytes())
        },
        "primary",
        window()
    )
    .is_err());
    assert_eq!(count, 1);
}

#[test]
fn malformed_or_ambiguous_snapshots_are_rejected_in_full() {
    let event = appointment("unique", "Fixture");
    for page in [
        json!({"value":[event,event]}),
        json!({"value":[event, {"id":"missing dates","type":"occurrence","isCancelled":false}]}),
        json!({"error":{"message":SECRET}}),
    ] {
        let err = graph::view(
            &mut |_| Ok(page.to_string().into_bytes()),
            "primary",
            window(),
        )
        .unwrap_err();
        assert!(!format!("{err:?}").contains(SECRET));
    }
    assert!(graph::identify(&mut |url| {
        let mut meta = metadata(&url, "account").unwrap();
        meta["isDefaultCalendar"] = json!(false);
        Ok(meta.to_string().into_bytes())
    })
    .is_err());
}

#[test]
fn built_requests_are_get_only_and_keep_the_token_off_the_url() {
    let client = http().unwrap();
    let mut checked = Vec::new();
    let mut read = |url: Url| -> Result<Vec<u8>> {
        let req = graph::request(&client, "synthetic-access", url.clone()).unwrap();
        assert_eq!(req.method(), reqwest::Method::GET);
        assert!(req.body().is_none());
        assert_eq!(req.headers()["Authorization"], "Bearer synthetic-access");
        assert!(!req.url().as_str().contains("synthetic-access"));
        checked.push(url.path().to_owned());
        let value = metadata(&url, "a").unwrap_or_else(|| {
            assert_eq!(
                req.headers()["Prefer"],
                r#"outlook.timezone="UTC", IdType="ImmutableId""#
            );
            json!({"value":[]})
        });
        Ok(value.to_string().into_bytes())
    };
    let me = graph::identify(&mut read).unwrap();
    graph::view(&mut read, &me.calendar, window()).unwrap();
    assert_eq!(checked, ["/oidc/userinfo", "/v1.0/me/calendar", PATH]);
    for uri in [
        "https://graph.microsoft.com/v1.0/me/messages",
        "https://graph.microsoft.com/v1.0/users/another/calendar",
        "https://example.com/v1.0/me/calendar",
    ] {
        assert!(graph::request(&client, "synthetic-access", Url::parse(uri).unwrap()).is_err());
    }
}

#[test]
fn continuation_allows_encoded_padding_but_preserves_case_sensitive_ids() {
    for (id, allowed) in [("ABC%3D", true), ("abc%3D", false)] {
        let mut count = 0;
        let data = graph::view(
            &mut |_| {
                count += 1;
                let mut page = json!({"value":[]});
                if count == 1 {
                    page["@odata.nextLink"] = json!(format!(
                        "https://graph.microsoft.com/v1.0/me/calendars/{id}/calendarview?page=2"
                    ));
                }
                Ok(page.to_string().into_bytes())
            },
            "ABC=",
            window(),
        );
        assert_eq!(data.is_ok(), allowed);
        assert_eq!(count, if allowed { 2 } else { 1 });
    }
}
