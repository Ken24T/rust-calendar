use super::*;
use crate::services::database::Database;
use rusqlite::Connection;
use std::fs::File;
use std::io::Write;

fn create_test_database(path: &Path) -> Result<()> {
    let conn = rusqlite::Connection::open(path)?;
    conn.execute("CREATE TABLE test (id INTEGER PRIMARY KEY)", [])?;
    Ok(())
}

#[test]
fn test_create_backup() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("test.db");
    let backup_dir = temp_dir.path().join("backups");

    // Create test database
    create_test_database(&db_path).unwrap();

    // Create backup
    let backup_path = BackupService::create_backup(&db_path, Some(&backup_dir)).unwrap();

    // Verify backup exists
    assert!(backup_path.exists());
    assert!(backup_path.starts_with(&backup_dir));
    assert_eq!(backup_path.extension().unwrap(), "db");
}

#[test]
fn test_create_backup_nonexistent_db() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("nonexistent.db");
    let backup_dir = temp_dir.path().join("backups");

    // Should fail with nonexistent database
    let result = BackupService::create_backup(&db_path, Some(&backup_dir));
    assert!(result.is_err());
}

#[test]
fn test_restore_backup() {
    let temp_dir = tempfile::tempdir().unwrap();
    let original_db = temp_dir.path().join("original.db");
    let backup_dir = temp_dir.path().join("backups");
    let restored_db = temp_dir.path().join("restored.db");

    // Create and populate original database
    {
        let cal = crate::services::database::Database::new(original_db.to_str().unwrap()).unwrap();
        cal.initialize_schema().unwrap();
        let conn = cal.connection();
        conn.execute("CREATE TABLE test (id INTEGER PRIMARY KEY, value TEXT)", [])
            .unwrap();
        conn.execute("INSERT INTO test (value) VALUES (?)", ["test_value"])
            .unwrap();
    }

    // Create backup
    let backup_path = BackupService::create_backup(&original_db, Some(&backup_dir)).unwrap();

    // Restore to new location
    BackupService::restore_backup(&backup_path, &restored_db).unwrap();

    // Verify restored database
    assert!(restored_db.exists());

    let conn = rusqlite::Connection::open(&restored_db).unwrap();
    let value: String = conn
        .query_row("SELECT value FROM test", [], |row| row.get(0))
        .unwrap();
    assert_eq!(value, "test_value");
}

#[test]
fn test_list_backups() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("test.db");
    let backup_dir = temp_dir.path().join("backups");

    create_test_database(&db_path).unwrap();

    // Create multiple backups in rapid succession
    BackupService::create_backup(&db_path, Some(&backup_dir)).unwrap();
    BackupService::create_backup(&db_path, Some(&backup_dir)).unwrap();
    BackupService::create_backup(&db_path, Some(&backup_dir)).unwrap();

    // List backups
    let backups = BackupService::list_backups(Some(&backup_dir)).unwrap();
    assert_eq!(backups.len(), 3);

    // Verify sorted by date (newest first)
    for i in 0..backups.len() - 1 {
        assert!(backups[i].created_at >= backups[i + 1].created_at);
    }
}

#[test]
fn test_cleanup_old_backups() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("test.db");
    let backup_dir = temp_dir.path().join("backups");

    create_test_database(&db_path).unwrap();

    // Create 5 backups in rapid succession
    for _ in 0..5 {
        snapshot::create(&db_path, &backup_dir, snapshot::AUTOMATIC).unwrap();
    }

    // Clean up, keeping only 2
    let removed = BackupService::cleanup_old_backups(Some(&backup_dir), 2).unwrap();
    assert_eq!(removed, 3);

    // Verify only 2 remain
    let backups = BackupService::list_backups(Some(&backup_dir)).unwrap();
    assert_eq!(backups.len(), 2);
}

#[test]
fn test_verify_sqlite_file() {
    let temp_dir = tempfile::tempdir().unwrap();

    // Valid SQLite file
    let valid_db = temp_dir.path().join("valid.db");
    create_test_database(&valid_db).unwrap();
    assert!(snapshot::verify_sqlite_file(&valid_db).is_ok());

    // Invalid file (not SQLite)
    let invalid_file = temp_dir.path().join("invalid.txt");
    let mut file = File::create(&invalid_file).unwrap();
    file.write_all(b"This is not a SQLite file").unwrap();
    assert!(snapshot::verify_sqlite_file(&invalid_file).is_err());
}

#[test]
fn test_format_size() {
    assert_eq!(BackupService::format_size(500), "500 bytes");
    assert_eq!(BackupService::format_size(1024), "1.00 KB");
    assert_eq!(BackupService::format_size(1024 * 1024), "1.00 MB");
    assert_eq!(BackupService::format_size(1024 * 1024 * 1024), "1.00 GB");
    assert_eq!(BackupService::format_size(1536), "1.50 KB");
}

