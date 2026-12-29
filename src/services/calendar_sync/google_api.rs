//! Google Calendar HTTP transport. Requests and responses are converted
//! in the request and response modules without credentials or a database.
mod dates;
mod request;
mod response;

#[cfg(test)]
mod fixtures;

use std::collections::HashSet;
use std::time::Duration as StdDuration;

use anyhow::{anyhow, Context, Result};
use chrono::{Duration, Local};
use reqwest::blocking::Client;
use reqwest::header::RETRY_AFTER;
use thiserror::Error;

use crate::models::calendar_source::CalendarSource;
pub(super) use request::initial_sync_window;
pub(super) use response::{GoogleEventsSyncPayload, GoogleRemoteEvent};

const GOOGLE_CALENDAR_EVENTS_ENDPOINT: &str = "https://www.googleapis.com/calendar/v3/calendars";
const DEFAULT_GOOGLE_API_BACKOFF_MINUTES: i64 = 15;

#[derive(Debug, Clone, Copy, Error)]
pub enum GoogleCalendarApiError {
    #[error("Google API sync token expired")]
    SyncTokenExpired,
    #[error(
        "Google Calendar API requested backoff ({status_code}); retry after {retry_after_minutes} minute(s)"
    )]
    RetryAfter {
        status_code: u16,
        retry_after_minutes: i64,
    },
}

impl GoogleCalendarApiError {
    /// Keep only the numeric retry advice. Context attached to the original
    /// error can include private request details.
    pub(super) fn backoff(error: &anyhow::Error) -> Option<Self> {
        error
            .downcast_ref::<Self>()
            .copied()
            .filter(|e| matches!(e, Self::RetryAfter { .. }))
    }

    pub fn is_sync_token_expired(&self) -> bool {
        matches!(self, Self::SyncTokenExpired)
    }

    pub fn retry_after_minutes(&self) -> Option<i64> {
        match self {
            Self::RetryAfter {
                retry_after_minutes,
                ..
            } => Some(*retry_after_minutes),
            Self::SyncTokenExpired => None,
        }
    }
}

pub struct GoogleCalendarApiClient {
    client: Client,
    access_token: zeroize::Zeroizing<String>,
}

pub(crate) trait GoogleOutboundWriter {
    fn get_event(
        &self,
        source: &CalendarSource,
        remote_event_id: &str,
    ) -> Result<Option<GoogleRemoteEvent>>;

    fn update_event(
        &self,
        source: &CalendarSource,
        remote_event_id: &str,
        payload_json: &str,
        etag: Option<&str>,
    ) -> Result<GoogleRemoteEvent>;

    fn delete_event(
        &self,
        source: &CalendarSource,
        remote_event_id: &str,
        etag: Option<&str>,
    ) -> Result<()>;

    fn detached_instance(
        &self,
        source: &CalendarSource,
        parent_remote_event_id: &str,
        detached_external_uid: &str,
    ) -> Result<GoogleRemoteEvent>;
}

impl GoogleCalendarApiClient {
    pub fn new(access_token: impl Into<String>) -> Result<Self> {
        let client = Client::builder()
            .timeout(StdDuration::from_secs(30))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .context("Failed to build Google Calendar API HTTP client")?;

        Ok(Self {
            client,
            access_token: zeroize::Zeroizing::new(access_token.into()),
        })
    }

