//! Never hold a SQLite transaction over HTTP. A failed acknowledgement
//! leaves the same transaction ID and original version available for retry.
use super::{
    super::{events::Occurrence, Account},
    payload,
    transport::{Review, Writer},
    Outlook,
};
use crate::{
    models::event::Event,
    services::{database::write_transaction, event::EventService},
};
use anyhow::{ensure, Context, Result};
use reqwest::blocking::{Client, Request, Response};
use rusqlite::params;

pub(super) struct Change {
    pub action: String,
    tx: String,
    source: i64,
    uid: String,
    pub local: i64,
    tag: Option<String>,
    pub original: Option<String>,
    attempted: bool,
}

struct Saved {
    uid: String,
    version: String,
    event: Event,
}

impl Saved {
    fn from_graph(item: Occurrence) -> Result<Self> {
        ensure!(!item.id.trim().is_empty(), Review);
        let version = item.edit_tag().ok_or(Review)?.to_owned();
        let (uid, event) = item.into_event()?.ok_or(Review)?;
        Ok(Self {
            uid,
            version,
            event,
        })
    }
}

impl Outlook<'_> {
    pub(super) fn operation(&self, source: i64, tx: &str) -> Result<Change> {
        self.conn.query_row("SELECT p.external_uid,p.action,p.local_event_id,p.expected_tag,p.original,p.attempted
            FROM microsoft_changes p JOIN event_sync_map m
            ON m.source_id=p.source_id AND m.external_uid=p.external_uid AND m.local_event_id=p.local_event_id
            WHERE p.source_id=?1 AND p.transaction_id=?2",params![source,tx],|r|Ok(Change {
                source,tx:tx.to_owned(),uid:r.get(0)?,action:r.get(1)?,local:r.get(2)?,
                tag:r.get(3)?,original:r.get(4)?,attempted:r.get(5)?,
            })).context("The queued Outlook appointment has changed.")
    }

    fn check_target(&self, account: &Account, op: &Change) -> Result<()> {
        let ready:bool=self.conn.query_row("SELECT EXISTS(
            SELECT 1 FROM microsoft_changes p JOIN calendar_sources c ON c.id=p.source_id
            JOIN event_sync_map m ON m.source_id=p.source_id AND m.external_uid=p.external_uid
            WHERE p.transaction_id=?1 AND c.id=?2 AND p.external_uid=?3 AND p.local_event_id=?4
              AND p.action=?5 AND p.expected_tag IS ?6 AND p.review=0 AND m.local_event_id=?4
              AND c.enabled=1 AND c.source_type='microsoft_graph' AND c.sync_capability='read_write')",
            params![op.tx,account.id,op.uid,op.local,op.action,op.tag], |r|r.get(0))?;
        ensure!(
            ready
                && op.source == account.id
                && account.handle.is_some()
                && self.account(account.id)? == *account,
            "Outlook account, permissions or appointment changed. Sync again."
        );
        Ok(())
    }

    fn pre_send(&self, account: &Account, op: &Change) -> Result<()> {
        write_transaction(self.conn, || {
            self.check_target(account, op)?;
            self.conn.execute(
                "UPDATE microsoft_changes SET attempted=1 WHERE transaction_id=?1",
                [&op.tx],
            )?;
            Ok(())
        })
    }

    fn transmit<F: FnMut(Request) -> Result<Response>>(
        &self,
        account: &Account,
        op: &Change,
        writer: &mut Writer<F>,
    ) -> Result<Option<Saved>> {
        self.check_target(account, op)?;
        let event = EventService::new(self.conn)
            .get(op.local)?
            .context("Missing queued Outlook appointment.")?;
        if op.action == "create" {
            ensure!(op.uid == format!("pending:{}", op.tx), Review);
            let body = payload::fields(&event, None)?;
            self.pre_send(account, op)?;
            let created = writer.create(&op.tx, body)?;
            return Ok(Some(Saved::from_graph(created)?));
        }
        // Re-read before every mutation, including retries. A newly added
        // guest or a series conversion must stop the operation.
        let Some(current) = writer.current(&op.uid)? else {
            ensure!(op.action == "delete" && op.attempted, Review);
            return Ok(None);
        };
        let remote = Saved::from_graph(current)?;
        if op.action == "update" && op.attempted && payload::same(&remote.event, &event) {
            return Ok(Some(remote));
        }
        ensure!(op.tag.as_deref() == Some(&remote.version), Review);
        if op.action == "delete" {
            self.pre_send(account, op)?;
            writer.delete(&op.uid, &remote.version)?;
            return Ok(None);
        }
        ensure!(op.action == "update", Review);
        let before = payload::restore(op.original.as_deref().ok_or(Review)?, op.local)?;
        ensure!(payload::same(&before, &remote.event), Review);
        let body = payload::fields(&event, Some(&before))?;
        self.pre_send(account, op)?;
        let updated = writer.update(&op.uid, &remote.version, body)?;
        Ok(Some(Saved::from_graph(updated)?))
    }

    pub(super) fn finish(&self, op: &Change) -> Result<()> {
        let removed = self.conn.execute(
            "DELETE FROM microsoft_changes
            WHERE source_id=?1 AND transaction_id=?2 AND local_event_id=?3",
            params![op.source, op.tx, op.local],
        )?;
        ensure!(removed == 1, "Outlook change no longer pending.");
        Ok(())
    }

    fn accept(&self, account: &Account, op: &Change, saved: Option<Saved>) -> Result<()> {
        write_transaction(self.conn, || {
            self.check_target(account, op)?;
            self.finish(op)?;
            let events = EventService::new(self.conn);
            match saved {
                None => {
                    ensure!(op.action == "delete", Review);
                    events.delete(op.local)?;
                }
                Some(mut saved) => {
                    let changed=self.conn.execute(
                        "UPDATE event_sync_map SET external_uid=?1,external_etag_hash=?2,last_seen_at=?3,
                         first_missing_at=NULL,purge_after_at=NULL
                         WHERE source_id=?4 AND local_event_id=?5 AND external_uid=?6",
                         params![saved.uid,saved.version,chrono::Local::now().to_rfc3339(),op.source,op.local,op.uid])?;
                    ensure!(changed == 1, "Outlook mapping changed during sync.");
                    saved.event.id = Some(op.local);
                    events.update(&saved.event)?;
                }
            }
            Ok(())
        })
    }

    /// The account mutex serialises sync with sign-in, discard and disconnect.
    pub(in crate::services::calendar_sync::microsoft) fn push(
        &self,
        account: &Account,
        http: &Client,
        token: &str,
        execute: impl FnMut(Request) -> Result<Response>,
    ) -> Result<super::super::Pushed> {
        let mut writer = Writer {
            http,
            token,
            calendar: &account.identity.calendar,
            execute,
        };
        let mut pushed = super::super::Pushed::default();
        for pending in self.pending(account.id)? {
            if pending.review {
                continue;
            }
            let op = self.operation(account.id, &pending.id)?;
            match self.transmit(account, &op, &mut writer) {
                Ok(result) => {
                    if let Some(saved) = &result {
                        pushed
                            .saved
                            .insert(saved.uid.clone(), (op.tag.clone(), saved.version.clone()));
                    } else {
                        pushed.deleted.insert(op.uid.clone());
                    }
                    self.accept(account, &op, result)?;
                }
                Err(err) => {
                    if err.is::<Review>() {
                        self.conn.execute(
                            "UPDATE microsoft_changes SET review=1 WHERE transaction_id=?1",
                            [&op.tx],
                        )?;
                    }
                    return Err(err);
                }
            }
        }
        Ok(pushed)
    }
}
