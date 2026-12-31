//! Reconcile one complete Google result. Preview and import share all identity
//! and conflict decisions. Only the caller starts and commits a transaction.
use super::{
    CalendarSyncEngine, EventService, EventSyncMap, EventSyncMapService, GoogleEventsSyncPayload,
    GoogleRemoteEvent, OutboundSyncOperation, OutboundSyncService, SyncConflictService,
    SyncRunResult, OUTBOUND_OPERATION_DELETE, SYNC_CONFLICT_RESOLUTION_REMOTE_WINS,
};
use anyhow::{ensure, Context, Result};
use chrono::Local;
use rusqlite::params;
use std::collections::HashSet;

impl CalendarSyncEngine<'_> {
    pub(super) fn reconcile_google_payload(
        &self,
        source_id: i64,
        payload: &GoogleEventsSyncPayload,
        apply: bool,
    ) -> Result<SyncRunResult> {
        let maps = EventSyncMapService::new(self.conn);
        let events = EventService::new(self.conn);
        let queue = OutboundSyncService::new(self.conn);
        let conflicts = SyncConflictService::new(self.conn);
        let mut result = SyncRunResult {
            source_id,
            ..Default::default()
        };

        let mut seen = HashSet::new();
        for remote in &payload.items {
            ensure!(
                seen.insert(&remote.remote_event_id),
                "Repeated Google event ID"
            );
            let new_exception = self.track_occurrence(source_id, remote, apply)?;
            let uid = if remote.is_cancelled() {
                // An obsolete ID must never delete a newer event reusing its iCalUID.
                let Some(uid) = self.cancellation_uid(source_id, remote)? else {
                    result.deleted += usize::from(new_exception);
                    continue;
                };
                uid
            } else {
                remote
                    .external_uid
                    .clone()
                    .context("Missing Google event identity")?
            };
            let mapping = maps.get_by_source_and_uid(source_id, &uid)?;
            let local_id = mapping.as_ref().map(|m| m.local_event_id);
            let existing = local_id.map(|id| events.get(id)).transpose()?.flatten();
            let operation = queue.active_operation_for_identity(source_id, &uid)?;

            if let Some(op) = &operation {
                if Self::remote_matches_local_intent(op, existing.as_ref(), remote) {
                    if apply {
                        queue.mark_operation_completed(op.id.context("Missing operation ID")?)?;
                        conflicts.resolve_open_for_identity(
                            source_id,
                            &uid,
                            SYNC_CONFLICT_RESOLUTION_REMOTE_WINS,
                        )?;
                    }
                } else if self.awaiting_delete_retry(&maps, op, &uid, remote)? {
                    // A network error left the unchanged remote event in place.
                    // Keep it out of the local view while the delete is retried.
                    result.unchanged += 1;
                    continue;
                } else {
                    // A local deletion cascades to the mapping, but the failed
                    // outbound operation still needs to be stopped and reviewed.
                    result.conflicts += 1;
                    if apply {
                        self.record_remote_wins_conflict(
                            &conflicts,
                            &queue,
                            &uid,
                            local_id,
                            op,
                            if remote.is_cancelled() {
                                "delete"
                            } else {
                                "update"
                            },
                        )?;
                    }
                }
            }

            if remote.is_cancelled() {
                if apply {
                    if let Some(id) = local_id {
                        maps.delete_by_source_and_uid(source_id, &uid)?;
                        if existing.is_some() {
                            events.delete(id)?;
                        }
                    }
                    maps.delete_remote_metadata(source_id, &uid)?;
                }
                result.deleted += 1;
                continue;
            }

            let incoming = remote.event.as_ref().context("Missing Google event data")?;
            let id = if let Some(stored) = existing {
                if Self::is_effectively_unchanged(&stored, incoming) {
                    result.unchanged += 1;
                } else {
                    result.updated += 1;
                    if apply {
                        let mut updated = incoming.clone();
                        updated.id = stored.id;
                        updated.created_at = stored.created_at;
                        events.update(&updated)?;
                    }
                }
                stored.id.context("Missing local event ID")?
            } else {
                result.created += 1;
                if !apply {
                    continue;
                }
                let id = events
                    .create(incoming.clone())?
                    .id
                    .context("Missing new event ID")?;
                if mapping.is_none() {
                    maps.create(EventSyncMap {
                        id: None,
                        source_id,
                        external_uid: uid.clone(),
                        local_event_id: id,
                        external_last_modified: remote.updated_at.clone(),
                        external_etag_hash: remote.etag.clone(),
                        last_seen_at: Some(Local::now().to_rfc3339()),
                        first_missing_at: None,
                        purge_after_at: None,
                    })?;
                }
                id
            };
            if apply {
                self.update_remote_tracking(&maps, source_id, &uid, id, remote)?;
            }
        }
        Ok(result)
    }

    fn cancellation_uid(
        &self,
        source_id: i64,
        remote: &GoogleRemoteEvent,
    ) -> Result<Option<String>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT external_uid FROM event_remote_metadata
             WHERE source_id = ?1 AND remote_event_id = ?2 LIMIT 2",
        )?;
        let mut rows = stmt.query(params![source_id, remote.remote_event_id])?;
        let Some(row) = rows.next()? else {
            // An untracked or already removed event has no local copy to delete.
            return Ok(None);
        };
        let uid: String = row.get(0)?;
        ensure!(rows.next()?.is_none(), "Ambiguous Google cancellation");
        ensure!(
            remote
                .external_uid
                .as_ref()
                .is_none_or(|given| given == &uid),
            "Conflicting Google cancellation identities"
        );
        Ok(Some(uid))
    }

    fn awaiting_delete_retry(
        &self,
        maps: &EventSyncMapService<'_>,
        op: &OutboundSyncOperation,
        uid: &str,
        remote: &GoogleRemoteEvent,
    ) -> Result<bool> {
        if op.operation_type != OUTBOUND_OPERATION_DELETE || op.next_retry_at.is_none() {
            return Ok(false);
        }
        let Some(prior) = maps.get_remote_metadata(op.source_id, uid)? else {
            return Ok(false);
        };
        Ok(
            prior.remote_event_id.as_ref() == Some(&remote.remote_event_id)
                && match &prior.remote_etag {
                    Some(etag) => remote.etag.as_ref() == Some(etag),
                    None => prior.remote_payload_hash.as_ref() == Some(&remote.payload_hash),
                },
        )
    }

    fn track_occurrence(
        &self,
        source_id: i64,
        remote: &GoogleRemoteEvent,
        apply: bool,
    ) -> Result<bool> {
        let Some(instance) = &remote.instance else {
            if apply && remote.is_cancelled() {
                self.conn.execute(
                    "DELETE FROM google_occurrence_overrides WHERE source_id=? AND parent_remote_id=?",
                    params![source_id, remote.remote_event_id],
                )?;
            }
            return Ok(false);
        };
        let key = params![
            source_id,
            instance.parent_remote_id,
            instance.original_start
        ];
        if apply {
            Ok(self.conn.execute(
                "INSERT INTO google_occurrence_overrides(source_id,parent_remote_id,original_start)
                 VALUES (?,?,?) ON CONFLICT DO NOTHING",
                key,
            )? == 1)
        } else {
            Ok(!self
                .conn
                .prepare_cached(
                    "SELECT 1 FROM google_occurrence_overrides
                 WHERE source_id=? AND parent_remote_id=? AND original_start=?",
                )?
                .exists(key)?)
        }
    }
}
