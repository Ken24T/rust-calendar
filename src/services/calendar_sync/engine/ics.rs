//! Prepare a complete subscription before allowing a single database change.
use super::{CalendarSource, CalendarSourceService, CalendarSyncEngine, SyncRunResult};
use crate::models::event_sync_map::EventSyncMap;
use crate::services::calendar_sync::mapping::EventSyncMapService;
use crate::services::database::write_transaction;
use crate::services::event::EventService;
use crate::services::icalendar::import::{parse_subscription, ImportedIcsEvent};
use anyhow::{ensure, Context, Result};
use chrono::{Duration, Local};
use std::collections::HashSet;

struct Snapshot {
    events: Vec<(String, ImportedIcsEvent)>,
    present: HashSet<String>,
}

impl Snapshot {
    fn parse(source: &CalendarSource, content: &str) -> Result<Self> {
        let now = Local::now();
        let past =
            Duration::try_days(source.sync_past_days.max(0)).context("Invalid past window")?;
        let future =
            Duration::try_days(source.sync_future_days.max(1)).context("Invalid future window")?;
        let from = now
            .checked_sub_signed(past)
            .context("Invalid past cutoff")?;
        let to = now
            .checked_add_signed(future)
            .context("Invalid future cutoff")?;
        let mut events = Vec::new();
        let mut present = HashSet::new();
        for item in parse_subscription(content)? {
            let uid = item
                .uid
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .context("Subscription contains an event without a UID")?;
            let identity = match &item.recurrence_id {
                Some(rid) => format!("{uid}::RID::{rid}"),
                None => uid.to_owned(),
            };
            ensure!(
                present.insert(identity.clone()),
                "Duplicate event identity in subscription"
            );
            // Presence is independent of the local import window. An event
            // outside the selected dates has not disappeared from the feed.
            if item.event.end >= from && item.event.start <= to {
                events.push((identity, item));
            }
        }
        Ok(Self { events, present })
    }
}

impl CalendarSyncEngine<'_> {
    pub fn sync_source_from_ics(&self, source_id: i64, content: &str) -> Result<SyncRunResult> {
        let source = self.ics_source(source_id)?;
        self.apply_ics(&source, content)
    }

    pub(super) fn apply_ics(
        &self,
        source: &CalendarSource,
        content: &str,
    ) -> Result<SyncRunResult> {
        let id = source.id.context("Missing source ID")?;
        let snapshot = Snapshot::parse(source, content)?;
        write_transaction(self.conn, || {
            ensure!(
                self.ics_source(id)? == *source,
                "Subscription changed during sync. Please retry."
            );
            self.reconcile_snapshot(source, snapshot, true)
        })
    }

    pub fn preview_source_from_ics(&self, source_id: i64, content: &str) -> Result<SyncRunResult> {
        let source = self.ics_source(source_id)?;
        let snapshot = Snapshot::parse(&source, content)?;
        self.reconcile_snapshot(&source, snapshot, false)
    }

    fn ics_source(&self, id: i64) -> Result<CalendarSource> {
        CalendarSourceService::new(self.conn)
            .get_by_id(id)?
            .context("Subscription no longer exists")
    }

    fn reconcile_snapshot(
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
        for (uid, mut item) in snapshot.events {
            if let Some(mapping) = maps.get_by_source_and_uid(source_id, &uid)? {
                if let Some(existing) = events.get(mapping.local_event_id)? {
                    if Self::is_effectively_unchanged(&existing, &item.event) {
                        result.unchanged += 1;
                    } else {
                        if apply {
                            item.event.id = existing.id;
                            item.event.created_at = existing.created_at;
                            events.update(&item.event)?;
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
                let created = events.create(item.event)?;
                maps.create(EventSyncMap {
                    id: None,
                    source_id,
                    external_uid: uid,
                    local_event_id: created.id.context("Missing imported event ID")?,
                    external_last_modified: item.raw_last_modified,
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
            } else if !apply {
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
