//! One primary calendar per signed-in Microsoft account. The address is a
//! display label. Tenant, app, pairwise subject and calendar ID pin the source.
mod changes;
mod events;
mod graph;
mod oauth;
mod store;

use super::CalendarSource;
use crate::services::{credentials::Kind, database::write_transaction};
use anyhow::{anyhow, ensure, Context, Result};
use graph::Identity;
pub(crate) use graph::{RetryAfter, Window};
use oauth::Registration;
use reqwest::blocking::Client;
use rusqlite::{params, Connection};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, MutexGuard,
    },
    time::Duration,
};

static ACCOUNT_WRITE: Mutex<()> = Mutex::new(());

fn lock() -> Result<MutexGuard<'static, ()>> {
    ACCOUNT_WRITE
        .lock()
        .map_err(|_| anyhow!("Restart Rust Calendar to reconnect Outlook."))
}

fn http() -> Result<Client> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .https_only(true)
        .timeout(Duration::from_secs(30))
        .build()
        .context("Cannot start Microsoft sign-in.")
}

#[derive(PartialEq, Eq)]
pub(crate) struct Account {
    id: i64,
    registration: Registration,
    identity: Identity,
    handle: Option<String>,
}

pub(crate) struct AccountStatus {
    pub address: String,
    pub connected: bool,
}

pub(crate) struct Outlook<'a> {
    conn: &'a Connection,
}

