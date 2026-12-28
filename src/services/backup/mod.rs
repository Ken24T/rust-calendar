mod snapshot;

use anyhow::{Context, Result};
use chrono::{DateTime, Local};
use std::fs;
use std::path::{Path, PathBuf};

/// Information about a backup file
#[derive(Debug, Clone)]
pub struct BackupInfo {
    pub path: PathBuf,
    pub filename: String,
    pub created_at: DateTime<Local>,
    pub size_bytes: u64,
}

impl BackupInfo {
    /// Parse backup info from a file path
    fn from_path(path: PathBuf) -> Result<Self> {
        let metadata = fs::metadata(&path)
            .with_context(|| format!("Failed to get metadata for {:?}", path))?;

        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();

        let created_at = metadata
            .created()
            .or_else(|_| metadata.modified())
            .with_context(|| format!("Failed to get creation time for {:?}", path))?;

        let created_at = DateTime::<Local>::from(created_at);
        let size_bytes = metadata.len();

        Ok(BackupInfo {
            path,
            filename,
            created_at,
            size_bytes,
        })
    }
}

/// Recovery itself failed after a restore. Cached UI data must no longer be written.
#[derive(Debug)]
pub(crate) struct RecoveryFailure(PathBuf);

impl std::fmt::Display for RecoveryFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Automatic recovery failed. The previous calendar was backed up to {}",
            self.0.display()
        )
    }
}

/// Service for managing database backups
pub struct BackupService;

impl BackupService {
    /// Get the default backup directory in AppData
    pub fn default_backup_dir() -> Result<PathBuf> {
        let app_data = directories::BaseDirs::new()
            .context("Failed to get base directories")?
            .data_dir()
            .to_path_buf();

        let backup_dir = app_data.join("rust-calendar").join("backups");

        // Create directory if it doesn't exist
        if !backup_dir.try_exists()? {
            fs::create_dir_all(&backup_dir)
                .with_context(|| format!("Failed to create backup directory: {:?}", backup_dir))?;
        }

        Ok(backup_dir)
    }

    /// Keep the installed calendar's existing backups. Other calendars,
    /// including development copies, get independent lists and retention.
    pub fn directory_for(db_path: &Path) -> Result<PathBuf> {
        let installed = directories::ProjectDirs::from("com", "KenBoyle", "RustCalendar")
            .map(|dirs| dirs.data_dir().join("calendar.db"));
        let path = db_path
            .canonicalize()
            .unwrap_or_else(|_| db_path.to_owned());
        if installed.is_some_and(|p| p.canonicalize().unwrap_or(p) == path) {
            Self::default_backup_dir()
        } else {
            Ok(super::database::sidecar(&path, ".backups"))
        }
    }

    pub fn create_backup(db_path: &Path, backup_dir: Option<&Path>) -> Result<PathBuf> {
        let dir = match backup_dir {
            Some(dir) => dir.to_owned(),
            None => Self::directory_for(db_path)?,
        };
        snapshot::create(db_path, &dir, "calendar_backup_")
    }

    /// Call only after the app has paused background writers. The original
    /// calendar is kept as a separate, non-rotating safety snapshot.
    pub fn restore_backup(backup_path: &Path, db_path: &Path) -> Result<()> {
        Self::restore_and_reload(backup_path, db_path, || Ok(()))
    }

    /// Keep rollback available until the caller has reloaded the restored state.
    pub(crate) fn restore_and_reload<T>(
        backup_path: &Path,
        db_path: &Path,
        reload: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        snapshot::restore(backup_path, db_path, reload)
    }

