//! Drive the real Graph request builders, OAuth refresh, account binding,
//! durable queue and snapshot reconciliation without making a network call.
use super::*;
use crate::{models::event::Event, services::calendar_sync::engine::SyncRunResult};
use reqwest::{
    blocking::{Request, Response},
    Method,
};

mod failures;
mod permissions;

const UID: &str = "ABC+def=";
const V1: &str = r#"W/"v1""#;
const V2: &str = r#"W/"v2""#;

fn writable(conn: &Connection, sub: &str) -> CalendarSource {
    let id = active(conn, sub).id.unwrap();
    Outlook::new(conn).set_editing(id, true).unwrap();
    CalendarSourceService::new(conn)
        .get_by_id(id)
        .unwrap()
        .unwrap()
}

fn single(title: &str, tag: &str) -> Value {
    let mut item = appointment(UID, title);
    item["type"] = json!("singleInstance");
    item["isOrganizer"] = json!(true);
    item["isOnlineMeeting"] = json!(false);
    item["isDraft"] = json!(false);
    item["attendees"] = json!([]);
    item["@odata.etag"] = json!(tag);
    item
}

fn response(code: u16, value: Value) -> Response {
    http::Response::builder()
        .status(code)
        .header("Content-Type", "application/json")
        .body(if code == 204 {
            Vec::new()
        } else {
            value.to_string().into_bytes()
        })
        .unwrap()
        .into()
}

fn body(req: &Request) -> Value {
    serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap()
}

fn local() -> Event {
    serde_json::from_value::<events::Occurrence>(single("Example", V1))
        .unwrap()
        .into_event()
        .unwrap()
        .unwrap()
        .1
}

fn run(
    conn: &Connection,
    source: &CalendarSource,
    apply: bool,
    view: Value,
    mut send: impl FnMut(Request) -> Result<Response>,
) -> Result<SyncRunResult> {
    let service = Outlook::new(conn);
    let http = super::super::http()?;
    let download = service.fetch(
        source,
        window(),
        apply,
        &refresh,
        |_, url| {
            let data = metadata(&url, "a").unwrap_or_else(|| {
                assert_eq!(url.path(), PATH);
                assert_eq!(url.as_str().contains("attendees"), source.outlook_edits());
                json!({"value":view})
            });
            Ok(data.to_string().into_bytes())
        },
        |account, access| {
            service.push(account, &http, access, |req| {
                assert_eq!(req.headers()["Authorization"], "Bearer volatile");
                assert!(req.headers()["Prefer"]
                    .to_str()
                    .unwrap()
                    .contains("ImmutableId"));
                assert_eq!(
                    req.url().origin().ascii_serialization(),
                    "https://graph.microsoft.com"
                );
                let path = "/v1.0/me/calendars/primary/events";
                if req.method() == Method::POST {
                    assert_eq!(req.url().path(), path);
                } else {
                    assert_eq!(req.url().path(), format!("{path}/{UID}"));
                }
                assert!(!req.url().as_str().contains("volatile"));
                send(req)
            })
        },
    )?;
    CalendarSyncEngine::new(conn)?.reconcile_outlook(source, download, apply)
}

fn no_send(_: Request) -> Result<Response> {
    panic!("Unexpected Graph appointment request")
}

fn import(conn: &Connection, source: &CalendarSource) -> Event {
    let result = run(conn, source, true, json!([single("Example", V1)]), no_send).unwrap();
    assert_eq!(result.created, 1);
    let id = EventSyncMapService::new(conn)
        .get_by_source_and_uid(source.id.unwrap(), UID)
        .unwrap()
        .unwrap()
        .local_event_id;
    EventService::new(conn).get(id).unwrap().unwrap()
}