#[test]
fn test_delete_backup() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("test.db");
    let backup_dir = temp_dir.path().join("backups");

    create_test_database(&db_path).unwrap();

    // Create backup
    let backup_path = BackupService::create_backup(&db_path, Some(&backup_dir)).unwrap();
    assert!(backup_path.exists());

    // Delete backup
    BackupService::delete_backup(&backup_path).unwrap();
    assert!(!backup_path.exists());
}

#[test]
fn test_auto_backup_on_startup() {
    let temp_dir = tempfile::tempdir().unwrap();
    let db_path = temp_dir.path().join("test.db");

    create_test_database(&db_path).unwrap();

    let dir = BackupService::directory_for(&db_path).unwrap();
    let manual = BackupService::create_backup(&db_path, None).unwrap();
    let legacy = dir.join("calendar_backup_2025-11-02_100000.db");
    let unrelated = dir.join("calendar_auto_old_archive.db");
    for path in [&legacy, &unrelated] {
        create_test_database(path).unwrap();
    }
    for _ in 0..7 {
        BackupService::auto_backup_on_startup(&db_path, None).unwrap();
    }
    assert_eq!(BackupService::list_backups(Some(&dir)).unwrap().len(), 8);
    assert!(manual.exists() && legacy.exists() && unrelated.exists());
    let second = temp_dir.path().join("another.db");
    create_test_database(&second).unwrap();
    let other_backup = BackupService::create_backup(&second, None).unwrap();
    assert_ne!(other_backup.parent(), Some(dir.as_path()));
}

fn calendar(path: &Path) -> Database {
    let db = Database::new(path.to_str().unwrap()).unwrap();
    db.initialize_schema().unwrap();
    db.connection()
        .execute_batch(
            "PRAGMA wal_autocheckpoint=0;
        UPDATE settings SET show_ribbon=0; PRAGMA wal_checkpoint(TRUNCATE);",
        )
        .unwrap();
    db
}

fn ribbon(conn: &Connection) -> i64 {
    conn.query_row("SELECT show_ribbon FROM settings", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn snapshot_includes_committed_wal_and_restore_survives_reopen() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = calendar(&path);
    let conn = db.connection();
    conn.execute_batch("UPDATE settings SET show_ribbon=1;")
        .unwrap();
    assert!(
        temp.path()
            .join("calendar.db-wal")
            .metadata()
            .unwrap()
            .len()
            > 0
    );
    let backup = BackupService::create_backup(&path, None).unwrap();
    assert_eq!(ribbon(&Connection::open(&backup).unwrap()), 1);
    assert!(!backup.with_extension("db-wal").exists());
    conn.execute_batch("UPDATE settings SET show_ribbon=0;")
        .unwrap();
    BackupService::restore_backup(&backup, &path).unwrap();
    assert_eq!(ribbon(conn), 1);
    drop(db);
    assert_eq!(ribbon(&Connection::open(&path).unwrap()), 1);
    let dir = backup.parent().unwrap();
    let files = BackupService::list_backups(Some(dir)).unwrap();
    let safety = files
        .iter()
        .find(|b| b.filename.starts_with("calendar_before_restore_"))
        .unwrap();
    assert_eq!(ribbon(&Connection::open(&safety.path).unwrap()), 0);
    BackupService::cleanup_old_backups(Some(dir), 0).unwrap();
    assert!(safety.path.exists() && backup.exists());
}

#[test]
fn snapshot_excludes_uncommitted_changes_from_a_writer() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = calendar(&path);
    let worker = Database::new(db.path()).unwrap();
    worker
        .connection()
        .execute_batch("BEGIN IMMEDIATE; UPDATE settings SET show_ribbon=1;")
        .unwrap();
    let backup = BackupService::create_backup(&path, None).unwrap();
    worker.connection().execute_batch("COMMIT;").unwrap();
    assert_eq!(ribbon(&Connection::open(&backup).unwrap()), 0);
    assert_eq!(ribbon(db.connection()), 1);
}

#[test]
fn invalid_restore_never_changes_the_live_calendar() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = calendar(&path);
    db.connection()
        .execute_batch("UPDATE settings SET show_ribbon=1;")
        .unwrap();
    let bad = temp.path().join("bad.db");
    for data in [
        &b""[..],
        &b"not SQLite"[..],
        &b"SQLite format 3\0truncated"[..],
    ] {
        fs::write(&bad, data).unwrap();
        assert!(BackupService::restore_backup(&bad, &path).is_err());
        assert!(BackupService::create_backup(&bad, None).is_err());
    }
    fs::remove_file(&bad).unwrap();
    create_test_database(&bad).unwrap();
    assert!(BackupService::restore_backup(&bad, &path).is_err());
    assert!(BackupService::restore_backup(&path, &path).is_err());
    let broken = temp.path().join("broken.db");
    calendar(&broken)
        .connection()
        .execute("DELETE FROM settings", [])
        .unwrap();
    assert!(BackupService::restore_backup(&broken, &path).is_err());
    assert_eq!(ribbon(db.connection()), 1);
    assert!(!BackupService::directory_for(&path).unwrap().exists());
}

