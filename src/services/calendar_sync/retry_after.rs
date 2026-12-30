//! Convert a provider's Retry-After seconds to scheduler minutes.
use chrono::{Duration, Local};

pub(super) fn parse_retry_after_minutes(value: Option<&str>) -> Option<i64> {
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
