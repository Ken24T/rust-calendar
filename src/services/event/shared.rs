use chrono::{DateTime, Local};
use rusqlite::{self, Result};

pub(crate) fn serialize_exceptions(exceptions: Option<&Vec<DateTime<Local>>>) -> Option<String> {
    exceptions.map(|dates| {
        let serialized: Vec<String> = dates.iter().map(|dt| dt.to_rfc3339()).collect();
        serde_json::to_string(&serialized).unwrap_or_default()
    })
}

pub(super) fn deserialize_exceptions(
    json: Option<String>,
    all_day: bool,
) -> Result<Option<Vec<DateTime<Local>>>> {
    let Some(json) = json else {
        return Ok(None);
    };

    let dates: Vec<String> = serde_json::from_str(&json)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let parsed = dates
        .into_iter()
        .filter_map(|value| event_datetime(value, all_day).ok())
        .collect();

    Ok(Some(parsed))
}

pub(super) fn event_datetime(value: String, all_day: bool) -> Result<DateTime<Local>> {
    let dt = DateTime::parse_from_rfc3339(&value)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    if all_day {
        // An all-day date stays on the same day when the user changes zones.
        if let Some(local) =
            super::recurrence::utils::resolve_local_datetime(dt.date_naive(), dt.time())
        {
            return Ok(local);
        }
    }
    Ok(dt.with_timezone(&Local))
}