#[test]
fn safety_copy_is_required_and_failed_reload_rolls_back() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = calendar(&path);
    let backup = BackupService::create_backup(&path, Some(temp.path())).unwrap();
    db.connection()
        .execute_batch("UPDATE settings SET show_ribbon=1;")
        .unwrap();
    let dir = BackupService::directory_for(&path).unwrap();
    fs::write(&dir, "directory unavailable").unwrap();
    assert!(BackupService::restore_backup(&backup, &path).is_err());
    assert_eq!(ribbon(db.connection()), 1);
    fs::remove_file(&dir).unwrap();
    let failed: Result<()> = BackupService::restore_and_reload(&backup, &path, || {
        assert_eq!(ribbon(db.connection()), 0);
        anyhow::bail!("simulated reload error")
    });
    assert!(format!("{:#}", failed.unwrap_err()).contains("simulated reload error"));
    assert_eq!(ribbon(db.connection()), 1);
    drop(db);
    assert_eq!(ribbon(&Connection::open(&path).unwrap()), 1);
    assert_eq!(BackupService::list_backups(Some(&dir)).unwrap().len(), 1);
}

#[test]
fn restore_preserves_real_events_and_card_preferences_across_startup() {
    use crate::services::{countdown::CountdownService, event::EventService};
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = calendar(&path);
    let conn = db.connection();
    conn.execute_batch(
        "INSERT INTO events(title, start_datetime, end_datetime, created_at, updated_at)
         VALUES ('On call', '2026-04-10T11:00:00Z', '2026-04-10T12:00:00Z',
             '2026-04-08T00:00:00Z', '2026-04-08T00:00:00Z');
         INSERT INTO countdown_cards(event_id, event_title, start_at, use_default_title_bg)
         VALUES (1, 'On call', '2026-04-10T11:00:00Z', 1);
         UPDATE countdown_categories SET use_global_defaults=0, template_id=NULL WHERE id=1;",
    )
    .unwrap();
    let backup = BackupService::create_backup(&path, None).unwrap();
    conn.execute_batch("DELETE FROM events;").unwrap();
    assert!(EventService::new(conn).list_all().unwrap().is_empty());
    BackupService::restore_backup(&backup, &path).unwrap();
    drop(db);
    let reopened = Database::open_calendar(&path).unwrap().unwrap();
    let events = EventService::new(reopened.connection()).list_all().unwrap();
    assert_eq!(events[0].title, "On call");
    let cards = CountdownService::load_from_database(reopened.connection()).unwrap();
    assert!(cards.cards()[0].visuals.use_default_title_bg);
    let template: Option<i64> = reopened
        .connection()
        .query_row(
            "SELECT template_id FROM countdown_categories WHERE id=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(template, None);
}

#[test]
fn restore_rejects_a_damaged_calendar_even_when_sqlite_integrity_passes() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = calendar(&path);
    let backup = BackupService::create_backup(&path, None).unwrap();
    db.connection()
        .execute("UPDATE settings SET show_ribbon=1", [])
        .unwrap();
    let broken = Connection::open(&backup).unwrap();
    broken
        .execute_batch(
            "PRAGMA foreign_keys=OFF;
        INSERT INTO countdown_cards(event_id, event_title, start_at)
        VALUES (999, 'No such event', '2026-04-10T11:00:00Z');",
        )
        .unwrap();
    assert!(snapshot::verify_sqlite_file(&backup).is_ok());
    assert!(BackupService::restore_backup(&backup, &path).is_err());
    broken
        .execute_batch(
            "DELETE FROM countdown_cards;
        INSERT INTO events(title, start_datetime, end_datetime)
        VALUES ('Invalid', 'invalid', 'invalid');",
        )
        .unwrap();
    assert!(BackupService::restore_backup(&backup, &path).is_err());
    assert_eq!(ribbon(db.connection()), 1);
    assert_eq!(
        BackupService::list_backups(backup.parent()).unwrap().len(),
        1
    );
}

#[test]
fn a_second_failure_during_rollback_is_distinct_from_a_rejected_backup() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = calendar(&path);
    let backup = BackupService::create_backup(&path, Some(temp.path())).unwrap();
    db.connection()
        .execute("UPDATE settings SET show_ribbon=1", [])
        .unwrap();
    let dir = BackupService::directory_for(&path).unwrap();
    let offline = temp.path().join("unavailable");
    let result: Result<()> = BackupService::restore_and_reload(&backup, &path, || {
        // Simulate losing access to the directory during verification.
        fs::rename(&dir, &offline).unwrap();
        anyhow::bail!("could not reload")
    });
    assert!(result.unwrap_err().is::<RecoveryFailure>());
    fs::rename(&offline, &dir).unwrap();
    let safety = BackupService::list_backups(Some(&dir)).unwrap();
    assert_eq!(ribbon(&Connection::open(&safety[0].path).unwrap()), 1);
}
