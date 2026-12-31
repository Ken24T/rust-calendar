//! A source owns its event mappings and queued writes for their lifetime.
//! Keep keyring access outside transactions and validate dependent rows
//! under the same write lock as every change of identity or permissions.
use super::{CalendarSource, CalendarSourceService};
use crate::models::calendar_source::{SYNC_CAPABILITY_READ_ONLY, SYNC_CAPABILITY_READ_WRITE};
use crate::services::{credentials::Kind, database::write_transaction};
use anyhow::{anyhow, ensure, Context, Result};
use chrono::Local;
use rusqlite::params;

#[derive(Debug, thiserror::Error)]
#[error("The original calendar link is unavailable. Verify the replacement belongs to this same calendar before reconnecting.")]
pub(crate) struct ConfirmOriginalCalendar;

#[derive(PartialEq)]
enum LinkChange {
    SameCalendar,
    DifferentCalendar,
    OriginalMissing,
}

impl CalendarSourceService<'_> {
    fn link_change(&self, old: &str, new: &str) -> Result<LinkChange> {
        if old == new {
            return Ok(LinkChange::SameCalendar);
        }
        let new_id = CalendarSource::extract_google_calendar_id(new)
            .context("The new link is missing a valid Google Calendar ID.")?;
        let old_id = if Kind::Feed.recognises(old) {
            Kind::Feed
                .read_optional(self.conn, old)?
                .as_deref()
                .and_then(|url| CalendarSource::extract_google_calendar_id(url))
        } else {
            CalendarSource::extract_google_calendar_id(old)
        };
        Ok(match old_id {
            Some(id) if id == new_id => LinkChange::SameCalendar,
            Some(_) => LinkChange::DifferentCalendar,
            None => LinkChange::OriginalMissing,
        })
    }

    fn has_linked_data(&self, id: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM event_sync_map WHERE source_id=?1)
                 OR EXISTS(SELECT 1 FROM event_remote_metadata WHERE source_id=?1)
                 OR EXISTS(SELECT 1 FROM google_occurrence_overrides WHERE source_id=?1)
                 OR EXISTS(SELECT 1 FROM outbound_sync_operations WHERE source_id=?1)
                 OR EXISTS(SELECT 1 FROM sync_conflicts WHERE source_id=?1)",
            [id],
            |row| row.get(0),
        )?)
    }

    fn ensure_settled(&self, id: i64) -> Result<()> {
        let unsettled: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM outbound_sync_operations WHERE source_id=?1 AND status<>'completed')
                 OR EXISTS(SELECT 1 FROM sync_conflicts WHERE source_id=?1 AND status='open')",
            [id], |row| row.get(0),
        )?;
        ensure!(!unsettled, "Sync pending edits and resolve conflicts first. To pause without losing edits, clear Enabled and keep Read/write selected.");
        Ok(())
    }

    pub fn update(&self, source: &CalendarSource) -> Result<()> {
        self.save_settings(source, false)
    }

    /// Only for an explicit confirmation after a missing credential. A known
    /// mismatch cannot be overridden, even with this confirmation.
    pub(crate) fn reconnect_original(&self, source: &CalendarSource) -> Result<()> {
        self.save_settings(source, true)
    }

    fn save_settings(&self, source: &CalendarSource, confirmed: bool) -> Result<()> {
        let id = source
            .id
            .context("Calendar source ID is required for update")?;
        let previous = self
            .get_by_id(id)?
            .context("Calendar source no longer exists")?;
        ensure!(
            previous.source_type == source.source_type,
            "A source cannot change providers."
        );
        ensure!(
            !source.is_outlook() || source.sync_capability == previous.sync_capability,
            "Use the Outlook account controls to change editing permissions."
        );
        if source.ics_url == previous.ics_url {
            source.validate_settings().map_err(|err| anyhow!(err))?;
        } else {
            source.validate().map_err(|err| anyhow!(err))?;
        }
        let change = self.link_change(&previous.ics_url, &source.ics_url)?;
        self.with_link(&source.ics_url, Some(&previous.ics_url), |stored| {
            write_transaction(self.conn, || {
                if change != LinkChange::SameCalendar && self.has_linked_data(id)? {
                    ensure!(change != LinkChange::DifferentCalendar,
                        "This link belongs to another calendar. Add it as a new source to keep the existing events and edits separate.");
                    ensure!(confirmed, ConfirmOriginalCalendar);
                }
                if source.sync_capability == SYNC_CAPABILITY_READ_ONLY {
                    self.ensure_settled(id)?;
                }

                // Read progress from SQLite, not from a possibly stale form.
                // A token cannot describe another calendar or a new date range.
                let reset = change != LinkChange::SameCalendar;
                let rows = self.conn.execute(
                    "UPDATE calendar_sources
                     SET name=?1, source_type=?2, ics_url=?3, enabled=?4, poll_interval_minutes=?5,
                         sync_past_days=?6, sync_future_days=?7, sync_capability=?8,
                         api_sync_token=CASE WHEN ?9 OR sync_past_days<>?6 OR sync_future_days<>?7
                                             OR sync_capability<>?8 THEN NULL ELSE api_sync_token END,
                         last_push_at=CASE WHEN ?9 THEN NULL ELSE last_push_at END,
                         last_sync_at=CASE WHEN ?9 THEN NULL ELSE last_sync_at END,
                         last_sync_status=CASE WHEN ?9 THEN NULL ELSE last_sync_status END,
                         last_error=CASE WHEN ?9 THEN NULL ELSE last_error END,
                         updated_at=?10
                     WHERE id=?11 AND ics_url=?12 AND source_type=?2
                       AND (source_type<>'microsoft_graph' OR sync_capability=?8)",
                    params![source.name,source.source_type,stored,source.enabled,
                           source.poll_interval_minutes,source.sync_past_days,source.sync_future_days,
                           source.sync_capability,reset,Local::now().to_rfc3339(),id,previous.ics_url],
                ).context("Failed to update calendar source")?;
                ensure!(rows==1, "Calendar source changed while saving. Please retry.");
                if change == LinkChange::DifferentCalendar {
                    self.conn.execute("DELETE FROM calendar_sync_runs WHERE source_id=?1",[id])?;
                }
                Ok(())
            })
        })
    }

    pub fn set_sync_capability(&self, id: i64, capability: &str) -> Result<()> {
        ensure!(
            matches!(
                capability,
                SYNC_CAPABILITY_READ_ONLY | SYNC_CAPABILITY_READ_WRITE
            ),
            "Invalid sync capability. Expected read_only or read_write."
        );
        write_transaction(self.conn, || {
            if capability == SYNC_CAPABILITY_READ_ONLY {
                self.ensure_settled(id)?;
            }
            let rows = self.conn.execute(
                "UPDATE calendar_sources SET sync_capability=?1, updated_at=?2,
                     api_sync_token=CASE WHEN sync_capability=?1 THEN api_sync_token END
                 WHERE id=?3 AND source_type='google_ics'",
                params![capability, Local::now().to_rfc3339(), id],
            )?;
            ensure!(rows == 1, "Calendar source no longer exists");
            Ok(())
        })
    }

    pub fn delete(&self, id: i64) -> Result<()> {
        let source = self
            .get_by_id(id)?
            .context("Calendar source no longer exists")?;
        self.remove(&source, false)
    }

    pub(crate) fn remove_confirmed(&self, source: &CalendarSource) -> Result<()> {
        self.remove(source, true)
    }

    fn remove(&self, source: &CalendarSource, discard_edits: bool) -> Result<()> {
        let id = source.id.context("Missing source ID")?;
        ensure!(
            !source.is_outlook(),
            "Disconnect Outlook through its account settings."
        );
        self.with_link("", Some(&source.ics_url), |_| {
            write_transaction(self.conn, || {
                let active: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM outbound_sync_operations
                     WHERE source_id=?1 AND claim_until>unixepoch())",
                    [id], |row| row.get(0),
                )?;
                ensure!(!active, "A calendar write is in progress. Wait for it to finish before removing this source.");
                if !discard_edits {
                    self.ensure_settled(id)?;
                }
                let rows = self.conn.execute(
                    "DELETE FROM calendar_sources WHERE id=?1 AND ics_url=?2",
                    params![id, source.ics_url],
                )?;
                ensure!(rows==1, "Calendar source changed while removing");
                Ok(())
            })
        })
    }
}
