//! Read-only Graph endpoints. Appointment mutations use a separate, scoped transport.
//! Never propagate response bodies, request URLs or continuation tokens.
use super::events::Occurrence;
use crate::models::{calendar_source::CalendarSource, event::Event};
use anyhow::{anyhow, bail, ensure, Context, Result};
use chrono::{DateTime, Duration, Local, SecondsFormat, Utc};
use reqwest::{blocking::Client, header::RETRY_AFTER, StatusCode};
use serde::{de::DeserializeOwned, Deserialize};
use std::{collections::HashSet, io::Read};
use url::Url;

const ORIGIN: &str = "https://graph.microsoft.com";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_PAGES: usize = 100;

#[derive(Clone, Copy, Debug, thiserror::Error)]
#[error("Microsoft asked to retry in {0} minute(s).")]
pub(crate) struct RetryAfter(pub i64);

fn graph_origin(url: &Url) -> bool {
    url.origin().ascii_serialization() == ORIGIN
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
}

// A provider may percent-encode the padding in an opaque calendar ID on
// later pages. Compare the decoded ID as a single, case-sensitive segment.
fn view_calendar(url: &Url) -> Option<std::borrow::Cow<'_, str>> {
    let path = url.path().strip_prefix("/v1.0/me/calendars/")?;
    let (id, action) = path.split_once('/')?;
    if id.is_empty() || !action.eq_ignore_ascii_case("calendarView") {
        return None;
    }
    urlencoding::decode(id).ok()
}

pub(super) fn request(http: &Client, access: &str, url: Url) -> Result<reqwest::blocking::Request> {
    let view = view_calendar(&url).is_some();
    ensure!(
        graph_origin(&url)
            && (view || matches!(url.path(), "/oidc/userinfo" | "/v1.0/me/calendar")),
        "Invalid Microsoft endpoint."
    );
    let mut request = http.get(url).bearer_auth(access);
    if view {
        request = request.header("Prefer", r#"outlook.timezone="UTC", IdType="ImmutableId""#);
    }
    request
        .build()
        .map_err(|_| anyhow!("Invalid Microsoft request."))
}

pub(super) fn get(http: &Client, access: &str, url: Url) -> Result<Vec<u8>> {
    let response = http
        .execute(request(http, access, url)?)
        .map_err(|_| anyhow!("Could not reach Microsoft Graph."))?;
    read_response(response, StatusCode::OK)
}

pub(super) fn read_response(
    response: reqwest::blocking::Response,
    expected: StatusCode,
) -> Result<Vec<u8>> {
    match response.status() {
        status if status == expected => {}
        StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
            let seconds = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|h| h.to_str().ok());
            return Err(RetryAfter(
                super::super::retry_after::parse_retry_after_minutes(seconds).unwrap_or(5),
            )
            .into());
        }
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            bail!("Microsoft denied calendar access. Check approval and reconnect Outlook.")
        }
        status => bail!("Microsoft Graph request failed (HTTP {}).", status.as_u16()),
    }
    let mut bytes = Vec::new();
    response
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| anyhow!("Incomplete Microsoft response."))?;
    ensure!(
        bytes.len() as u64 <= MAX_BYTES,
        "Outlook page too large. Reduce the sync window."
    );
    Ok(bytes)
}

pub(super) fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    serde_json::from_slice(body)
        .map_err(|_| anyhow!("Incomplete or invalid Microsoft calendar response."))
}

#[derive(PartialEq, Eq)]
pub(super) struct Identity {
    pub subject: String,
    pub calendar: String,
    pub address: String,
}

