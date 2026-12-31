//! Reconcile only a complete, validated read-only snapshot. No provider I/O
//! inside the transaction, and no writes during preview.
use super::{
    CalendarSource, CalendarSyncEngine, Event, EventService, EventSyncMap, EventSyncMapService,
    SyncRunResult,
};
use crate::services::calendar_sync::microsoft::Window;
use anyhow::{Context, Result};
use chrono::{Duration, Local};
use std::collections::HashSet;

pub(super) struct Snapshot {
    pub events: Vec<(String, Event, Option<String>)>,
    pub present: HashSet<String>,
    pub window: Option<Window>,
}

impl CalendarSyncEngine<'_> {
    pub(super) fn reconcile_snapshot(
        &self,
        source: &CalendarSource,
        snapshot: Snapshot,
        apply: bool,
    ) -> Result<SyncRunResult> {
        let source_id = source.id.context("Missing source ID")?;
        let mut result = SyncRunResult {
            source_id,
            skipped_filtered: snapshot.present.len() - snapshot.events.len(),
            ..Default::default()
        };
        let maps = EventSyncMapService::new(self.conn);
        let events = EventService::new(self.conn);
        let now = Local::now();
        let seen_at = now.to_rfc3339();
        for (uid, mut event, last_modified) in snapshot.events {
            if let Some(mapping) = maps.get_by_source_and_uid(source_id, &uid)? {
                if let Some(existing) = events.get(mapping.local_event_id)? {
                    if Self::is_effectively_unchanged(&existing, &event) {
                        result.unchanged += 1;
                    } else {
                        if apply {
                            event.id = existing.id;
                            event.created_at = existing.created_at;
                            events.update(&event)?;
                        }
                        result.updated += 1;
                    }
                    if apply {
                        maps.touch_last_seen(source_id, &uid)?;
                    }
                    continue;
                }
                if apply {
                    maps.delete_by_source_and_uid(source_id, &uid)?;
                }
            }
            if apply {
                let created = events.create(event)?;
                maps.create(EventSyncMap {
                    id: None,
                    source_id,
                    external_uid: uid,
                    local_event_id: created.id.context("Missing imported event ID")?,
                    external_last_modified: last_modified,
                    external_etag_hash: None,
                    last_seen_at: Some(seen_at.clone()),
                    first_missing_at: None,
                    purge_after_at: None,
                })?;
            }
            result.created += 1;
        }

        let grace = Duration::try_minutes(source.poll_interval_minutes.saturating_mul(3).max(30))
            .context("Invalid deletion grace period")?;
        let purge_at = now
            .checked_add_signed(grace)
            .context("Invalid deletion deadline")?
            .to_rfc3339();
        for mapping in maps.list_by_source_id(source_id)? {
            let uid = &mapping.external_uid;
            if snapshot.present.contains(uid) {
                if apply && mapping.first_missing_at.is_some() {
                    maps.touch_last_seen(source_id, uid)?;
                }
                continue;
            }
            if let Some(window) = snapshot.window {
                // A bounded view cannot tell us anything about an event
                // outside the query. Do not start or age a deletion there.
                if let Some(event) = events.get(mapping.local_event_id)? {
                    if event.start < window.from || event.end > window.to {
                        if apply && mapping.first_missing_at.is_some() {
                            maps.touch_last_seen(source_id, uid)?;
                        }
                        continue;
                    }
                }
            }
            if !apply {
                result.deleted += 1;
            } else if mapping
                .purge_after_at
                .as_deref()
                .and_then(|v| chrono::DateTime::parse_from_rfc3339(v).ok())
                .is_some_and(|deadline| now >= deadline)
            {
                maps.delete_by_source_and_uid(source_id, uid)?;
                if events.get(mapping.local_event_id)?.is_some() {
                    events.delete(mapping.local_event_id)?;
                }
                result.deleted += 1;
            } else {
                maps.mark_missing(source_id, uid, &seen_at, &purge_at)?;
            }
        }
        Ok(result)
    }
}