    pub fn fetch_events_incremental(
        &self,
        source: &CalendarSource,
    ) -> Result<GoogleEventsSyncPayload> {
        let calendar_id = Self::calendar_id(source)?;

        // Keep the full query identical on every page of the initial fetch.
        let window = initial_sync_window(source, Local::now())?;
        let url = format!(
            "{}/{}/events",
            GOOGLE_CALENDAR_EVENTS_ENDPOINT,
            urlencoding::encode(&calendar_id)
        );
        collect_pages(|page_token| {
            let mut request = self
                .client
                .get(&url)
                .bearer_auth(self.access_token.as_str())
                .query(&[("showDeleted", "true"), ("maxResults", "2500")]);

            if let Some(sync_token) = source.api_sync_token.as_deref() {
                request = request.query(&[("syncToken", sync_token)]);
            } else if let Some((time_min, time_max)) = &window {
                request = request.query(&[
                    ("timeMin", time_min.as_str()),
                    ("timeMax", time_max.as_str()),
                ]);
            }

            if let Some(page) = page_token {
                request = request.query(&[("pageToken", page)]);
            }

            let response = request
                .send()
                .context("Failed to call Google Calendar events API")?;

            if response.status().as_u16() == 410 {
                return Err(GoogleCalendarApiError::SyncTokenExpired.into());
            }

            check_backoff(response.status().as_u16(), response.headers())?;
            anyhow::ensure!(
                response.status().is_success(),
                "Google Calendar events API failed ({})",
                response.status()
            );

            response::parse_page(
                &response
                    .bytes()
                    .context("Unable to read Google Calendar events response")?,
            )
        })
    }

    fn calendar_id(source: &CalendarSource) -> Result<String> {
        source
            .google_calendar_id()
            .ok_or_else(|| anyhow!("Calendar source does not contain a valid Google calendar ID"))
    }

    fn event_request_url(source: &CalendarSource, remote_event_id: &str) -> Result<String> {
        let calendar_id = Self::calendar_id(source)?;
        Ok(format!(
            "{}/{}/events/{}",
            GOOGLE_CALENDAR_EVENTS_ENDPOINT,
            urlencoding::encode(&calendar_id),
            urlencoding::encode(remote_event_id)
        ))
    }

    fn instances_request_url(source: &CalendarSource, remote_event_id: &str) -> Result<String> {
        let calendar_id = Self::calendar_id(source)?;
        Ok(format!(
            "{}/{}/events/{}/instances",
            GOOGLE_CALENDAR_EVENTS_ENDPOINT,
            urlencoding::encode(&calendar_id),
            urlencoding::encode(remote_event_id)
        ))
    }
}

impl GoogleOutboundWriter for GoogleCalendarApiClient {
    fn get_event(
        &self,
        source: &CalendarSource,
        remote_event_id: &str,
    ) -> Result<Option<GoogleRemoteEvent>> {
        let response = self
            .client
            .get(Self::event_request_url(source, remote_event_id)?)
            .bearer_auth(self.access_token.as_str())
            .send()
            .context("Unable to check the Google event before retry")?;
        check_backoff(response.status().as_u16(), response.headers())?;
        if matches!(response.status().as_u16(), 404 | 410) {
            return Ok(None);
        }
        anyhow::ensure!(
            response.status().is_success(),
            "Google event lookup failed ({})",
            response.status()
        );
        response::parse_event(
            &response
                .bytes()
                .context("Unable to read Google Calendar event lookup response")?,
            remote_event_id,
        )
    }

    fn update_event(
        &self,
        source: &CalendarSource,
        remote_event_id: &str,
        payload_json: &str,
        etag: Option<&str>,
    ) -> Result<GoogleRemoteEvent> {
        let mut request = self
            .client
            .patch(Self::event_request_url(source, remote_event_id)?)
            .bearer_auth(self.access_token.as_str())
            .json(&request::event_body(payload_json)?);
        if let Some(tag) = etag {
            request = request.header(reqwest::header::IF_MATCH, tag);
        }
        let response = request
            .send()
            .context("Failed to call Google Calendar event update API")?;
        check_backoff(response.status().as_u16(), response.headers())?;
        anyhow::ensure!(
            response.status().is_success(),
            "Google Calendar event update failed ({})",
            response.status()
        );
        response::parse_event(
            &response
                .bytes()
                .context("Unable to read Google Calendar event update response")?,
            remote_event_id,
        )?
        .context("Google update returned a cancelled event")
    }

