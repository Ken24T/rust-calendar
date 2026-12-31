use super::{Account, Identity, Outlook, Registration};
use crate::models::calendar_source::{CalendarSource, MICROSOFT_GRAPH_SOURCE_TYPE};
use crate::services::{
    calendar_sync::CalendarSourceService, credentials::Kind, database::write_transaction,
};
use anyhow::{ensure, Context, Result};
use rusqlite::params;

impl Account {
    pub(super) fn verify(&self, reg: &Registration, identity: &Identity) -> Result<()> {
        ensure!(
            self.registration == *reg
                && self.identity.subject == identity.subject
                && self.identity.calendar == identity.calendar,
            "This sign-in belongs to a different account or calendar. Add it separately."
        );
        Ok(())
    }
}

impl Outlook<'_> {
    pub(super) fn account(&self, id: i64) -> Result<Account> {
        self.conn
            .query_row(
                "SELECT tenant_id,client_id,subject,calendar_id,address,credential_ref
             FROM microsoft_accounts WHERE source_id=?1",
                [id],
                |row| {
                    Ok(Account {
                        id,
                        registration: Registration {
                            tenant: row.get(0)?,
                            client: row.get(1)?,
                        },
                        identity: Identity {
                            subject: row.get(2)?,
                            calendar: row.get(3)?,
                            address: row.get(4)?,
                        },
                        handle: row.get(5)?,
                    })
                },
            )
            .context("Outlook account unavailable.")
    }

    pub(super) fn save(
        &self,
        reg: &Registration,
        identity: &Identity,
        refresh: &str,
        previous: Option<&Account>,
    ) -> Result<CalendarSource> {
        if let Some(old) = previous {
            old.verify(reg, identity)?;
        }
        let prior = previous.and_then(|a| a.handle.as_deref());
        Kind::Microsoft.replace(self.conn, prior, refresh, |handle| {
            write_transaction(self.conn, || {
                let sources = CalendarSourceService::new(self.conn);
                if let Some(old) = previous {
                    ensure!(self.account(old.id)? == *old, "Outlook changed during sign-in. Retry.");
                    self.conn.execute(
                        "UPDATE microsoft_accounts SET credential_ref=?1, address=?2 WHERE source_id=?3",
                        params![handle, identity.address, old.id],
                    )?;
                    sources.set_enabled(old.id, false)?;
                    return sources.get_by_id(old.id)?.context("Missing Outlook source.");
                }

                let exists: bool = self.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM microsoft_accounts
                     WHERE tenant_id=?1 AND client_id=?2 AND subject=?3)",
                    params![reg.tenant, reg.client, identity.subject], |r| r.get(0),
                )?;
                ensure!(!exists, "Outlook account already added. Use Reconnect on the existing calendar.");
                let label = format!("Outlook · {}", identity.address);
                let mut name = label.clone();
                let mut suffix = 2;
                while self.conn.prepare_cached("SELECT 1 FROM calendar_sources WHERE name=?1")?.exists([&name])? {
                    name = format!("{label} ({suffix})");
                    suffix += 1;
                }
                let source = sources.insert_source(CalendarSource {
                    name,
                    source_type: MICROSOFT_GRAPH_SOURCE_TYPE.into(),
                    enabled: false,
                    sync_past_days: 30,
                    sync_future_days: 90,
                    ..Default::default()
                })?;
                self.conn.execute(
                    "INSERT INTO microsoft_accounts
                     (source_id, tenant_id, client_id, subject, calendar_id, address, credential_ref)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![source.id, reg.tenant, reg.client, identity.subject, identity.calendar, identity.address, handle],
                )?;
                Ok(source)
            })
        })
    }
}
