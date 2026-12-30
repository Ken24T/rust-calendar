//! SQLite owns all writes to the live file, including restoration.
use anyhow::{bail, ensure, Context, Result};
use chrono::Local;
use rusqlite::{backup::Backup, backup::StepResult, Connection, OpenFlags};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::BackupService;
use crate::services::{
    countdown::CountdownService, database::Database, event::EventService, settings::SettingsService,
};

pub(super) const AUTOMATIC: &str = "calendar_auto_";
const STAMP: &str = "%Y-%m-%d_%H%M%S";
const SUFFIX_LEN: usize = 8;

pub(super) fn is_automatic(filename: &str) -> bool {
    let Some((stamp, suffix)) = filename
        .strip_prefix(AUTOMATIC)
        .and_then(|name| name.strip_suffix(".db"))
        .and_then(|name| name.rsplit_once('_'))
    else {
        return false;
    };
    suffix.len() == SUFFIX_LEN
        && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
        && chrono::NaiveDateTime::parse_from_str(stamp, STAMP).is_ok()
}

fn read_only(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Could not open {} for reading", path.display()))?;
    conn.busy_timeout(Duration::from_secs(5))?;
    Ok(conn)
}

fn copy_database(source: &Connection, destination: &mut Connection) -> Result<()> {
    // A single step holds a consistent snapshot, including committed WAL frames.
    // Dropping an unfinished backup rolls back its destination transaction.
    let backup = Backup::new(source, destination)?;
    match backup.step(-1)? {
        StepResult::Done => Ok(()),
        StepResult::Busy | StepResult::Locked => {
            bail!("Calendar is busy. Try again after sync finishes.")
        }
        _ => bail!("SQLite did not finish copying the calendar"),
    }
}

fn check_integrity(conn: &Connection) -> Result<()> {
    ensure!(
        conn.prepare("SELECT 1 FROM sqlite_schema WHERE type = 'table'")?
            .exists([])?,
        "The database has no tables"
    );
    let result: String = conn.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    ensure!(result == "ok", "SQLite integrity check failed: {result}");
    Ok(())
}

pub(super) fn verify_sqlite_file(path: &Path) -> Result<()> {
    check_integrity(&read_only(path)?)
}

pub(super) fn create(db_path: &Path, dir: &Path, prefix: &str) -> Result<PathBuf> {
    let source = read_only(db_path)?;
    crate::services::database::privacy::directory(
        dir,
        dir == crate::services::database::sidecar(db_path, ".backups"),
    )?;
    // Only completed, checked snapshots have a .db name. The random suffix
    // distinguishes simultaneous requests even on low-resolution clocks.
    let pending = tempfile::Builder::new()
        .prefix(".snapshot-")
        .rand_bytes(SUFFIX_LEN)
        .tempfile_in(dir)?;
    let mut destination = Connection::open(pending.path())?;
    copy_database(&source, &mut destination)?;
    let mode: String = destination.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get(0))?;
    ensure!(
        mode.eq_ignore_ascii_case("delete"),
        "Backup is not self-contained"
    );
    super::privacy::scrub(&destination)?;
    drop(destination);
    verify_sqlite_file(pending.path())?;
    pending.as_file().sync_all()?;
    let name = pending.path().file_name().unwrap().to_string_lossy();
    let suffix = name.trim_start_matches(".snapshot-");
    let stamp = Local::now().format(STAMP);
    let path = dir.join(format!("{prefix}{stamp}_{suffix}.db"));
    pending
        .persist_noclobber(&path)
        .context("Could not publish backup")?;
    #[cfg(unix)]
    std::fs::File::open(dir)?
        .sync_all()
        .context("Could not persist the backup directory entry")?;
    log::info!("Verified calendar backup saved to {}", path.display());
    Ok(path)
}

fn validate_calendar(db: &Database) -> Result<()> {
    let conn = db.connection();
    check_integrity(conn)?;
    ensure!(
        !conn.prepare("PRAGMA foreign_key_check")?.exists([])?,
        "Invalid calendar references"
    );
    SettingsService::new(db).get()?;
    EventService::new(conn).list_all()?;
    CountdownService::load_from_database(conn)?;
    Ok(())
}

fn replace(source: &Connection, destination: &Path) -> Result<()> {
    crate::services::database::privacy::database(destination)?;
    let mut conn = Connection::open(destination)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    copy_database(source, &mut conn)
}

pub(super) fn restore<T>(
    backup: &Path,
    target: &Path,
    reload: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let target_path = target.to_str().context("Invalid database path")?;
    let source = read_only(backup)?;
    if target.try_exists()? {
        ensure!(
            backup.canonicalize()? != target.canonicalize()?,
            "Choose a different backup file"
        );
    }
    // Migrate a private copy, never the original backup or the live calendar.
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let work = builder.prefix("calendar-restore-").tempdir()?;
    let path = work.path().join("restore.db");
    replace(&source, &path)?;
    drop(source);
    let stage = Database::new(path.to_str().context("Invalid temporary path")?)?;
    let conn = stage.connection();
    check_integrity(conn)?;
    conn.prepare("SELECT id, title, start_datetime, end_datetime FROM events")
        .context("This is not a Rust Calendar backup")?;
    ensure!(
        conn.prepare("SELECT 1 FROM settings WHERE id = 1")?
            .exists([])?,
        "Backup is missing its calendar settings"
    );
    stage
        .initialize_schema()
        .context("Backup schema is incompatible")?;
    // The snapshot may predate a successful write. Keep the original
    // transaction IDs, but never replay restored edits at startup.
    conn.execute(
        "UPDATE calendar_sources SET enabled=0, sync_capability='read_only'
        WHERE source_type='microsoft_graph' AND sync_capability='read_write'",
        [],
    )?;
    conn.execute(
        "UPDATE event_sync_map SET external_etag_hash=NULL
        WHERE source_id IN (SELECT source_id FROM microsoft_accounts)",
        [],
    )?;
    super::privacy::scrub(conn)?;
    validate_calendar(&stage).context("Backup validation failed")?;

    let mut private_rollback = None;
    let safety = if target.try_exists()? && target.metadata()?.len() != 0 {
        // A published copy deliberately excludes legacy secrets. If the
        // store is locked, preserve the exact original for rollback only.
        let current = read_only(target)?;
        if super::privacy::has_legacy(&current)? {
            let rollback = work.path().join("rollback.db");
            replace(&current, &rollback)?;
            verify_sqlite_file(&rollback)?;
            private_rollback = Some(rollback);
        }
        let dir = BackupService::directory_for(target)?;
        Some(
            create(target, &dir, "calendar_before_restore_")
                .context("Could not preserve the current calendar")?,
        )
    } else {
        None
    };
    replace(conn, target).context("Could not restore the calendar")?;
    let verified = (|| {
        let reopened = Database::new(target_path)?;
        validate_calendar(&reopened)?;
        reload()
    })();
    match verified {
        Ok(state) => Ok(state),
        Err(err) => {
            if let Some(original) = safety {
                read_only(private_rollback.as_ref().unwrap_or(&original))
                    .and_then(|source| replace(&source, target))
                    .context(super::RecoveryFailure(original))?;
            }
            Err(err.context("Restored database failed verification"))
        }
    }
}