    fn delete_event(
        &self,
        source: &CalendarSource,
        remote_event_id: &str,
        etag: Option<&str>,
    ) -> Result<()> {
        let mut request = self
            .client
            .delete(Self::event_request_url(source, remote_event_id)?)
            .bearer_auth(self.access_token.as_str());
        if let Some(tag) = etag {
            request = request.header(reqwest::header::IF_MATCH, tag);
        }
        let response = request
            .send()
            .context("Failed to call Google Calendar event delete API")?;
        check_backoff(response.status().as_u16(), response.headers())?;
        anyhow::ensure!(
            response.status().is_success() || matches!(response.status().as_u16(), 404 | 410),
            "Google Calendar event delete failed ({})",
            response.status()
        );
        Ok(())
    }

    fn detached_instance(
        &self,
        source: &CalendarSource,
        parent_remote_event_id: &str,
        detached_external_uid: &str,
    ) -> Result<GoogleRemoteEvent> {
        let url = Self::instances_request_url(source, parent_remote_event_id)?;
        let (time_min, time_max) = request::instance_window(detached_external_uid)?;
        let response = self
            .client
            .get(url)
            .bearer_auth(self.access_token.as_str())
            .query(&[
                ("showDeleted", "true"),
                ("timeMin", time_min.as_str()),
                ("timeMax", time_max.as_str()),
                ("maxResults", "250"),
            ])
            .send()
            .context("Failed to call Google Calendar instances API")?;
        check_backoff(response.status().as_u16(), response.headers())?;

        anyhow::ensure!(
            response.status().is_success(),
            "Google Calendar instances API failed ({})",
            response.status()
        );

        response::parse_page(
            &response
                .bytes()
                .context("Unable to read Google Calendar instances response")?,
        )?
        .into_instance(parent_remote_event_id, detached_external_uid)
    }
}

/// Return only a complete set of changes. If any request or conversion
/// fails, the caller receives neither partial events nor a new sync token.
fn collect_pages(
    mut fetch: impl FnMut(Option<&str>) -> Result<response::Page>,
) -> Result<GoogleEventsSyncPayload> {
    let mut page_token = None;
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    loop {
        let page = fetch(page_token.as_deref())?;
        validate_sync_page(&page, &mut seen)?;
        items.extend(page.payload.items);
        page_token = page.next_page_token;
        if page_token.is_none() {
            return Ok(GoogleEventsSyncPayload {
                items,
                next_sync_token: page.payload.next_sync_token,
            });
        }
    }
}

// A partial list must never replace the last good sync token. Instance
// searches also return a list but are not part of the sync cursor chain.
fn validate_sync_page(page: &response::Page, seen: &mut HashSet<String>) -> Result<()> {
    match (&page.next_page_token, &page.payload.next_sync_token) {
        (Some(token), None) if !token.trim().is_empty() && seen.insert(token.clone()) => Ok(()),
        (None, Some(token)) if !token.trim().is_empty() => Ok(()),
        _ => Err(anyhow!("Incomplete or repeated Google Calendar sync page")),
    }
}

fn check_backoff(status_code: u16, headers: &reqwest::header::HeaderMap) -> Result<()> {
    if matches!(status_code, 429 | 503) {
        let value = headers
            .get(RETRY_AFTER)
            .and_then(|value| value.to_str().ok());
        return Err(GoogleCalendarApiError::RetryAfter {
            status_code,
            retry_after_minutes: parse_retry_after_minutes(value)
                .unwrap_or(DEFAULT_GOOGLE_API_BACKOFF_MINUTES),
        }
        .into());
    }
    Ok(())
}

fn parse_retry_after_minutes(value: Option<&str>) -> Option<i64> {
    let raw = value?.trim();
    if raw.is_empty() {
        return None;
    }

    let seconds: i64 = raw.parse().ok()?;
    if seconds <= 0 {
        return Some(1);
    }

    let minutes = seconds.checked_add(59)? / 60;
    // An out-of-range header takes the usual missing-header fallback.
    Local::now().checked_add_signed(Duration::try_minutes(minutes)?)?;
    Some(minutes)
}

