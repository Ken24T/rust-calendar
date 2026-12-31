//! Event helper utilities for calendar views.
//!
//! Shared event filtering, visible date and time ranges, sync-event detection
//! and countdown menu state logic.

use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use std::collections::HashSet;
use std::sync::Arc;

use crate::models::event::Event;
use crate::services::calendar_sync::mapping::EventSyncMapService;
use crate::services::database::Database;

use super::{CountdownMenuState, CountdownRequest};

impl CountdownRequest {
    pub fn from_event(event: &Event) -> Self {
        let location_label = event
            .location
            .as_deref()
            .map(str::trim)
            .filter(|loc| !loc.is_empty())
            .map(|loc| loc.to_string());

        Self {
            event_id: event.id,
            title: event.title.clone(),
            start_at: event.start,
            end_at: event.end,
            color: event.color.clone(),
            body: event.description.clone(),
            display_label: location_label,
            category_id: None,
        }
    }
}

/// Returns the start/end timestamps for the portion of `event` that should appear on `date`.
/// This clamps long multi-day events to the original time-of-day window so they only fill
/// the slots that correspond to their configured duration.
pub fn event_time_segment_for_date(
    event: &Event,
    date: NaiveDate,
) -> Option<(NaiveDateTime, NaiveDateTime)> {
    let event_start = event.start.naive_local();
    let event_end = event.end.naive_local();

    if date < event_start.date() || date > event_end.date() {
        return None;
    }

    if event_start.date() == event_end.date() {
        return if date == event_start.date() {
            Some((event_start, event_end))
        } else {
            None
        };
    }

    let day_start = date.and_hms_opt(0, 0, 0).unwrap();
    let day_end = day_start + Duration::days(1);

    let segment_start = event_start.max(day_start);
    let segment_end = event_end.min(day_end);

    let mut adjusted_start = segment_start;
    let mut adjusted_end = segment_end;

    if event_end.time() >= event_start.time() {
        let daily_start = date.and_time(event_start.time());
        let daily_end = date.and_time(event_end.time());
        adjusted_start = adjusted_start.max(daily_start);
        adjusted_end = adjusted_end.min(daily_end);
    }

    if adjusted_start < adjusted_end {
        Some((adjusted_start, adjusted_end))
    } else if segment_start < segment_end {
        Some((segment_start, segment_end))
    } else {
        None
    }
}

pub fn countdown_menu_state(
    event: &Event,
    active_countdown_events: &HashSet<i64>,
    now: DateTime<Local>,
) -> CountdownMenuState {
    if event.start <= now {
        return CountdownMenuState::Hidden;
    }

    let timer_exists = event
        .id
        .map(|id| active_countdown_events.contains(&id))
        .unwrap_or(false);

    if timer_exists {
        CountdownMenuState::Active
    } else {
        CountdownMenuState::Available
    }
}

/// Filter events by category if a filter is active.
/// Returns only events whose category matches the filter.
/// If filter is None, all events pass through.
pub fn filter_events_by_category(events: Vec<Event>, filter: Option<&str>) -> Vec<Event> {
    match filter {
        None => events,
        Some(category) => events
            .into_iter()
            .filter(|e| e.category.as_deref() == Some(category))
            .collect(),
    }
}

/// A multi-day timed booking belongs in the ribbon when it covers a
/// complete local date. Count midnights so daylight saving does not turn a
/// short overnight appointment into a full day or exclude a 23-hour Sunday.
pub fn is_ribbon_event(event: &Event) -> bool {
    if event.all_day {
        return true;
    }
    let midnights = (event.end.date_naive() - event.start.date_naive()).num_days();
    midnights >= 2
        || (midnights == 1
            && event.start.time() == NaiveTime::MIN
            && event.end.time() != NaiveTime::MIN)
}

pub fn event_display_end_date(event: &Event) -> NaiveDate {
    let start_date = event.start.date_naive();
    let end_date = event.end.date_naive();

    let midnight = NaiveTime::from_hms_opt(0, 0, 0).unwrap();
    if event.end.time() == midnight && end_date > start_date {
        end_date.pred_opt().unwrap_or(end_date)
    } else {
        end_date
    }
}

