//! Decode Google Calendar wire data into the sync engine's event identities
//! and local events. A failed conversion rejects the whole page.
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;

use super::dates::{parse_google_recurrence_exceptions, GoogleEventDateTime};
use crate::models::event::Event;

#[derive(Debug, Clone, PartialEq)]
pub struct GoogleInstance {
    pub parent_remote_id: String,
    /// Either an all-day date or a UTC time, in the same form as a detached UID.
    pub original_start: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GoogleRemoteEvent {
    pub remote_event_id: String,
    /// A deletion may only carry the provider's event ID.
    pub external_uid: Option<String>,
    pub instance: Option<GoogleInstance>,
    pub etag: Option<String>,
    pub updated_at: Option<String>,
    pub payload_hash: String,
    pub status: Option<String>,
    pub event: Option<Event>,
}

impl GoogleRemoteEvent {
    pub fn is_cancelled(&self) -> bool {
        self.status.as_deref() == Some("cancelled")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GoogleEventsSyncPayload {
    pub items: Vec<GoogleRemoteEvent>,
    pub next_sync_token: Option<String>,
}

#[cfg(test)]
impl GoogleEventsSyncPayload {
    /// Engine tests also use single-page fixtures with no pagination metadata.
    pub fn parse_events_response_body(body: &str) -> Result<Self> {
        Ok(parse_page(body.as_bytes())?.payload)
    }
}

pub(super) struct Page {
    pub next_page_token: Option<String>,
    pub payload: GoogleEventsSyncPayload,
}

impl Page {
    pub fn into_instance(self, parent_id: &str, uid: &str) -> Result<GoogleRemoteEvent> {
        self.payload
            .items
            .into_iter()
            .find(|event| {
                !event.is_cancelled()
                    && event.external_uid.as_deref() == Some(uid)
                    && event
                        .instance
                        .as_ref()
                        .is_some_and(|instance| instance.parent_remote_id == parent_id)
            })
            .context("Could not find the matching Google occurrence")
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleEventsResponse {
    items: Option<Vec<GoogleEventItem>>,
    next_page_token: Option<String>,
    next_sync_token: Option<String>,
}

pub(super) fn parse_page(body: &[u8]) -> Result<Page> {
    let raw: GoogleEventsResponse =
        serde_json::from_slice(body).context("Failed to parse Google Calendar events response")?;
    let items = raw
        .items
        .unwrap_or_default()
        .into_iter()
        .map(GoogleEventItem::try_into_remote_event)
        .collect::<Result<_>>()?;
    Ok(Page {
        next_page_token: raw.next_page_token,
        payload: GoogleEventsSyncPayload {
            items,
            next_sync_token: raw.next_sync_token,
        },
    })
}

/// GET can return a cancelled event instead of a 404. Check the ID first,
/// even when a deletion has no other fields.
pub(super) fn parse_event(body: &[u8], expected_id: &str) -> Result<Option<GoogleRemoteEvent>> {
    let item: GoogleEventItem =
        serde_json::from_slice(body).context("Failed to parse Google event response")?;
    anyhow::ensure!(
        !item.id.trim().is_empty() && item.id == expected_id,
        "Unexpected Google event ID"
    );
    if item.status.as_deref() == Some("cancelled") {
        return Ok(None);
    }
    item.try_into_remote_event().map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GoogleEventItem {
    id: String,
    etag: Option<String>,
    status: Option<String>,
    summary: Option<String>,
    description: Option<String>,
    location: Option<String>,
    updated: Option<String>,
    #[serde(rename = "iCalUID")]
    i_cal_uid: Option<String>,
    recurrence: Option<Vec<String>>,
    recurring_event_id: Option<String>,
    original_start_time: Option<GoogleEventDateTime>,
    start: Option<GoogleEventDateTime>,
    end: Option<GoogleEventDateTime>,
}

impl GoogleEventItem {
    fn try_into_remote_event(self) -> Result<GoogleRemoteEvent> {
        anyhow::ensure!(!self.id.trim().is_empty(), "Google event has no ID");
        let token = self
            .original_start_time
            .as_ref()
            .map(|start| {
                start
                    .recurrence_id_token()
                    .context("Invalid Google occurrence date")
            })
            .transpose()?;
        let instance = if let Some(parent) = &self.recurring_event_id {
            anyhow::ensure!(
                !parent.trim().is_empty() && parent != &self.id,
                "Invalid Google series ID"
            );
            Some(GoogleInstance {
                parent_remote_id: parent.clone(),
                original_start: token
                    .clone()
                    .context("Google occurrence has no original date")?,
            })
        } else {
            None
        };
        let external_uid = self
            .i_cal_uid
            .as_deref()
            .map(str::trim)
            .filter(|uid| !uid.is_empty())
            .map(|uid| match token {
                Some(start) => format!("{uid}::RID::{start}"),
                None => uid.to_owned(),
            });
        let payload_hash = self.payload_hash()?;
        let is_cancelled = self.status.as_deref() == Some("cancelled");
        let event = if is_cancelled {
            None
        } else {
            anyhow::ensure!(external_uid.is_some(), "Active Google event has no iCalUID");
            Some(self.to_local_event()?)
        };

        Ok(GoogleRemoteEvent {
            remote_event_id: self.id,
            external_uid,
            instance,
            etag: self.etag,
            updated_at: self.updated,
            payload_hash,
            status: self.status,
            event,
        })
    }

    // Preserve the field order and raw date representation used by existing
    // sync metadata, independent of local timezone and display conversion.
    fn payload_hash(&self) -> Result<String> {
        let canonical = serde_json::to_string(&(
            &self.id,
            &self.etag,
            &self.status,
            &self.summary,
            &self.description,
            &self.location,
            &self.updated,
            &self.i_cal_uid,
            &self.recurrence,
            &self.recurring_event_id,
            &self.original_start_time,
            &self.start,
            &self.end,
        ))
        .context("Failed to serialize Google event payload for hashing")?;

        let mut hasher = DefaultHasher::new();
        canonical.hash(&mut hasher);
        Ok(format!("{:x}", hasher.finish()))
    }

    fn to_local_event(&self) -> Result<Event> {
        let start = self
            .start
            .as_ref()
            .ok_or_else(|| anyhow!("Google event missing start time"))?;
        let end = self
            .end
            .as_ref()
            .ok_or_else(|| anyhow!("Google event missing end time"))?;

        let (start_local, all_day) = start.to_local_datetime()?;
        let (end_local, end_all_day) = end.to_local_datetime()?;
        anyhow::ensure!(
            all_day == end_all_day,
            "Google event has mismatched start and end types"
        );

        let mut builder = Event::builder()
            .title(self.summary.as_deref().unwrap_or("Untitled Google event"))
            .start(start_local)
            .end(end_local)
            .all_day(all_day);

        if let Some(description) = self
            .description
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            builder = builder.description(description);
        }
        if let Some(location) = self
            .location
            .as_deref()
            .filter(|value| !value.trim().is_empty())
        {
            builder = builder.location(location);
        }
        if let Some(recurrence_rule) = self
            .recurrence
            .as_ref()
            .and_then(|rules| rules.iter().find(|rule| rule.starts_with("RRULE:")))
            .map(|rule| rule.trim_start_matches("RRULE:").to_string())
        {
            builder = builder.recurrence_rule(recurrence_rule);
        }

        let mut event = builder.build().map_err(|err| anyhow!(err))?;
        event.recurrence_exceptions =
            parse_google_recurrence_exceptions(self.recurrence.as_deref().unwrap_or(&[]))?;

        Ok(event)
    }
}