impl<'a> Outlook<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn status(&self, id: i64) -> Result<AccountStatus> {
        let account = self.account(id)?;
        Ok(AccountStatus {
            address: account.identity.address,
            connected: account.handle.is_some(),
        })
    }

    pub fn connect(&self, tenant: &str, client: &str, cancelled: &AtomicBool) -> Result<String> {
        self.sign_in(Registration::new(tenant, client)?, None, cancelled)
    }

    pub fn reconnect(&self, id: i64, cancelled: &AtomicBool) -> Result<String> {
        let old = self.account(id)?;
        self.sign_in(old.registration.clone(), Some(old), cancelled)
    }

    fn sign_in(
        &self,
        reg: Registration,
        previous: Option<Account>,
        cancelled: &AtomicBool,
    ) -> Result<String> {
        let http = http()?;
        let grant = reg.authorise(&http, cancelled, |url| {
            webbrowser::open(url)
                .map_err(|_| anyhow!("Could not open your browser for Microsoft sign-in."))
        })?;
        let identity = graph::identify(&mut |url| graph::get(&http, &grant.access, url))?;
        let _guard = lock()?;
        ensure!(!cancelled.load(Ordering::Relaxed), "Sign-in cancelled.");
        let source = self.save(&reg, &identity, &grant.refresh, previous.as_ref())?;
        Ok(format!(
            "Connected {}. {} is paused. Preview the next seven days before enabling sync.",
            identity.address, source.name
        ))
    }

    pub fn disconnect(&self, id: i64) -> Result<String> {
        let _guard = lock()?;
        let account = self.account(id)?;
        let handle = account.handle.context("Outlook is already disconnected.")?;
        Kind::Microsoft.check_removal(self.conn, &handle)?;
        write_transaction(self.conn, || {
            let changed = self.conn.execute(
                "UPDATE microsoft_accounts SET credential_ref=NULL WHERE source_id=?1 AND credential_ref=?2",
                params![id, handle],
            )?;
            ensure!(changed == 1, "Outlook account changed. Retry disconnect.");
            super::CalendarSourceService::new(self.conn).set_enabled(id, false)
        })?;
        Kind::Microsoft.delete(self.conn, &handle).context(
            "Disconnected. The old credential could not be removed from the desktop keyring.",
        )?;
        Ok("Outlook disconnected. Cached events remain read-only on this device.".into())
    }

    pub(super) fn download(
        &self,
        source: &CalendarSource,
        window: Window,
        apply: bool,
    ) -> Result<Download> {
        let http = http()?;
        self.fetch(
            source,
            window,
            apply,
            &http,
            |token, url| graph::get(&http, token, url),
            |account, access| {
                self.push(account, &http, access, |request| {
                    http.execute(request).map_err(|_| {
                        anyhow!("Could not reach Microsoft Graph. The change remains queued.")
                    })
                })
            },
        )
    }

    #[cfg(test)]
    fn download_with(
        &self,
        source: &CalendarSource,
        window: Window,
        http: &impl oauth2::SyncHttpClient,
        read: impl FnMut(&str, url::Url) -> Result<Vec<u8>>,
    ) -> Result<Download> {
        self.fetch(source, window, false, http, read, |_, _| unreachable!())
    }

    fn fetch(
        &self,
        source: &CalendarSource,
        window: Window,
        apply: bool,
        http: &impl oauth2::SyncHttpClient,
        mut read: impl FnMut(&str, url::Url) -> Result<Vec<u8>>,
        flush: impl FnOnce(&Account, &str) -> Result<Pushed>,
    ) -> Result<Download> {
        let (account, access, pushed) = {
            let _guard = lock()?;
            let account = self.account(source.id.context("Missing Outlook source.")?)?;
            let handle = account
                .handle
                .as_deref()
                .context("Reconnect Outlook in Settings.")?;
            let saved = Kind::Microsoft
                .read_optional(self.conn, handle)?
                .context("Reconnect Outlook to restore calendar access.")?;
            let grant = account.registration.refresh(http, &saved)?;
            let identity = graph::identify(&mut |url| read(&grant.access, url))?;
            account.verify(&account.registration, &identity)?;
            if saved != grant.refresh {
                // Keep the same profile handle across routine rotations.
                // A restored backup must use the latest grant for this
                // identity. Only explicit reconnection replaces the handle.
                ensure!(
                    self.account(account.id)? == account,
                    "Outlook changed during refresh."
                );
                Kind::Microsoft.write_verified(self.conn, handle, &grant.refresh)?;
            }
            ensure!(
                !source.outlook_edits() || grant.write_granted,
                "Reconnect Outlook and approve calendar editing."
            );
            let pushed = if apply && source.enabled && source.outlook_edits() {
                flush(&account, &grant.access)?
            } else {
                Pushed::default()
            };
            (account, grant.access, pushed)
        };
        let mut versions = std::collections::HashMap::new();
        let mut events = graph::view_with_versions(
            &mut |url| read(&access, url),
            &account.identity.calendar,
            window,
            source.outlook_edits().then_some(&mut versions),
        )?;
        // A view read immediately after a successful mutation can still
        // show the previous version. Do not undo an acknowledged change.
        events.retain(|(id, _)| {
            if pushed.deleted.contains(id) {
                return false;
            }
            if let Some((Some(old), _)) = pushed.saved.get(id) {
                return versions.get(id) != Some(old);
            }
            true
        });
        let seen: std::collections::HashSet<_> = events.iter().map(|(id, _)| id.as_str()).collect();
        for (id, (_, tag)) in &pushed.saved {
            if !seen.contains(id.as_str()) {
                versions.insert(id.clone(), tag.clone());
            }
        }
        Ok(Download {
            account,
            events,
            window,
            versions,
            deleted: pushed.deleted.len(),
        })
    }
}

#[derive(Default)]
struct Pushed {
    saved: std::collections::HashMap<String, (Option<String>, String)>,
    deleted: std::collections::HashSet<String>,
}

pub(super) struct Download {
    account: Account,
    pub events: Vec<(String, crate::models::event::Event)>,
    pub window: Window,
    pub versions: std::collections::HashMap<String, String>,
    pub deleted: usize,
}

impl Download {
    pub(super) fn verify(&self, conn: &Connection, id: i64) -> Result<()> {
        ensure!(
            self.account == Outlook::new(conn).account(id)?,
            "Outlook account changed during sync. Please retry."
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;
