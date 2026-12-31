#![allow(dead_code)]

use serde::{Deserialize, Serialize};

pub const GOOGLE_ICS_SOURCE_TYPE: &str = "google_ics";
pub const MICROSOFT_GRAPH_SOURCE_TYPE: &str = "microsoft_graph";
pub const SYNC_CAPABILITY_READ_ONLY: &str = "read_only";
pub const SYNC_CAPABILITY_READ_WRITE: &str = "read_write";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarSource {
    pub id: Option<i64>,
    pub name: String,
    pub source_type: String,
    pub ics_url: String,
    pub enabled: bool,
    pub poll_interval_minutes: i64,
    pub sync_past_days: i64,
    pub sync_future_days: i64,
    pub last_sync_at: Option<String>,
    pub last_sync_status: Option<String>,
    pub last_error: Option<String>,
    pub sync_capability: String,
    pub api_sync_token: Option<String>,
    pub last_push_at: Option<String>,
}

// Private URLs and incremental sync tokens never belong in diagnostics.
impl std::fmt::Debug for CalendarSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CalendarSource")
            .field("id", &self.id)
            .field("enabled", &self.enabled)
            .field("sync_capability", &self.sync_capability)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SyncRoute {
    GoogleFeed,
    GoogleApi,
    Outlook,
}

impl CalendarSource {
    pub(crate) fn route(&self) -> Result<SyncRoute, String> {
        match (self.source_type.as_str(), self.sync_capability.as_str()) {
            (GOOGLE_ICS_SOURCE_TYPE, SYNC_CAPABILITY_READ_ONLY) => Ok(SyncRoute::GoogleFeed),
            (GOOGLE_ICS_SOURCE_TYPE, SYNC_CAPABILITY_READ_WRITE) => Ok(SyncRoute::GoogleApi),
            (
                MICROSOFT_GRAPH_SOURCE_TYPE,
                SYNC_CAPABILITY_READ_ONLY | SYNC_CAPABILITY_READ_WRITE,
            ) if self.ics_url.is_empty() && self.api_sync_token.is_none() => Ok(SyncRoute::Outlook),
            _ => Err("Unsupported calendar provider or access mode".to_owned()),
        }
    }

    pub fn is_outlook(&self) -> bool {
        self.source_type == MICROSOFT_GRAPH_SOURCE_TYPE
    }

    pub(crate) fn outlook_edits(&self) -> bool {
        self.is_outlook() && self.sync_capability == SYNC_CAPABILITY_READ_WRITE
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.source_type == GOOGLE_ICS_SOURCE_TYPE
            && !Self::is_valid_google_ics_url(&self.ics_url)
        {
            return Err("Calendar source URL must be a valid Google Calendar ICS URL".to_string());
        }
        self.validate_settings()
    }

    pub(crate) fn validate_settings(&self) -> Result<(), String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Calendar source name cannot be empty".to_string());
        }

        self.route()?;

        if self.poll_interval_minutes <= 0 {
            return Err("Poll interval must be greater than 0 minutes".to_string());
        }

        if self.sync_past_days < 0 {
            return Err("Past sync window must be 0 days or greater".to_string());
        }

        if self.sync_future_days <= 0 {
            return Err("Future sync window must be greater than 0 days".to_string());
        }

        Ok(())
    }

    pub fn is_valid_google_ics_url(url: &str) -> bool {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return false;
        }

        trimmed.starts_with("https://calendar.google.com/calendar/ical/")
            && trimmed.ends_with(".ics")
    }

    pub fn google_calendar_id(&self) -> Option<String> {
        Self::extract_google_calendar_id(&self.ics_url)
    }

    pub fn extract_google_calendar_id(url: &str) -> Option<String> {
        let trimmed = url.trim();
        let marker = "/calendar/ical/";
        let start = trimmed.find(marker)? + marker.len();
        let remainder = &trimmed[start..];
        let encoded_calendar_id = remainder.split('/').next()?.trim();
        if encoded_calendar_id.is_empty() {
            return None;
        }

        urlencoding::decode(encoded_calendar_id)
            .ok()
            .map(|value| value.into_owned())
            .filter(|value| !value.trim().is_empty())
    }
}