#[test]
fn create_preview_update_and_delete_keep_one_mapping_and_one_account() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let other = writable(conn, "b");
    let (id, second) = (source.id.unwrap(), other.id.unwrap());
    let service = Outlook::new(conn);
    let events = EventService::new(conn);
    let maps = EventSyncMapService::new(conn);
    let saved = service.create_appointment(id, local()).unwrap();
    let local_id = saved.id.unwrap();
    assert_eq!(service.pending(id).unwrap().len(), 1);
    assert!(service.pending(second).unwrap().is_empty());
    assert!(maps.is_read_only_synced_local_event(local_id).unwrap());
    assert!(events.delete_local(local_id).is_err());
    run(conn, &source, false, json!([]), no_send).unwrap();
    let tx = service.pending(id).unwrap()[0].id.clone();
    let mut calls = 0;
    let first = single("Example", V1);
    let result = run(conn, &source, true, json!([first]), |req| {
        calls += 1;
        assert_eq!(req.method(), Method::POST);
        let data = body(&req);
        assert_eq!(data["transactionId"], tx);
        assert_eq!(data["subject"], "Example");
        assert_eq!(data["location"]["displayName"], "Office");
        assert_eq!(
            data["start"],
            json!({"timeZone":"UTC","dateTime":"2026-04-04T15:30:00"})
        );
        assert_eq!(data["end"]["dateTime"], "2026-04-04T16:30:00");
        for key in ["attendees", "body", "recurrence", "organizer", "id"] {
            assert!(data.get(key).is_none());
        }
        Ok(response(201, first.clone()))
    })
    .unwrap();
    assert_eq!(calls, 1);
    assert_eq!(result.unchanged, 1);
    assert_eq!(events.list_all().unwrap().len(), 1);
    assert_eq!(
        maps.get_by_source_and_uid(id, UID)
            .unwrap()
            .unwrap()
            .local_event_id,
        local_id
    );
    assert!(!maps.is_read_only_synced_local_event(local_id).unwrap());
    let mut update = events.get(local_id).unwrap().unwrap();
    update.title = "Changed".into();
    events.update_local(&update).unwrap();
    assert!(events.update_local(&update).is_err());
    let second_item = single("Changed", V2);
    let mut sequence = Vec::new();
    run(conn, &source, true, json!([second_item]), |req| {
        sequence.push(req.method().clone());
        if req.method() == Method::GET {
            return Ok(response(200, first.clone()));
        }
        assert_eq!(req.headers()["If-Match"], V1);
        assert_eq!(body(&req), json!({"subject":"Changed"}));
        Ok(response(200, second_item.clone()))
    })
    .unwrap();
    assert_eq!(sequence, [Method::GET, Method::PATCH]);
    assert_eq!(events.get(local_id).unwrap().unwrap().title, "Changed");
    conn.execute(
        "INSERT INTO countdown_cards(event_id,event_title,start_at) VALUES(?1,'Changed',?2)",
        params![local_id, update.start.to_rfc3339()],
    )
    .unwrap();
    events.delete_local(local_id).unwrap();
    assert!(events.get(local_id).unwrap().is_some());
    assert!(service.is_pending(local_id).unwrap());
    let result = run(conn, &source, true, json!([]), |req| {
        if req.method() == Method::GET {
            return Ok(response(200, second_item.clone()));
        }
        assert_eq!(req.method(), Method::DELETE);
        assert_eq!(req.headers()["If-Match"], V2);
        assert!(req.body().is_none());
        Ok(response(204, Value::Null))
    })
    .unwrap();
    assert_eq!(result.deleted, 1);
    assert!(events.get(local_id).unwrap().is_none());
    assert!(!conn
        .prepare("SELECT 1 FROM countdown_cards")
        .unwrap()
        .exists([])
        .unwrap());
    assert!(service.pending(id).unwrap().is_empty());
    assert!(maps.list_by_source_id(id).unwrap().is_empty());
    assert!(maps.list_by_source_id(second).unwrap().is_empty());
    assert_eq!(
        OutboundSyncService::new(conn)
            .queue_stats_for_source(id)
            .unwrap()
            .pending,
        0
    );
}

#[test]
fn all_day_dates_are_exclusive_and_survive_dst() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let mut entry = single("Leave", V1);
    entry["isAllDay"] = json!(true);
    entry["start"]["dateTime"] = json!("2026-04-05T00:00:00");
    entry["end"]["dateTime"] = json!("2026-04-07T00:00:00");
    let event = serde_json::from_value::<events::Occurrence>(entry.clone())
        .unwrap()
        .into_event()
        .unwrap()
        .unwrap()
        .1;
    let saved = Outlook::new(conn)
        .create_appointment(source.id.unwrap(), event)
        .unwrap();
    run(conn, &source, true, json!([entry]), |req| {
        let payload = body(&req);
        assert_eq!(payload["isAllDay"], true);
        assert_eq!(payload["start"], entry["start"]);
        assert_eq!(payload["end"], entry["end"]);
        Ok(response(201, entry.clone()))
    })
    .unwrap();
    let returned = EventService::new(conn)
        .get(saved.id.unwrap())
        .unwrap()
        .unwrap();
    assert!(returned.all_day);
    assert_eq!(returned.start.date_naive(), saved.start.date_naive());
    assert_eq!(returned.end.date_naive(), saved.end.date_naive());
}
