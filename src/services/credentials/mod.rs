//! Only opaque, profile-specific handles cross the SQLite boundary. A
//! calendar copied to a different path must not use the owner's credentials.
use anyhow::{ensure, Context, Result};
use oauth2::CsrfToken;
use ring::digest::{digest, SHA256};
use rusqlite::Connection;
use zeroize::Zeroizing;

#[cfg(not(test))]
mod platform;
#[cfg(test)]
#[path = "fake.rs"]
mod platform;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Google,
    Microsoft,
    Feed,
}

impl Kind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Google => "google:",
            Self::Microsoft => "microsoft:",
            Self::Feed => "feed:",
        }
    }

    pub fn recognises(self, handle: &str) -> bool {
        handle.strip_prefix(self.prefix()).is_some_and(|id| {
            id.len() == 22
                && id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
    }

    fn key(self, conn: &Connection, handle: &str) -> Result<String> {
        ensure!(
            self.recognises(handle),
            "Invalid calendar credential reference"
        );
        let path = conn.path().context("Missing calendar profile path")?;
        let hash = digest(&SHA256, path.as_bytes());
        let profile = hash.as_ref()[..16]
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        Ok(format!("{profile}/{handle}"))
    }

    pub fn read(self, conn: &Connection, handle: &str) -> Result<Zeroizing<String>> {
        self.read_optional(conn, handle)?
            .context("Saved credential missing. Reconnect Google or re-enter the subscription URL in Settings.")
    }

    /// A missing item after restore can be re-entered. A locked store must
    /// propagate its error so a known calendar cannot be silently replaced.
    pub(crate) fn read_optional(
        self,
        conn: &Connection,
        handle: &str,
    ) -> Result<Option<Zeroizing<String>>> {
        platform::read(&self.key(conn, handle)?)
    }

    pub fn delete(self, conn: &Connection, handle: &str) -> Result<()> {
        platform::delete(&self.key(conn, handle)?)
    }

    /// A restored reference may already be missing. A locked store must
    /// instead leave the reference available so the user can retry removal.
    pub fn check_removal(self, conn: &Connection, handle: &str) -> Result<()> {
        self.read_optional(conn, handle)?;
        Ok(())
    }

    pub fn write_verified(self, conn: &Connection, handle: &str, value: &str) -> Result<()> {
        ensure!(!value.is_empty(), "Cannot store an empty credential");
        platform::write(&self.key(conn, handle)?, value)?;
        ensure!(
            self.read(conn, handle)?.as_str() == value,
            "Could not verify the desktop credential"
        );
        Ok(())
    }

    /// Verify a new item before switching references. A failed database
    /// update must leave the previous item and reference usable together.
    pub fn replace<T>(
        self,
        conn: &Connection,
        previous: Option<&str>,
        value: &str,
        commit: impl FnOnce(&str) -> Result<T>,
    ) -> Result<T> {
        let handle = format!("{}{}", self.prefix(), CsrfToken::new_random().secret());
        let key = self.key(conn, &handle)?;
        let outcome = self
            .write_verified(conn, &handle, value)
            .and_then(|()| commit(&handle));
        if outcome.is_err() {
            if platform::delete(&key).is_err() {
                log::warn!("Could not remove an unused Rust Calendar credential");
            }
        } else if let Some(old) = previous.filter(|p| self.recognises(p)) {
            if self.delete(conn, old).is_err() {
                log::warn!("Could not remove a superseded Rust Calendar credential");
            }
        }
        outcome
    }
}

#[cfg(test)]
pub(crate) use platform::LOCKED;