pub fn event_covers_date(event: &Event, date: NaiveDate) -> bool {
    let start_date = event.start.date_naive();
    let end_date = event_display_end_date(event);
    date >= start_date && date <= end_date
}

/// All segments of an all-day event stay bright through its final local date.
pub(crate) fn event_is_past(event: &Event, now: DateTime<Local>) -> bool {
    if event.all_day {
        event_display_end_date(event) < now.date_naive()
    } else {
        event.end < now
    }
}

pub fn load_synced_event_ids(database: &'static Database, source_id: Option<i64>) -> HashSet<i64> {
    let service = EventSyncMapService::new(database.connection());
    let ids_result = match source_id {
        Some(source_id) => service.list_synced_local_event_ids_for_enabled_source(source_id),
        None => service.list_synced_local_event_ids_for_enabled_sources(),
    };

    match ids_result {
        Ok(ids) => ids,
        Err(err) => {
            log::warn!("Failed to load synced event IDs: {}", err);
            HashSet::new()
        }
    }
}

#[derive(Clone)]
struct ReadOnlyIds {
    source: Option<i64>,
    stamp: crate::services::database::ChangeStamp,
    ids: Arc<HashSet<i64>>,
}

fn access_key() -> egui::Id {
    egui::Id::new("calendar_read_only_ids")
}

pub(crate) fn clear_read_only_ids(ctx: &egui::Context) {
    ctx.data_mut(|data| data.remove::<ReadOnlyIds>(access_key()));
}

/// Display hints only. The edit service still checks ownership within its
/// write transaction. Keep a single source selection per calendar window.
pub fn load_read_only_synced_event_ids(
    ctx: &egui::Context,
    database: &Database,
    source_id: Option<i64>,
) -> Arc<HashSet<i64>> {
    let stamp = database.change_stamp();
    let key = access_key();
    if let Some(cached) = ctx.data(|data| data.get_temp::<ReadOnlyIds>(key)) {
        if Some(cached.stamp) == stamp && cached.source == source_id {
            return cached.ids;
        }
    }
    let service = EventSyncMapService::new(database.connection());
    let ids_result = match source_id {
        Some(source_id) => {
            service.list_read_only_synced_local_event_ids_for_enabled_source(source_id)
        }
        None => service.list_non_editable_event_ids(),
    };

    match ids_result {
        Ok(ids) => {
            let ids = Arc::new(ids);
            if let Some(stamp) = stamp {
                let entry = ReadOnlyIds {
                    source: source_id,
                    stamp,
                    ids: Arc::clone(&ids),
                };
                ctx.data_mut(|data| data.insert_temp(key, entry));
            }
            ids
        }
        Err(err) => {
            log::warn!("Failed to load read-only synced event IDs: {}", err);
            Arc::default()
        }
    }
}

pub fn is_synced_event(event_id: Option<i64>, synced_event_ids: &HashSet<i64>) -> bool {
    event_id
        .map(|id| synced_event_ids.contains(&id))
        .unwrap_or(false)
}

