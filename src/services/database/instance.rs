//! One desktop owner per calendar. SQLite still coordinates the owner's worker connections.
use anyhow::{ensure, Context, Result};
use std::cell::Cell;
use std::fs::{File, TryLockError};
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
    super::privacy::calendar_directory(parent)?;
    Ok(parent
        .canonicalize()?
        .join(path.file_name().context("Invalid calendar filename")?))
}

impl CalendarInstance {
    fn claim(path: &Path) -> Result<Option<Self>> {
        let lock_path = super::sidecar(path, ".lock");
        let mut options = File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options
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
        if let Some(parent) = path.parent() {
            super::privacy::calendar_directory(parent)?;
        }
        if path.try_exists()? {
            super::privacy::database(&path)?;
        }
        BackupService::auto_backup_on_startup(&path, None)
            .context("Could not back up the calendar before schema updates")?;
        let mut database = Self::new(path.to_str().context("Invalid calendar path")?)?;
        database.initialize_schema()?;
        // A locked desktop store must never make local events inaccessible.
        // Keep any unmigrated values in the private original and offer retry.
        let conn = database.connection();
        let before_migration = conn.total_changes();
        if crate::services::google_account::migrate(conn).is_err() {
            log::warn!("Unlock the desktop credential store to finish protecting Google sign-in");
        }
        if crate::services::calendar_sync::CalendarSourceService::new(conn)
            .protect_legacy_links()
            .is_err()
        {
            log::warn!("Unlock the desktop credential store to finish protecting subscriptions");
        }
        if conn.total_changes() != before_migration {
            let checkpoint = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |row| {
                row.get::<_, i64>(0)
            });
            if !matches!(checkpoint, Ok(0)) {
                log::warn!("Could not truncate the private journal after credential migration");
            }
        }
        database.instance = Some(instance);
        Ok(Some(database))
    }

    pub(crate) fn activation_requested(&self) -> bool {
        self.instance
            .as_ref()
            .is_some_and(CalendarInstance::activation_requested)
    }
}
