//! One desktop owner per calendar. SQLite still coordinates the owner's worker connections.
use anyhow::{ensure, Context, Result};
use std::cell::Cell;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::Database;
use crate::services::backup::BackupService;

pub(super) struct CalendarInstance {
    // Never unlink this file. Another process could lock a new inode while we
    // still hold the old one. The OS releases our lock even on a crash.
    file: File,
    last_request: Cell<Option<SystemTime>>,
    next_poll: Cell<Instant>,
}

fn calendar_path(path: &Path) -> Result<PathBuf> {
    if path.try_exists()? {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            ensure!(
                path.metadata()?.nlink() == 1,
                "Cannot safely open a hard-linked calendar with separate SQLite journals"
            );
        }
        return Ok(path.canonicalize()?);
    }
    ensure!(
        !path.is_symlink(),
        "The calendar link points to a missing file"
    );
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    Ok(parent
        .canonicalize()?
        .join(path.file_name().context("Invalid calendar filename")?))
}

impl CalendarInstance {
    fn claim(path: &Path) -> Result<Option<Self>> {
        let lock_path = super::sidecar(path, ".lock");
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .with_context(|| format!("Cannot open {}", lock_path.display()))?;
        let last_request = Cell::new(file.metadata()?.modified().ok());
        match file.try_lock() {
            Ok(()) => Ok(Some(Self {
                file,
                last_request,
                next_poll: Cell::new(Instant::now()),
            })),
            Err(TryLockError::WouldBlock) => {
                // Best-effort wake-up. Lock ownership never depends on timestamps.
                let _ = file.set_modified(SystemTime::now());
                Ok(None)
            }
            Err(TryLockError::Error(err)) => Err(err).context("Cannot lock the calendar"),
        }
    }

    fn activation_requested(&self) -> bool {
        let now = Instant::now();
        if now < self.next_poll.get() {
            return false;
        }
        self.next_poll.set(now + Duration::from_millis(500));
        let Ok(modified) = self.file.metadata().and_then(|meta| meta.modified()) else {
            return false;
        };
        self.last_request.replace(Some(modified)) != Some(modified)
    }
}

impl Database {
    /// Claim the calendar before reading or changing it. A duplicate launch
    /// returns None without opening SQLite, rotating backups or starting a UI.
    pub fn open_calendar(path: &Path) -> Result<Option<Self>> {
        let path = calendar_path(path)?;
        let Some(instance) = CalendarInstance::claim(&path)? else {
            return Ok(None);
        };
        BackupService::auto_backup_on_startup(&path, None)
            .context("Could not back up the calendar before schema updates")?;
        let mut database = Self::new(path.to_str().context("Invalid calendar path")?)?;
        database.initialize_schema()?;
        database.instance = Some(instance);
        Ok(Some(database))
    }

    pub(crate) fn activation_requested(&self) -> bool {
        self.instance
            .as_ref()
            .is_some_and(CalendarInstance::activation_requested)
    }
}