#[cfg(test)]
mod tests {
    use super::{parse_retry_after_minutes, GoogleCalendarApiError};

    #[test]
    fn incremental_sync_requires_distinct_pages_and_a_final_cursor() {
        let mut seen = std::collections::HashSet::new();
        let mut page = super::response::parse_page(b"{}").unwrap();
        assert!(super::validate_sync_page(&page, &mut seen).is_err());
        page.next_page_token = Some("page-2".into());
        super::validate_sync_page(&page, &mut seen).unwrap();
        assert!(super::validate_sync_page(&page, &mut seen).is_err());
        page.payload.next_sync_token = Some("next".into());
        assert!(super::validate_sync_page(&page, &mut seen).is_err());
        page.next_page_token = None;
        super::validate_sync_page(&page, &mut seen).unwrap();
        page.payload.next_sync_token = Some(String::new());
        assert!(super::validate_sync_page(&page, &mut seen).is_err());
    }

    #[test]
    fn incremental_sync_discards_earlier_changes_if_the_last_page_cannot_convert() {
        let first = br#"{"items":[{"id":"gone","status":"cancelled"}],"nextPageToken":"page2"}"#;
        let invalid = br#"{"items":[{"id":"broken","iCalUID":"event"}],"nextSyncToken":"new"}"#;
        let valid = br#"{"items":[{"id":"updated","iCalUID":"event","start":{"date":"2027-01-07"},
            "end":{"date":"2027-01-08"}}],"nextSyncToken":"new"}"#;
        let collect = |last: &[u8]| {
            super::collect_pages(|token| match token {
                None => super::response::parse_page(first),
                Some("page2") => super::response::parse_page(last),
                _ => panic!("unexpected page token"),
            })
        };
        assert!(collect(invalid).is_err());
        let page = collect(valid).unwrap();
        assert_eq!(page.items.len(), 2);
        assert!(page.items[0].is_cancelled());
        assert_eq!(page.items[1].remote_event_id, "updated");
        assert_eq!(page.next_sync_token.as_deref(), Some("new"));
    }

    #[test]
    fn api_backoff_preserves_the_delay_only_for_throttled_responses() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(super::RETRY_AFTER, "2700".parse().unwrap());
        for code in [200, 404, 410, 412] {
            super::check_backoff(code, &headers).unwrap();
        }
        for code in [429, 503] {
            let error = super::check_backoff(code, &headers).unwrap_err();
            let backoff = GoogleCalendarApiError::backoff(&error).unwrap();
            assert_eq!(backoff.retry_after_minutes(), Some(45));
        }
        headers.clear();
        let error = super::check_backoff(503, &headers).unwrap_err();
        assert_eq!(
            GoogleCalendarApiError::backoff(&error)
                .unwrap()
                .retry_after_minutes(),
            Some(super::DEFAULT_GOOGLE_API_BACKOFF_MINUTES)
        );
    }

    #[test]
    fn parse_retry_after_minutes_rounds_seconds_up_to_minutes() {
        assert_eq!(parse_retry_after_minutes(Some("9223372036854775807")), None);
        assert_eq!(parse_retry_after_minutes(Some("1")), Some(1));
        assert_eq!(parse_retry_after_minutes(Some("61")), Some(2));
        assert_eq!(parse_retry_after_minutes(Some("120")), Some(2));
    }

    #[test]
    fn google_api_error_exposes_retry_after_minutes() {
        let error = GoogleCalendarApiError::RetryAfter {
            status_code: 429,
            retry_after_minutes: 25,
        };

        assert_eq!(error.retry_after_minutes(), Some(25));
        assert!(!error.is_sync_token_expired());
        assert!(GoogleCalendarApiError::SyncTokenExpired.is_sync_token_expired());
    }
}