impl Default for CalendarSource {
    fn default() -> Self {
        Self {
            id: None,
            name: String::new(),
            source_type: GOOGLE_ICS_SOURCE_TYPE.to_string(),
            ics_url: String::new(),
            enabled: true,
            poll_interval_minutes: 15,
            sync_past_days: 90,
            sync_future_days: 365,
            last_sync_at: None,
            last_sync_status: None,
            last_error: None,
            sync_capability: SYNC_CAPABILITY_READ_ONLY.to_string(),
            api_sync_token: None,
            last_push_at: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CalendarSource, GOOGLE_ICS_SOURCE_TYPE, SYNC_CAPABILITY_READ_ONLY};

    fn valid_source() -> CalendarSource {
        CalendarSource {
            id: None,
            name: "Personal Google".to_string(),
            source_type: GOOGLE_ICS_SOURCE_TYPE.to_string(),
            ics_url: "https://calendar.google.com/calendar/ical/test%40gmail.com/private-abc123/basic.ics".to_string(),
            enabled: true,
            poll_interval_minutes: 15,
            sync_past_days: 90,
            sync_future_days: 365,
            last_sync_at: None,
            last_sync_status: None,
            last_error: None,
            sync_capability: SYNC_CAPABILITY_READ_ONLY.to_string(),
            api_sync_token: None,
            last_push_at: None,
        }
    }

    #[test]
    fn test_validate_valid_source() {
        let source = valid_source();
        assert!(source.validate().is_ok());
    }

    #[test]
    fn test_validate_empty_name() {
        let source = CalendarSource {
            name: "  ".to_string(),
            ..valid_source()
        };
        assert!(source.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_source_type() {
        let source = CalendarSource {
            source_type: "other".to_string(),
            ..valid_source()
        };
        assert!(source.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_url() {
        let source = CalendarSource {
            ics_url: "https://example.com/calendar.ics".to_string(),
            ..valid_source()
        };
        assert!(source.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_poll_interval() {
        let source = CalendarSource {
            poll_interval_minutes: 0,
            ..valid_source()
        };
        assert!(source.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_past_window() {
        let source = CalendarSource {
            sync_past_days: -1,
            ..valid_source()
        };
        assert!(source.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_future_window() {
        let source = CalendarSource {
            sync_future_days: 0,
            ..valid_source()
        };
        assert!(source.validate().is_err());
    }

    #[test]
    fn test_validate_invalid_sync_capability() {
        let source = CalendarSource {
            sync_capability: "invalid".to_string(),
            ..valid_source()
        };
        assert!(source.validate().is_err());
    }

    #[test]
    fn test_google_ics_url_validation() {
        assert!(CalendarSource::is_valid_google_ics_url(
            "https://calendar.google.com/calendar/ical/debp200517%40gmail.com/public/basic.ics"
        ));
        assert!(CalendarSource::is_valid_google_ics_url(
            "https://calendar.google.com/calendar/ical/debp200517%40gmail.com/private-abcdef/basic.ics"
        ));
        assert!(!CalendarSource::is_valid_google_ics_url(
            "http://calendar.google.com/calendar/ical/debp200517%40gmail.com/public/basic.ics"
        ));
        assert!(!CalendarSource::is_valid_google_ics_url(
            "https://example.com/calendar.ics"
        ));
    }

    #[test]
    fn test_extract_google_calendar_id() {
        let calendar_id = CalendarSource::extract_google_calendar_id(
            "https://calendar.google.com/calendar/ical/test%40gmail.com/private-abcdef/basic.ics",
        );

        assert_eq!(calendar_id.as_deref(), Some("test@gmail.com"));
    }
}