pub(super) fn identify(read: &mut impl FnMut(Url) -> Result<Vec<u8>>) -> Result<Identity> {
    #[derive(Deserialize)]
    struct User {
        sub: String,
    }
    #[derive(Deserialize)]
    struct Owner {
        address: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Calendar {
        id: String,
        owner: Owner,
        is_default_calendar: bool,
    }

    let user: User = decode(&read(Url::parse(
        "https://graph.microsoft.com/oidc/userinfo",
    )?)?)?;
    let cal: Calendar = decode(&read(Url::parse(
        "https://graph.microsoft.com/v1.0/me/calendar?$select=id,owner,isDefaultCalendar",
    )?)?)?;
    ensure!(
        cal.is_default_calendar
            && !cal.id.trim().is_empty()
            && !user.sub.trim().is_empty()
            && cal.owner.address.contains('@')
            && !cal.owner.address.contains(char::is_control),
        "Could not identify your primary Outlook calendar."
    );
    Ok(Identity {
        subject: user.sub,
        calendar: cal.id,
        address: cal.owner.address,
    })
}

#[derive(Clone, Copy)]
pub(crate) struct Window {
    pub from: DateTime<Local>,
    pub to: DateTime<Local>,
}

impl Window {
    pub fn new(source: &CalendarSource) -> Result<Self> {
        let now = Local::now();
        let from =
            Duration::try_days(source.sync_past_days).and_then(|d| now.checked_sub_signed(d));
        let to =
            Duration::try_days(source.sync_future_days).and_then(|d| now.checked_add_signed(d));
        Ok(Self {
            from: from.context("Invalid Outlook start date.")?,
            to: to.context("Invalid Outlook end date.")?,
        })
    }
}

#[derive(Deserialize)]
struct Page {
    value: Vec<Occurrence>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
}

pub(super) const EDIT_FIELDS:&str="id,type,isCancelled,isAllDay,start,end,originalStartTimeZone,sensitivity,subject,location,isOrganizer,isOnlineMeeting,isDraft,attendees";
const BASIC_FIELDS: &str =
    "id,type,isCancelled,isAllDay,start,end,originalStartTimeZone,sensitivity,subject,location";

#[cfg(test)]
pub(super) fn view(
    read: &mut impl FnMut(Url) -> Result<Vec<u8>>,
    calendar: &str,
    window: Window,
) -> Result<Vec<(String, Event)>> {
    view_with_versions(read, calendar, window, None)
}

pub(super) fn view_with_versions(
    read: &mut impl FnMut(Url) -> Result<Vec<u8>>,
    calendar: &str,
    window: Window,
    mut versions: Option<&mut std::collections::HashMap<String, String>>,
) -> Result<Vec<(String, Event)>> {
    ensure!(
        !matches!(calendar, "" | "." | ".."),
        "Missing primary calendar ID."
    );
    let mut url = Url::parse("https://graph.microsoft.com/v1.0/me/calendars")?;
    url.path_segments_mut()
        .unwrap()
        .push(calendar)
        .push("calendarView");
    let stamp = |t: DateTime<Local>| {
        t.with_timezone(&Utc)
            .to_rfc3339_opts(SecondsFormat::Secs, true)
    };
    url.query_pairs_mut()
        .append_pair("startDateTime", &stamp(window.from))
        .append_pair("endDateTime", &stamp(window.to))
        .append_pair("$top", "250")
        .append_pair(
            "$select",
            if versions.is_some() {
                EDIT_FIELDS
            } else {
                BASIC_FIELDS
            },
        );

    let mut pages = HashSet::new();
    let mut ids = HashSet::new();
    let mut events = Vec::new();
    for _ in 0..MAX_PAGES {
        ensure!(pages.insert(url.clone()), "Repeated Outlook page.");
        let page: Page = decode(&read(url)?)?;
        for occurrence in page.value {
            ensure!(
                !occurrence.id.trim().is_empty() && ids.insert(occurrence.id.clone()),
                "Missing or duplicate Outlook event ID."
            );
            if let (Some(map), Some(tag)) = (versions.as_deref_mut(), occurrence.edit_tag()) {
                map.insert(occurrence.id.clone(), tag.to_owned());
            }
            if let Some(event) = occurrence.into_event()? {
                events.push(event);
            }
        }
        let Some(next) = page.next else {
            return Ok(events);
        };
        url = Url::parse(&next).map_err(|_| anyhow!("Invalid Outlook continuation."))?;
        // A paging URL can carry a skip token but must never redirect our
        // bearer token or switch the mailbox or calendar.
        ensure!(
            graph_origin(&url)
                && view_calendar(&url).as_deref() == Some(calendar)
                && url.query().is_some(),
            "Unexpected Outlook continuation."
        );
    }
    bail!("Too many Outlook pages. Reduce the sync window.")
}
