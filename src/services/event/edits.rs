//! Guards for changes originating in the UI. Sync imports use the underlying
//! CRUD methods and own their transaction and conflict checks.
use super::EventService;
use crate::models::event::Event;
use crate::models::outbound_sync_operation::OUTBOUND_OPERATION_UPDATE;
use crate::services::calendar_sync::{mapping::EventSyncMapService, microsoft::Outlook};
use crate::services::database::write_transaction;
use crate::services::outbound_sync::OutboundSyncService;
use anyhow::{ensure, Context, Result};
use chrono::Local;
use serde_json::json;

impl EventService<'_> {
    /// Unmapped events are local. A mapped event needs an enabled, writable
    /// source. Recheck under the same write lock that protects the queue.
    pub(super) fn editable_identity(&self, id: i64) -> Result<Option<(i64, String)>> {
        let identity = OutboundSyncService::new(self.conn).writable_identity_for_local_event(id)?;
        ensure!(
            identity.is_some() || !EventSyncMapService::new(self.conn).is_synced_local_event(id)?,
            "This calendar is read-only or disabled"
        );
        Ok(identity)
    }

    pub(super) fn check_current(&self, id: i64, expected: &Event) -> Result<Event> {
        let stored = self.get(id)?.context("Event no longer exists")?;
        // Edits, including Undo itself, change the audit timestamps. Compare
        // the content so that consecutive undos of the same event work.
        let mut expected = expected.clone();
        expected.created_at = stored.created_at;
        expected.updated_at = stored.updated_at;
        ensure!(
            stored == expected,
            "This event has changed. Reopen it to review the latest version."
        );
        Ok(stored)
    }

    /// Update a user-initiated local event and enqueue outbound sync when mapped to a writable source.
    pub fn update_local(&self, event: &Event) -> Result<()> {
        write_transaction(self.conn, || self.update_and_enqueue(event))
    }

    /// Only write the version the user actually edited. A background import
    /// may have committed while the dialog was open.
    pub(crate) fn update_if_current(&self, expected: &Event, event: &Event) -> Result<()> {
        write_transaction(self.conn, || {
            self.check_current(event.id.context("Missing event ID")?, expected)?;
            self.update_and_enqueue(event)
        })
    }

    pub(super) fn update_and_enqueue(&self, event: &Event) -> Result<()> {
        let id = event.id.context("Missing event ID")?;
        if Outlook::new(self.conn).stage(id, Some(event))? {
            return Ok(());
        }
        let mapping = self.editable_identity(id)?;
        self.update(event)?;
        if let Some((source_id, uid)) = mapping {
            let payload = Self::build_outbound_payload(event, id).to_string();
            OutboundSyncService::new(self.conn).enqueue_upsert_for_identity(
                source_id,
                id,
                &uid,
                OUTBOUND_OPERATION_UPDATE,
                Some(&payload),
            )?;
        }
        Ok(())
    }

    /// Delete a user-initiated local event and enqueue outbound deletion for writable mapped sources.
    pub fn delete_local(&self, id: i64) -> Result<()> {
        self.delete_with_history(id, None).map(|_| ())
    }

    /// Returning a local copy cannot undo a queued remote deletion. Determine
    /// ownership before the foreign key cascade removes the mapping.
    pub(crate) fn delete_with_history(
        &self,
        id: i64,
        expected: Option<&Event>,
    ) -> Result<Option<Event>> {
        write_transaction(self.conn, || {
            let event = match expected {
                Some(original) => self.check_current(id, original)?,
                None => self.get(id)?.context("Event no longer exists")?,
            };
            if Outlook::new(self.conn).stage(id, None)? {
                return Ok(None);
            }
            let mapping = self.editable_identity(id)?;
            let outbound = OutboundSyncService::new(self.conn);

            self.delete(id)?;

            if let Some((source_id, external_uid)) = mapping {
                let payload = json!({
                    "event_id": id,
                    "external_uid": external_uid,
                    "deleted_at": Local::now().to_rfc3339(),
                })
                .to_string();
                outbound.enqueue_delete_for_identity(source_id, &external_uid, Some(&payload))?;
                return Ok(None);
            }

            Ok(Some(event))
        })
    }

    /// Undo a local insertion or deletion without changing its identity. For a
    /// detached occurrence the master and the standalone event are one edit.
    pub(crate) fn replay_local<T>(
        &self,
        event: &Event,
        restore: bool,
        parent: Option<(&Event, &Event)>,
        finish: impl FnOnce(&rusqlite::Connection) -> Result<T>,
    ) -> Result<T> {
        write_transaction(self.conn, || {
            let id = event.id.context("Missing event ID")?;
            let mappings = EventSyncMapService::new(self.conn);
            ensure!(
                !mappings.is_synced_local_event(id)?,
                "A synced event cannot be recreated as a local event"
            );
            if let Some((before, after)) = parent {
                let parent_id = before.id.context("Missing series ID")?;
                ensure!(
                    after.id == Some(parent_id) && !mappings.is_synced_local_event(parent_id)?,
                    "Series ownership changed"
                );
                self.check_current(parent_id, before)?;
                self.update(after)?;
            }
            if restore {
                // Plain INSERT makes a collision fail without replacing any row.
                self.insert_event(event.clone(), Some(id))?;
            } else {
                self.check_current(id, event)?;
                self.delete(id)?;
            }
            finish(self.conn)
        })
    }
}
