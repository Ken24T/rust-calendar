//! Prepare a complete subscription before allowing a single database change.
use super::snapshot::Snapshot;
use super::{CalendarSource, CalendarSourceService, CalendarSyncEngine, SyncRunResult};
use crate::models::calendar_source::GOOGLE_ICS_SOURCE_TYPE;
use crate::services::database::write_transaction;
use crate::services::icalendar::import::parse_subscription;
use anyhow::{ensure, Context, Result};
use chrono::{Duration, Local};
use std::collections::HashSet;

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
                events.push((identity, item.event, item.raw_last_modified));
            }
        }
        Ok(Self {
            events,
            present,
            window: None,
        })
    }
}

impl CalendarSyncEngine<'_> {
    pub fn sync_source_from_ics(&self, source_id: i64, content: &str) -> Result<SyncRunResult> {
        let source = self.google_source(source_id)?;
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
                self.google_source(id)? == *source,
                "Subscription changed during sync. Please retry."
            );
            self.reconcile_snapshot(source, snapshot, true)
        })
    }

    pub fn preview_source_from_ics(&self, source_id: i64, content: &str) -> Result<SyncRunResult> {
        let source = self.google_source(source_id)?;
        let snapshot = Snapshot::parse(&source, content)?;
        self.reconcile_snapshot(&source, snapshot, false)
    }

    pub(super) fn google_source(&self, id: i64) -> Result<CalendarSource> {
        let source = CalendarSourceService::new(self.conn)
            .get_by_id(id)?
            .context("Subscription no longer exists")?;
        ensure!(
            source.source_type == GOOGLE_ICS_SOURCE_TYPE,
            "Google subscription required."
        );
        Ok(source)
    }
}