pub fn filter_events_by_sync_scope(
    events: Vec<Event>,
    database: &'static Database,
    synced_only: bool,
    synced_source_id: Option<i64>,
) -> Vec<Event> {
    if !synced_only && synced_source_id.is_none() {
        return events;
    }

    let selected_synced_ids = load_synced_event_ids(database, synced_source_id);

    if synced_only {
        return events
            .into_iter()
            .filter(|event| is_synced_event(event.id, &selected_synced_ids))
            .collect();
    }

    // The selected source must be enabled, but a paused source still owns
    // its events. Never classify its cached appointments as local.
    let all_synced_ids =
        match EventSyncMapService::new(database.connection()).list_synced_local_event_ids() {
            Ok(ids) => ids,
            Err(err) => {
                log::warn!(
                    "Could not distinguish local and synced appointments: {}",
                    err
                );
                return Vec::new();
            }
        };
    events
        .into_iter()
        .filter(|event| {
            is_synced_event(event.id, &selected_synced_ids)
                || !is_synced_event(event.id, &all_synced_ids)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};
    use rusqlite::params;

    fn make_event(title: &str, category: Option<&str>) -> Event {
        let start = Local.with_ymd_and_hms(2025, 1, 15, 10, 0, 0).unwrap();
        let end = Local.with_ymd_and_hms(2025, 1, 15, 11, 0, 0).unwrap();
        Event {
            id: None,
            title: title.to_string(),
            description: None,
            location: None,
            start,
            end,
            all_day: false,
            category: category.map(|s| s.to_string()),
            color: None,
            recurrence_rule: None,
            recurrence_exceptions: None,
            created_at: None,
            updated_at: None,
        }
    }

    #[test]
    fn test_filter_events_no_filter_passes_all() {
        let events = vec![
            make_event("Work Event", Some("Work")),
            make_event("Personal Event", Some("Personal")),
            make_event("No Category", None),
        ];

        let result = filter_events_by_category(events, None);
        assert_eq!(result.len(), 3);
    }

    #[test]
    fn test_filter_events_with_category_filter() {
        let events = vec![
            make_event("Work Event 1", Some("Work")),
            make_event("Personal Event", Some("Personal")),
            make_event("Work Event 2", Some("Work")),
            make_event("No Category", None),
        ];

        let result = filter_events_by_category(events, Some("Work"));
        assert_eq!(result.len(), 2);
        assert!(result.iter().all(|e| e.category.as_deref() == Some("Work")));
    }

    #[test]
    fn test_filter_events_no_matches() {
        let events = vec![
            make_event("Work Event", Some("Work")),
            make_event("Personal Event", Some("Personal")),
        ];

        let result = filter_events_by_category(events, Some("Birthday"));
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_filter_events_empty_list() {
        let events: Vec<Event> = vec![];

        let result = filter_events_by_category(events, Some("Work"));
        assert_eq!(result.len(), 0);
    }

    #[test]
    fn test_is_synced_event_detects_membership() {
        let mut synced = HashSet::new();
        synced.insert(42);

        assert!(is_synced_event(Some(42), &synced));
        assert!(!is_synced_event(Some(7), &synced));
        assert!(!is_synced_event(None, &synced));
    }

    #[test]
    fn test_load_read_only_synced_event_ids_excludes_writable_sync_events() {
        let db = Box::leak(Box::new(Database::new(":memory:").unwrap()));
        db.initialize_schema().unwrap();

        let conn = db.connection();
        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes, sync_capability)
             VALUES (?1, 'google_ics', ?2, 1, 15, ?3)",
            params![
                "RO",
                "https://calendar.google.com/calendar/ical/ro/basic.ics",
                crate::models::calendar_source::SYNC_CAPABILITY_READ_ONLY,
            ],
        )
        .unwrap();
        let read_only_source_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes, sync_capability)
             VALUES (?1, 'google_ics', ?2, 1, 15, ?3)",
            params![
                "RW",
                "https://calendar.google.com/calendar/ical/rw/basic.ics",
                crate::models::calendar_source::SYNC_CAPABILITY_READ_WRITE,
            ],
        )
        .unwrap();
        let writable_source_id = conn.last_insert_rowid();

        for (id, title) in [(201_i64, "RO Event"), (202_i64, "RW Event")] {
            conn.execute(
                "INSERT INTO events (id, title, start_datetime, end_datetime, is_all_day)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![
                    id,
                    title,
                    "2026-03-10T09:00:00+00:00",
                    "2026-03-10T10:00:00+00:00"
                ],
            )
            .unwrap();
        }

        conn.execute(
            "INSERT INTO event_sync_map (source_id, external_uid, local_event_id)
             VALUES (?1, 'uid-ro', ?2)",
            params![read_only_source_id, 201_i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO event_sync_map (source_id, external_uid, local_event_id)
             VALUES (?1, 'uid-rw', ?2)",
            params![writable_source_id, 202_i64],
        )
        .unwrap();

        let read_only_ids = load_read_only_synced_event_ids(&egui::Context::default(), db, None);
        assert!(read_only_ids.contains(&201));
        assert!(!read_only_ids.contains(&202));
    }

    #[test]
    fn test_filter_events_by_sync_scope_selected_source_plus_local() {
        let db = Box::leak(Box::new(Database::new(":memory:").unwrap()));
        db.initialize_schema().unwrap();

        let conn = db.connection();
        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes)
             VALUES (?1, ?2, ?3, 1, 15)",
            params![
                "Den",
                "google_ics",
                "https://calendar.google.com/calendar/ical/den/basic.ics"
            ],
        )
        .unwrap();
        let den_source_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes)
             VALUES (?1, ?2, ?3, 1, 15)",
            params![
                "Birthdays",
                "google_ics",
                "https://calendar.google.com/calendar/ical/birthdays/basic.ics"
            ],
        )
        .unwrap();
        let birthday_source_id = conn.last_insert_rowid();

        let mut den_event = make_event("Den synced", None);
        den_event.id = Some(101);
        let mut birthday_event = make_event("Birthday synced", None);
        birthday_event.id = Some(102);
        let mut local_event = make_event("Local", None);
        local_event.id = Some(103);

        for (id, title) in [
            (101_i64, "Den synced"),
            (102_i64, "Birthday synced"),
            (103_i64, "Local"),
        ] {
            conn.execute(
                "INSERT INTO events (id, title, start_datetime, end_datetime, is_all_day)
                 VALUES (?1, ?2, ?3, ?4, 0)",
                params![
                    id,
                    title,
                    "2026-02-27T09:00:00+10:00",
                    "2026-02-27T10:00:00+10:00"
                ],
            )
            .unwrap();
        }

        conn.execute(
            "INSERT INTO event_sync_map (source_id, external_uid, local_event_id)
             VALUES (?1, ?2, ?3)",
            params![den_source_id, "uid-den", 101_i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO event_sync_map (source_id, external_uid, local_event_id)
             VALUES (?1, ?2, ?3)",
            params![birthday_source_id, "uid-bday", 102_i64],
        )
        .unwrap();

        let filtered = filter_events_by_sync_scope(
            vec![den_event, birthday_event, local_event],
            db,
            false,
            Some(den_source_id),
        );

        let ids: HashSet<i64> = filtered.into_iter().filter_map(|event| event.id).collect();
        assert!(ids.contains(&101));
        assert!(ids.contains(&103));
        assert!(!ids.contains(&102));
    }

    #[test]
    fn paused_outlook_stays_read_only_and_out_of_other_calendar_filters() {
        let db = Box::leak(Box::new(Database::new(":memory:").unwrap()));
        db.initialize_schema().unwrap();
        let conn = db.connection();
        conn.execute_batch(
            "INSERT INTO calendar_sources (id,name,source_type,ics_url,enabled)
             VALUES (1,'Home','google_ics','https://calendar.google.com/calendar/ical/home/public/basic.ics',1),
                    (2,'Work','microsoft_graph','',0);",
        ).unwrap();
        let store = crate::services::event::EventService::new(conn);
        let home = store.create(make_event("Home", None)).unwrap();
        let work = store.create(make_event("Work", None)).unwrap();
        let local = store.create(make_event("Local", None)).unwrap();
        conn.execute(
            "INSERT INTO event_sync_map(source_id,external_uid,local_event_id)
            VALUES(1,'same',?1),(2,'same',?2)",
            params![home.id, work.id],
        )
        .unwrap();
        let all = vec![home.clone(), work.clone(), local.clone()];
        assert!(
            load_read_only_synced_event_ids(&egui::Context::default(), db, None)
                .contains(&work.id.unwrap())
        );
        assert_eq!(
            filter_events_by_sync_scope(all.clone(), db, false, None),
            all
        );
        assert_eq!(
            filter_events_by_sync_scope(all.clone(), db, false, Some(1)),
            vec![home.clone(), local]
        );
        assert_eq!(
            filter_events_by_sync_scope(all, db, true, Some(1)),
            vec![home]
        );
    }

    #[test]
    fn test_countdown_menu_state_hidden_for_non_future_event() {
        let event = make_event("Past Event", Some("Work"));
        let active = HashSet::new();

        let now = event.start + Duration::minutes(1);
        assert_eq!(
            countdown_menu_state(&event, &active, now),
            CountdownMenuState::Hidden
        );
    }

    #[test]
    fn test_countdown_menu_state_active_when_existing_card_found() {
        let mut event = make_event("Future Event", Some("Work"));
        event.id = Some(9);

        let mut active = HashSet::new();
        active.insert(9);

        let now = event.start - Duration::minutes(1);
        assert_eq!(
            countdown_menu_state(&event, &active, now),
            CountdownMenuState::Active
        );
    }

    #[test]
    fn test_countdown_menu_state_available_for_future_without_card() {
        let mut event = make_event("Future Event", Some("Work"));
        event.id = Some(9);

        let active = HashSet::new();
        let now = event.start - Duration::minutes(1);
        assert_eq!(
            countdown_menu_state(&event, &active, now),
            CountdownMenuState::Available
        );
    }

    #[test]
    fn test_is_ribbon_event_for_all_day_event() {
        let mut event = make_event("All Day", Some("Work"));
        event.all_day = true;

        assert!(is_ribbon_event(&event));
    }

    #[test]
    fn test_is_ribbon_event_false_for_multi_day_timed_event() {
        let start = Local.with_ymd_and_hms(2025, 1, 15, 22, 0, 0).unwrap();
        let end = Local.with_ymd_and_hms(2025, 1, 16, 23, 0, 0).unwrap();
        let event = Event {
            id: None,
            title: "Overnight".to_string(),
            description: None,
            location: None,
            start,
            end,
            all_day: false,
            category: Some("Work".to_string()),
            color: None,
            recurrence_rule: None,
            recurrence_exceptions: None,
            created_at: None,
            updated_at: None,
        };

        assert!(!is_ribbon_event(&event));
    }

    #[test]
    fn test_is_ribbon_event_false_for_short_overnight_event() {
        let start = Local.with_ymd_and_hms(2025, 1, 15, 22, 0, 0).unwrap();
        let end = Local.with_ymd_and_hms(2025, 1, 16, 2, 0, 0).unwrap();
        let event = Event {
            id: None,
            title: "Short Overnight".to_string(),
            description: None,
            location: None,
            start,
            end,
            all_day: false,
            category: Some("Work".to_string()),
            color: None,
            recurrence_rule: None,
            recurrence_exceptions: None,
            created_at: None,
            updated_at: None,
        };

        assert!(!is_ribbon_event(&event));
    }

    #[test]
    fn test_is_ribbon_event_false_for_single_day_timed_event() {
        let event = make_event("Single Day", Some("Work"));

        assert!(!is_ribbon_event(&event));
    }

    #[test]
    fn test_event_display_end_date_treats_all_day_midnight_end_as_exclusive() {
        let start = Local.with_ymd_and_hms(2026, 2, 23, 0, 0, 0).unwrap();
        let end = Local.with_ymd_and_hms(2026, 2, 24, 0, 0, 0).unwrap();
        let event = Event {
            id: None,
            title: "All-day one day".to_string(),
            description: None,
            location: None,
            start,
            end,
            all_day: true,
            category: None,
            color: None,
            recurrence_rule: None,
            recurrence_exceptions: None,
            created_at: None,
            updated_at: None,
        };

        assert_eq!(event_display_end_date(&event), start.date_naive());
    }

    #[test]
    fn test_event_display_end_date_keeps_timed_event_end_date() {
        let start = Local.with_ymd_and_hms(2026, 2, 23, 22, 0, 0).unwrap();
        let end = Local.with_ymd_and_hms(2026, 2, 24, 2, 0, 0).unwrap();
        let event = Event {
            id: None,
            title: "Timed overnight".to_string(),
            description: None,
            location: None,
            start,
            end,
            all_day: false,
            category: None,
            color: None,
            recurrence_rule: None,
            recurrence_exceptions: None,
            created_at: None,
            updated_at: None,
        };

        assert_eq!(event_display_end_date(&event), end.date_naive());
    }
}
