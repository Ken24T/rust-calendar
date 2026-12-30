//! Desktop sign-in and token lifecycle. SQLite only stores account metadata
//! and an opaque reference to a verified, profile-bound keyring entry.
use super::oauth_callback as callback;
mod oauth;
#[cfg(test)]
mod tests;

use crate::{models::google_account::GoogleAccount, services::credentials::Kind};
use anyhow::{anyhow, ensure, Context, Result};
use chrono::{DateTime, Duration, Local};
use oauth2::{
    basic::{BasicTokenResponse, BasicTokenType},
    TokenResponse,
};
use reqwest::blocking::Client;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use zeroize::{ZeroizeOnDrop, Zeroizing};

// The scheduler and the settings worker use separate connections. Keep a
// refresh from racing a disconnect or rotating the same token twice.
static ACCOUNT_WRITE: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, ZeroizeOnDrop)]
struct Credentials {
    client_id: String,
    client_secret: String,
    email: String,
    access: String,
    refresh: String,
    expires_at: Option<String>,
    scope: Option<String>,
}

impl Credentials {
    fn apply(&mut self, response: &BasicTokenResponse, connecting: bool) -> Result<()> {
        ensure!(
            response.token_type() == &BasicTokenType::Bearer
                && !response.access_token().secret().is_empty(),
            "Google did not return a usable access token"
        );
        if let Some(scopes) = response.scopes() {
            ensure!(
                scopes.iter().any(|scope| matches!(
                    scope.as_str(),
                    oauth::EVENTS | "https://www.googleapis.com/auth/calendar"
                )),
                "Calendar event permission was declined. Reconnect and allow access to events."
            );
            self.scope = Some(
                scopes
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        if let Some(token) = response.refresh_token() {
            self.refresh = token.secret().clone();
        } else if connecting {
            // Never carry a previous account's token over to a new grant.
            self.refresh.clear();
        }
        ensure!(
            !self.refresh.trim().is_empty(),
            "Google did not grant offline access. Reconnect and approve access."
        );
        let lifetime = response
            .expires_in()
            .and_then(|d| Duration::from_std(d).ok())
            .filter(|d| *d > Duration::zero())
            .context("Invalid Google token lifetime")?;
        self.expires_at = Some(
            Local::now()
                .checked_add_signed(lifetime)
                .context("Invalid Google token expiry")?
                .to_rfc3339(),
        );
        self.access = response.access_token().secret().clone();
        Ok(())
    }

    fn current(&self) -> bool {
        !self.access.is_empty()
            && self
                .expires_at
                .as_deref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .is_some_and(|expiry| expiry > Local::now() + Duration::minutes(1))
    }
}

pub struct GoogleAccountService<'a> {
    conn: &'a Connection,
    client: Client,
}

impl<'a> GoogleAccountService<'a> {
    pub fn new(conn: &'a Connection) -> Result<Self> {
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .context("Could not initialise Google sign-in")?;
        Ok(Self { conn, client })
    }