    /// List all backups in the specified directory
    ///
    /// # Arguments
    /// * `backup_dir` - Directory to search for backups (uses default if None)
    ///
    /// # Returns
    /// Vector of BackupInfo sorted by creation date (newest first)
    pub fn list_backups(backup_dir: Option<&Path>) -> Result<Vec<BackupInfo>> {
        let backup_dir = if let Some(dir) = backup_dir {
            dir.to_path_buf()
        } else {
            Self::default_backup_dir()?
        };

        if !backup_dir.try_exists()? {
            return Ok(Vec::new());
        }

        let mut backups = Vec::new();

        // Read directory entries
        let entries = fs::read_dir(&backup_dir)
            .with_context(|| format!("Failed to read backup directory: {:?}", backup_dir))?;

        for entry in entries {
            let entry = entry.context("Failed to read directory entry")?;
            let path = entry.path();

            // Only include .db files
            if entry.file_type()?.is_file()
                && path.extension().and_then(|s| s.to_str()) == Some("db")
            {
                if let Ok(info) = BackupInfo::from_path(path) {
                    backups.push(info);
                }
            }
        }

        // Sort by creation date, newest first
        backups.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        Ok(backups)
    }

    /// Rotate only automatic snapshots produced by this version. Manual,
    /// legacy and pre-restore copies stay until explicitly deleted.
    ///
    /// # Arguments
    /// * `backup_dir` - Directory containing backups (uses default if None)
    /// * `keep_count` - Number of recent backups to keep
    pub fn cleanup_old_backups(backup_dir: Option<&Path>, keep_count: usize) -> Result<usize> {
        Self::rotate(backup_dir, keep_count, None)
    }

    fn rotate(
        backup_dir: Option<&Path>,
        keep_count: usize,
        newest: Option<&Path>,
    ) -> Result<usize> {
        let mut backups = Self::list_backups(backup_dir)?;
        backups.retain(|b| snapshot::is_automatic(&b.filename));
        // Preserve the snapshot just made even on a coarse or reset clock.
        if let Some(path) = newest {
            backups.sort_by_key(|b| b.path != path);
        }

        if backups.len() <= keep_count {
            return Ok(0);
        }

        // Remove oldest backups
        let to_remove = backups.split_off(keep_count);
        let mut removed_count = 0;

        for backup in to_remove {
            if let Err(e) = fs::remove_file(&backup.path) {
                log::warn!("Failed to delete old backup {:?}: {}", backup.path, e);
            } else {
                removed_count += 1;
                log::info!("Deleted old backup: {:?}", backup.path);
            }
        }

        Ok(removed_count)
    }

    /// Create a backup on startup and clean up old backups
    ///
    /// # Arguments
    /// * `db_path` - Path to the database file
    /// * `keep_count` - Number of backups to keep (default: 5)
    ///
    /// # Returns
    /// Path to the created backup file, or None if backup creation was skipped
    pub fn auto_backup_on_startup(
        db_path: &Path,
        keep_count: Option<usize>,
    ) -> Result<Option<PathBuf>> {
        let keep_count = keep_count.unwrap_or(5);

        // Only create backup if database exists
        if !db_path.try_exists()? || db_path.metadata()?.len() == 0 {
            log::info!("Skipping auto-backup: database file does not exist yet");
            return Ok(None);
        }

        // Create backup
        let dir = Self::directory_for(db_path)?;
        let backup_path = snapshot::create(db_path, &dir, snapshot::AUTOMATIC)?;

        if let Err(err) = Self::rotate(Some(&dir), keep_count.max(1), Some(&backup_path)) {
            log::warn!("Could not rotate automatic backups: {err:#}");
        }

        Ok(Some(backup_path))
    }

    /// Delete a specific backup file
    pub fn delete_backup(backup_path: &Path) -> Result<()> {
        if !backup_path.exists() {
            anyhow::bail!("Backup file does not exist: {:?}", backup_path);
        }

        fs::remove_file(backup_path)
            .with_context(|| format!("Failed to delete backup: {:?}", backup_path))?;

        log::info!("Deleted backup: {:?}", backup_path);
        Ok(())
    }

    /// Get human-readable size string from bytes
    pub fn format_size(bytes: u64) -> String {
        const KB: u64 = 1024;
        const MB: u64 = KB * 1024;
        const GB: u64 = MB * 1024;

        if bytes >= GB {
            format!("{:.2} GB", bytes as f64 / GB as f64)
        } else if bytes >= MB {
            format!("{:.2} MB", bytes as f64 / MB as f64)
        } else if bytes >= KB {
            format!("{:.2} KB", bytes as f64 / KB as f64)
        } else {
            format!("{} bytes", bytes)
        }
    }
}

#[cfg(test)]
mod tests;
