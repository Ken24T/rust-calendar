//! calendarView expands series. Each occurrence, including an exception,
//! is already a single appointment and must not gain a local recurrence rule.
use crate::models::event::Event;
use anyhow::{anyhow, ensure, Context, Result};
use chrono::{DateTime, Local, NaiveDateTime, NaiveTime};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct When {
    date_time: String,
    time_zone: String,
}

impl When {
    fn local(self, all_day: bool, original_zone: Option<&str>) -> Result<DateTime<Local>> {
        ensure!(
            self.time_zone == "UTC",
            "Unexpected Outlook response time zone."
        );
        let naive = self
            .date_time
            .trim_end_matches('Z')
            .parse::<NaiveDateTime>()
            .map_err(|_| anyhow!("Invalid Outlook date or time."))?;
        if !all_day {
            return Ok(naive.and_utc().with_timezone(&Local));
        }
        // Graph can return either calendar-date midnights or instants
        // converted from the original zone. Never derive dates from the
        // machine's current offset, including across DST and travel.
        let date = if naive.time() == NaiveTime::MIN {
            naive.date()
        } else {
            let name = match original_zone {
                Some("AUS Eastern Standard Time") => "Australia/Sydney",
                Some("E. Australia Standard Time") => "Australia/Brisbane",
                Some("AUS Central Standard Time") => "Australia/Darwin",
                Some("Cen. Australia Standard Time") => "Australia/Adelaide",
                Some("W. Australia Standard Time") => "Australia/Perth",
                Some("Tasmania Standard Time") => "Australia/Hobart",
                Some(zone) => zone,
                None => "",
            };
            let zone: chrono_tz::Tz = name
                .parse()
                .map_err(|_| anyhow!("Unknown Outlook all-day time zone."))?;
            let original = naive.and_utc().with_timezone(&zone);
            ensure!(
                original.time() == NaiveTime::MIN,
                "Invalid Outlook all-day boundary."
            );
            original.date_naive()
        };
        date.and_time(NaiveTime::MIN)
            .and_local_timezone(Local)
            .earliest()
            .context("Invalid local all-day date.")
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Location {
    display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Occurrence {
    pub id: String,
    #[serde(rename = "type")]
    kind: String,
    is_cancelled: bool,
    is_all_day: Option<bool>,
    start: Option<When>,
    end: Option<When>,
    original_start_time_zone: Option<String>,
    subject: Option<String>,
    sensitivity: Option<String>,
    location: Option<Location>,
    #[serde(rename = "@odata.etag")]
    etag: Option<String>,
    is_organizer: Option<bool>,
    is_online_meeting: Option<bool>,
    is_draft: Option<bool>,
    // Only test emptiness. No attendee names or addresses leave the decoder.
    attendees: Option<Vec<serde::de::IgnoredAny>>,
}

impl Occurrence {
    pub(super) fn edit_tag(&self) -> Option<&str> {
        if self.kind != "singleInstance"
            || self.is_cancelled
            || self.sensitivity.as_deref() != Some("normal")
            || self.is_organizer != Some(true)
            || self.is_online_meeting != Some(false)
            || self.is_draft == Some(true)
            || !self.attendees.as_ref().is_some_and(Vec::is_empty)
        {
            return None;
        }
        let tag = self.etag.as_deref()?;
        let quoted = tag.strip_prefix("W/").unwrap_or(tag);
        (quoted.len() > 2
            && quoted.starts_with('"')
            && quoted.ends_with('"')
            && quoted[1..quoted.len() - 1]
                .bytes()
                .all(|b| b.is_ascii_graphic() && b != b'"'))
        .then_some(tag)
    }

    pub fn into_event(self) -> Result<Option<(String, Event)>> {
        if self.is_cancelled {
            return Ok(None);
        }
        ensure!(
            matches!(
                self.kind.as_str(),
                "singleInstance" | "occurrence" | "exception"
            ),
            "Unexpected Outlook series data."
        );
        let all_day = self.is_all_day.context("Incomplete Outlook event.")?;
        let zone = self.original_start_time_zone.as_deref();
        let start = self
            .start
            .context("Missing Outlook start.")?
            .local(all_day, zone)?;
        let end = self
            .end
            .context("Missing Outlook end.")?
            .local(all_day, zone)?;
        let normal = self.sensitivity.as_deref() == Some("normal");
        let title = if normal {
            self.subject
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "Untitled appointment".into())
        } else {
            "Private appointment".into()
        };
        let mut event = Event::new(title, start, end)
            .map_err(|_| anyhow!("Invalid Outlook event duration."))?;
        event.all_day = all_day;
        if normal {
            event.location = self
                .location
                .and_then(|l| l.display_name)
                .filter(|s| !s.trim().is_empty());
        }
        Ok(Some((self.id, event)))
    }
}
