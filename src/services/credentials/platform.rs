//! Never silently fall back to an in-memory or plaintext store.
use anyhow::{anyhow, Result};
use zeroize::Zeroizing;

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
mod native {
    use super::*;
    use keyring::{Entry, Error};

    fn unavailable(_: Error) -> anyhow::Error {
        anyhow!("Desktop credential store unavailable. Unlock it and try again.")
    }

    fn entry(key: &str) -> Result<Entry> {
        Entry::new("com.kenboyle.rust-calendar", key).map_err(unavailable)
    }

    pub fn read(key: &str) -> Result<Option<Zeroizing<String>>> {
        match entry(key)?.get_password() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(Error::NoEntry) => Ok(None),
            Err(err) => Err(unavailable(err)),
        }
    }

    pub fn write(key: &str, value: &str) -> Result<()> {
        entry(key)?.set_password(value).map_err(unavailable)
    }

    pub fn delete(key: &str) -> Result<()> {
        match entry(key)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(err) => Err(unavailable(err)),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod native {
    use super::*;
    pub fn read(_: &str) -> Result<Option<Zeroizing<String>>> {
        Err(anyhow!("No supported desktop credential store"))
    }
    pub fn write(_: &str, _: &str) -> Result<()> {
        Err(anyhow!("No supported desktop credential store"))
    }
    pub fn delete(_: &str) -> Result<()> {
        Err(anyhow!("No supported desktop credential store"))
    }
}

pub(super) use native::{delete, read, write};