    /// Safe to call when drawing settings. Never opens the keyring.
    pub fn status(conn: &Connection) -> Result<GoogleAccount> {
        Ok(conn
            .query_row(
                "SELECT oauth_client_id, account_email, expires_at, credential_ref IS NOT NULL,
                    access_token IS NOT NULL OR refresh_token IS NOT NULL
               FROM google_account WHERE id=1",
                [],
                |row| {
                    Ok(GoogleAccount {
                        oauth_client_id: row.get(0)?,
                        account_email: row.get(1)?,
                        expires_at: row.get(2)?,
                        has_credential: row.get(3)?,
                        legacy_pending: row.get(4)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default())
    }

    fn handle(&self) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT credential_ref FROM google_account WHERE id=1",
                [],
                |row| row.get(0),
            )
            .optional()?
            .flatten())
    }

    fn credentials(&self) -> Result<(String, Credentials)> {
        migrate_locked(self.conn)?;
        let handle = self
            .handle()?
            .context("Connect your Google account in Settings")?;
        let raw = Kind::Google.read(self.conn, &handle)?;
        let stored: Credentials = serde_json::from_str(&raw)
            .map_err(|_| anyhow!("Unreadable Google credentials. Please reconnect."))?;
        let state = Self::status(self.conn)?;
        ensure!(
            state.account_email.as_ref() == Some(&stored.email)
                && state.oauth_client_id.as_ref() == Some(&stored.client_id),
            "Google account details changed. Please reconnect."
        );
        Ok((handle, stored))
    }

    pub fn connect(&self, id: &str, secret: &str, cancelled: &AtomicBool) -> Result<GoogleAccount> {
        let original = self.handle()?;
        let token = oauth::authorise(&self.client, id.trim(), secret.trim(), cancelled, |url| {
            webbrowser::open(url).map_err(|_| {
                anyhow!("Cannot open your default browser. Check the desktop browser setting and retry.")
            })
        })?;
        let mut credentials = Credentials {
            client_id: id.trim().into(),
            client_secret: secret.trim().into(),
            email: String::new(),
            access: String::new(),
            refresh: String::new(),
            expires_at: None,
            scope: None,
        };
        credentials.apply(&token, true)?;
        credentials.email = oauth::email(&self.client, &credentials.access)?;
        let _guard = ACCOUNT_WRITE
            .lock()
            .map_err(|_| anyhow!("Google sign-in interrupted"))?;
        ensure!(
            !cancelled.load(Ordering::Relaxed),
            "Google sign-in cancelled"
        );
        ensure!(
            self.handle()? == original,
            "Account changed during sign-in. Retry the connection."
        );
        save(self.conn, original.as_deref(), &credentials, true)?;
        Self::status(self.conn)
    }

    pub fn disconnect(&self) -> Result<()> {
        let _guard = ACCOUNT_WRITE
            .lock()
            .map_err(|_| anyhow!("Google account unavailable"))?;
        self.clear()
    }

    fn clear(&self) -> Result<()> {
        if let Some(handle) = self.handle()? {
            Kind::Google.delete(self.conn, &handle)?;
        }
        self.conn.execute(
            "UPDATE google_account SET credential_ref=NULL,account_email=NULL,
            access_token=NULL,refresh_token=NULL,token_type=NULL,scope=NULL,expires_at=NULL,
            last_error=NULL,connected_at=NULL,updated_at=?1 WHERE id=1",
            [Local::now().to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn valid_access_token(&self) -> Result<String> {
        self.access(false)
    }

    pub fn refresh_access_token(&self) -> Result<GoogleAccount> {
        self.access(true)?;
        Self::status(self.conn)
    }

    fn access(&self, force: bool) -> Result<String> {
        let _guard = ACCOUNT_WRITE
            .lock()
            .map_err(|_| anyhow!("Google account unavailable"))?;
        let (handle, mut credentials) = self.credentials()?;
        if force || !credentials.current() {
            ensure!(
                !credentials.refresh.is_empty(),
                "Reconnect Google to grant offline access"
            );
            let response = oauth::refresh(
                &self.client,
                &credentials.client_id,
                &credentials.client_secret,
                &credentials.refresh,
            );
            self.complete_refresh(&handle, &mut credentials, response)?;
        }
        Ok(std::mem::take(&mut credentials.access))
    }

    fn complete_refresh(
        &self,
        handle: &str,
        credentials: &mut Credentials,
        response: Result<BasicTokenResponse>,
    ) -> Result<()> {
        ensure!(
            self.handle()?.as_deref() == Some(handle),
            "Google account changed during token refresh"
        );
        if response
            .as_ref()
            .is_err_and(|e| e.is::<oauth::InvalidGrant>())
        {
            self.clear()?;
        }
        credentials.apply(&response?, false)?;
        // An ordinary refresh must keep same-profile backups usable. Only
        // reconnecting replaces the grant. The keyring owns token expiry
        // even if the display metadata cannot be updated after rotation.
        let value = Zeroizing::new(serde_json::to_string(credentials)?);
        Kind::Google.write_verified(self.conn, handle, &value)?;
        let changed = self.conn.execute(
            "UPDATE google_account SET expires_at=?1,scope=?2,last_error=NULL,updated_at=?3
             WHERE id=1 AND credential_ref=?4",
            params![
                credentials.expires_at,
                credentials.scope,
                Local::now().to_rfc3339(),
                handle
            ],
        )?;
        ensure!(changed == 1, "Google account changed during token refresh");
        Ok(())
    }
}

fn save(
    conn: &Connection,
    previous: Option<&str>,
    credentials: &Credentials,
    new_login: bool,
) -> Result<()> {
    let value = Zeroizing::new(serde_json::to_string(credentials)?);
    Kind::Google.replace(conn, previous, &value, |handle| {
        let changed = conn.execute(
            "INSERT INTO google_account (id, oauth_client_id, account_email, credential_ref,
                expires_at,scope,token_type,connected_at,updated_at)
             VALUES(1,?1,?2,?3,?4,?5,'Bearer',?6,?6)
             ON CONFLICT(id) DO UPDATE SET oauth_client_id=excluded.oauth_client_id,
                account_email=excluded.account_email,credential_ref=excluded.credential_ref,
                access_token=NULL,refresh_token=NULL,last_error=NULL,expires_at=excluded.expires_at,
                scope=excluded.scope,token_type=excluded.token_type,updated_at=excluded.updated_at,
                connected_at=CASE WHEN ?7 THEN excluded.connected_at
                    ELSE COALESCE(google_account.connected_at,excluded.connected_at) END
             WHERE google_account.credential_ref IS ?8",
            params![
                credentials.client_id,
                credentials.email,
                handle,
                credentials.expires_at,
                credentials.scope,
                Local::now().to_rfc3339(),
                new_login,
                previous,
            ],
        )?;
        ensure!(
            changed == 1,
            "Google account changed while saving credentials"
        );
        Ok(())
    })
}

pub(crate) fn migrate(conn: &Connection) -> Result<()> {
    let _guard = ACCOUNT_WRITE
        .lock()
        .map_err(|_| anyhow!("Google account unavailable"))?;
    migrate_locked(conn)
}

fn migrate_locked(conn: &Connection) -> Result<()> {
    let legacy = conn
        .query_row(
            "SELECT oauth_client_id,account_email,access_token,refresh_token,expires_at,scope
         FROM google_account WHERE id=1 AND credential_ref IS NULL
         AND (access_token IS NOT NULL OR refresh_token IS NOT NULL)",
            [],
            |row| {
                Ok(Credentials {
                    client_id: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    client_secret: String::new(),
                    email: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    access: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    refresh: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    expires_at: row.get(4)?,
                    scope: row.get(5)?,
                })
            },
        )
        .optional()?;
    if let Some(legacy) = legacy {
        save(conn, None, &legacy, false)?;
    }
    Ok(())
}
