use super::{
    snapshot::Snapshot, CalendarSource, CalendarSourceService, CalendarSyncEngine, SyncRunResult,
};
use crate::services::{
    calendar_sync::microsoft::{Download, Outlook, Window},
    database::write_transaction,
};
use anyhow::{ensure, Context, Result};
use chrono::{Duration, Local};

impl CalendarSyncEngine<'_> {
    pub(super) fn sync_outlook(
        &self,
        source: &CalendarSource,
        apply: bool,
    ) -> Result<SyncRunResult> {
        let window = if !apply && !source.enabled {
            let from = Local::now();
            Window {
                from,
                to: from + Duration::days(7),
            }
        } else {
            Window::new(source)?
        };
        let download = Outlook::new(self.conn).download(source, window, apply)?;
        self.reconcile_outlook(source, download, apply)
    }

    pub(in crate::services::calendar_sync) fn reconcile_outlook(
        &self,
        source: &CalendarSource,
        download: Download,
        apply: bool,
    ) -> Result<SyncRunResult> {
        let id = source.id.context("Missing calendar ID.")?;
        ensure!(
            source.is_outlook() && (!apply || source.enabled),
            "Enable Outlook before syncing."
        );
        let reconcile = || {
            download.verify(self.conn, id)?;
            ensure!(
                CalendarSourceService::new(self.conn)
                    .get_by_id(id)?
                    .as_ref()
                    == Some(source),
                "Outlook settings changed during sync. Please retry."
            );
            // A new edit may have arrived while the view was downloading.
            // Never apply the snapshot over that event or a pending delete.
            let mut pending = self
                .conn
                .prepare("SELECT external_uid,review FROM microsoft_changes WHERE source_id=?1")?;
            let protected = pending
                .query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, bool>(1)?)))?
                .collect::<rusqlite::Result<std::collections::HashMap<_, _>>>()?;
            let mut present: std::collections::HashSet<_> =
                download.events.iter().map(|(uid, _)| uid.clone()).collect();
            present.extend(protected.keys().cloned());
            present.extend(download.versions.keys().cloned());
            let snapshot = Snapshot {
                present,
                events: download
                    .events
                    .into_iter()
                    .filter(|(uid, _)| !protected.contains_key(uid))
                    .map(|(uid, event)| (uid, event, None))
                    .collect(),
                window: Some(download.window),
            };
            let mut result = self.reconcile_snapshot(source, snapshot, apply)?;
            result.conflicts = protected.values().filter(|review| **review).count();
            if apply && source.outlook_edits() {
                // Revoke eligibility for entries no longer in the window and
                // for appointments that have become meetings or private.
                self.conn.execute(
                    "UPDATE event_sync_map SET external_etag_hash=NULL
                    WHERE source_id=?1 AND external_etag_hash IS NOT NULL",
                    [id],
                )?;
                let mut save = self.conn.prepare_cached(
                    "UPDATE event_sync_map SET external_etag_hash=?1
                    WHERE source_id=?2 AND external_uid=?3",
                )?;
                for (uid, tag) in download.versions {
                    if !protected.contains_key(&uid) {
                        save.execute(rusqlite::params![tag, id, uid])?;
                    }
                }
                result.deleted += download.deleted;
            }
            Ok(result)
        };
        if apply {
            write_transaction(self.conn, reconcile)
        } else {
            reconcile()
        }
    }
}
