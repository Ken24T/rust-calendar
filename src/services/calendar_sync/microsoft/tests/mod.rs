//! No network, live credential store or installed profile in these tests.
use super::*;
use crate::services::{
    calendar_sync::{
        engine::CalendarSyncEngine, mapping::EventSyncMapService, CalendarSourceService,
    },
    credentials::LOCKED,
    database::Database,
    event::EventService,
    outbound_sync::OutboundSyncService,
};
use chrono::{Duration as Span, Local};
use oauth2::{http, HttpRequest, HttpResponse};
use serde_json::{json, Value};
use url::Url;

mod account;
mod authorization;
mod pages;
mod sync;
mod writes;

const TENANT: &str = "11111111-1111-1111-1111-111111111111";
const CLIENT: &str = "22222222-2222-2222-2222-222222222222";
const SECRET: &str = "fixture-refresh-only";
const PATH: &str = "/v1.0/me/calendars/primary/calendarView";

fn db() -> Database {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    db
}

fn registration() -> Registration {
    Registration::new(TENANT, CLIENT).unwrap()
}

fn identity(subject: &str) -> Identity {
    Identity {
        subject: subject.into(),
        calendar: "primary".into(),
        address: "work@example.com".into(),
    }
}

fn add(conn: &Connection, subject: &str) -> CalendarSource {
    Outlook::new(conn)
        .save(&registration(), &identity(subject), SECRET, None)
        .unwrap()
}

fn active(conn: &Connection, subject: &str) -> CalendarSource {
    let mut source = add(conn, subject);
    source.enabled = true;
    CalendarSourceService::new(conn).update(&source).unwrap();
    source
}

fn token_response(status: u16, body: Value) -> std::io::Result<HttpResponse> {
    Ok(http::Response::builder()
        .status(status)
        .header("Content-Type", "application/json")
        .body(body.to_string().into_bytes())
        .unwrap())
}

fn refresh(request: HttpRequest) -> std::io::Result<HttpResponse> {
    assert_eq!(request.method(), http::Method::POST);
    assert_eq!(
        request.uri().to_string(),
        format!("https://login.microsoftonline.com/{TENANT}/oauth2/v2.0/token")
    );
    let params: std::collections::HashMap<_, _> =
        url::form_urlencoded::parse(request.body()).collect();
    assert_eq!(params["client_id"], CLIENT);
    assert_eq!(params["grant_type"], "refresh_token");
    assert!(!params.contains_key("client_secret"));
    token_response(
        200,
        json!({"access_token":"volatile","token_type":"bearer","scope":"openid profile Calendars.ReadWrite","refresh_token":"rotated-token"}),
    )
}

fn metadata(url: &Url, sub: &str) -> Option<Value> {
    match url.path() {
        "/oidc/userinfo" => Some(json!({"sub":sub})),
        "/v1.0/me/calendar" => Some(
            json!({"id":"primary","owner":{"address":"work@example.com"},"isDefaultCalendar":true}),
        ),
        _ => None,
    }
}

fn window() -> Window {
    Window {
        from: Local::now() - Span::days(2),
        to: Local::now() + Span::days(8),
    }
}

fn appointment(uid: &str, title: &str) -> Value {
    json!({
        "id": uid, "type":"occurrence", "subject":title, "location":{"displayName":"Office"},
        "sensitivity":"normal", "isAllDay":false,"isCancelled":false,
        "start":{"timeZone":"UTC","dateTime":"2026-04-04T15:30:00.0000000"},
        "end":{"timeZone":"UTC","dateTime":"2026-04-04T16:30:00.0000000"}
    })
}

fn download(
    conn: &Connection,
    source: &CalendarSource,
    sub: &str,
    page: Value,
) -> Result<Download> {
    Outlook::new(conn).download_with(source, window(), &refresh, |access, url| {
        assert_eq!(access, "volatile");
        let value = metadata(&url, sub).unwrap_or_else(|| {
            assert_eq!(url.path(), PATH);
            page.clone()
        });
        Ok(value.to_string().into_bytes())
    })
}
