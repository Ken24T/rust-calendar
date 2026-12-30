//! Optimistic local appointments with a durable, account-bound operation.
//! The event row supplies the desired values. A queued item is locked for
//! editing until the operation succeeds or the user discards it.
mod payload;
mod send;
mod transport;

use super::Outlook;
use crate::{
    models::{event::Event, event_sync_map::EventSyncMap},
    services::{
        calendar_sync::mapping::EventSyncMapService, database::write_transaction,
        event::EventService,
    },
};
use anyhow::{ensure, Context, Result};
use oauth2::CsrfToken;
use rusqlite::{params, OptionalExtension};

pub(crate) struct Pending {
    pub id: String,
    pub label: String,
    pub review: bool,
    pub creating: bool,
}

impl Outlook<'_> {
    pub fn set_editing(&self, source_id: i64, enabled: bool) -> Result<()> {
        let _guard = super::lock()?;
        write_transaction(self.conn, || {
            let access = if enabled { "read_write" } else { "read_only" };
            let rows = self.conn.execute(
                "UPDATE calendar_sources SET sync_capability=?2, updated_at=CURRENT_TIMESTAMP
                 WHERE id=?1 AND source_type='microsoft_graph' AND sync_capability<>?2
                 AND (?2='read_only' OR enabled=1) AND EXISTS(
                 SELECT 1 FROM microsoft_accounts WHERE source_id=?1 AND credential_ref IS NOT NULL)",
                 params![source_id,access])?;
            ensure!(
                rows == 1,
                "Check the connected Outlook account and enable sync first."
            );
            // A fresh view must verify ownership and version before an edit.
            self.conn.execute(
                "UPDATE event_sync_map SET external_etag_hash=NULL WHERE source_id=?1
                AND local_event_id NOT IN (SELECT local_event_id FROM microsoft_changes)",
                [source_id],
            )?;
            Ok(())
        })
    }

    pub fn destinations(&self) -> Result<Vec<(i64, String)>> {
        let mut query = self.conn.prepare(
            "SELECT c.id, c.name || ' (' || a.address || ')' FROM calendar_sources c
             JOIN microsoft_accounts a ON a.source_id=c.id
             WHERE c.enabled=1 AND c.sync_capability='read_write' AND c.source_type='microsoft_graph'
               AND a.credential_ref IS NOT NULL ORDER BY c.name COLLATE NOCASE")?;
        let rows = query.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn is_pending(&self, event: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM microsoft_changes WHERE local_event_id=?1)",
            [event],
            |r| r.get(0),
        )?)
    }

    pub fn source_for(&self, event: i64) -> Result<Option<i64>> {
        Ok(self
            .conn
            .query_row(
                "SELECT m.source_id FROM event_sync_map m
            JOIN calendar_sources c ON c.id=m.source_id
            WHERE m.local_event_id=?1 AND c.source_type='microsoft_graph'",
                [event],
                |row| row.get(0),
            )
            .optional()?)
    }

    pub fn create_appointment(&self, source: i64, event: Event) -> Result<Event> {
        ensure!(event.id.is_none(), "Choose a calendar only for new events.");
        payload::validate(&event)?;
        write_transaction(self.conn, || {
            ensure!(
                self.destinations()?.iter().any(|(id, _)| *id == source),
                "This Outlook account is paused or read-only."
            );
            let created = EventService::new(self.conn).create(event)?;
            let id = created.id.context("Missing local appointment ID.")?;
            let tx = CsrfToken::new_random();
            let uid = format!("pending:{}", tx.secret());
            EventSyncMapService::new(self.conn).create(EventSyncMap {
                id: None,
                source_id: source,
                external_uid: uid.clone(),
                local_event_id: id,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })?;
            self.conn.execute("INSERT INTO microsoft_changes
                (transaction_id,source_id,external_uid,local_event_id,action) VALUES(?1,?2,?3,?4,'create')",
                params![tx.secret(),source,uid,id])?;
            Ok(created)
        })
    }

    /// Called inside EventService's write transaction. Keep a delete visible
    /// and linked until the server accepts it. This preserves countdowns on
    /// a version conflict and makes cancellation possible.
    pub(crate) fn stage(&self, id: i64, change: Option<&Event>) -> Result<bool> {
        let Some(source) = self.source_for(id)? else {
            return Ok(false);
        };
        let (uid, tag): (String, String) = self
            .conn
            .query_row(
                "SELECT external_uid,external_etag_hash FROM microsoft_editable_events
             WHERE local_event_id=?1 AND source_id=?2",
                params![id, source],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .context("This Outlook appointment is read-only or already awaiting sync.")?;
        let service = EventService::new(self.conn);
        let (action, original) = if let Some(updated) = change {
            payload::validate(updated)?;
            let current = service.get(id)?.context("Missing Outlook appointment.")?;
            if payload::same(&current, updated) {
                return Ok(true);
            }
            let original = payload::backup(&current)?;
            service.update(updated)?;
            ("update", Some(original))
        } else {
            ("delete", None)
        };
        self.conn.execute(
            "INSERT INTO microsoft_changes
            (transaction_id, source_id,external_uid,local_event_id,action,expected_tag,original)
            VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![
                CsrfToken::new_random().secret(),
                source,
                uid,
                id,
                action,
                tag,
                original
            ],
        )?;
        Ok(true)
    }

    pub fn pending(&self, source: i64) -> Result<Vec<Pending>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.transaction_id,p.action,e.title,p.review
             FROM microsoft_changes p JOIN events e ON e.id=p.local_event_id
             WHERE p.source_id=?1 ORDER BY p.rowid",
        )?;
        let rows = stmt.query_map([source], |r| {
            let action: String = r.get(1)?;
            Ok(Pending {
                id: r.get(0)?,
                label: format!("{} · {}", action, r.get::<_, String>(2)?),
                review: r.get(3)?,
                creating: action == "create",
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn discard(&self, source: i64, tx: &str) -> Result<()> {
        let _guard = super::lock()?;
        write_transaction(self.conn, || {
            let op = self.operation(source, tx)?;
            let events = EventService::new(self.conn);
            self.finish(&op)?;
            match op.action.as_str() {
                "create" => events.delete(op.local)?,
                "update" => events.update(&payload::restore(
                    op.original.as_deref().context("Missing original.")?,
                    op.local,
                )?)?,
                _ => {}
            }
            self.conn.execute(
                "UPDATE event_sync_map SET external_etag_hash=NULL
                WHERE source_id=?1 AND local_event_id=?2",
                params![source, op.local],
            )?;
            Ok(())
        })
    }
}
