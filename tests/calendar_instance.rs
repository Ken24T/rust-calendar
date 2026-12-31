use rusqlite::Connection;
use rust_calendar::services::{backup::BackupService, database::Database};
use std::path::Path;

#[test]
fn one_owner_per_calendar_allows_workers_and_releases_on_close() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("nested/calendar.db");
    let owner = Database::open_calendar(&path).unwrap().unwrap();
    assert!(Database::open_calendar(&path).unwrap().is_none());
    let other = Database::open_calendar(&path.with_file_name("other.db"))
        .unwrap()
        .unwrap();
    let worker = Database::new(owner.path()).unwrap();
    worker
        .connection()
        .execute("UPDATE settings SET show_ribbon = 0", [])
        .unwrap();
    assert_eq!(ribbon(owner.connection()), 0);
    assert!(!BackupService::directory_for(&path).unwrap().exists());
    drop((worker, owner, other));
    assert!(Database::open_calendar(&path).unwrap().is_some());
}

fn ribbon(conn: &Connection) -> i64 {
    conn.query_row("SELECT show_ribbon FROM settings", [], |row| row.get(0))
        .unwrap()
}

#[cfg(unix)]
#[test]
fn aliases_cannot_open_a_second_copy() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let _owner = Database::open_calendar(&path).unwrap().unwrap();
    let alias = temp.path().join("alias.db");
    std::os::unix::fs::symlink(&path, &alias).unwrap();
    assert!(Database::open_calendar(&alias).unwrap().is_none());
    let link = temp.path().join("hard.db");
    std::fs::hard_link(&path, &link).unwrap();
    assert!(Database::open_calendar(&link).is_err());
}

#[cfg(debug_assertions)]
#[test]
fn duplicate_desktop_process_stops_before_gui_or_backup() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let _owner = Database::open_calendar(&path).unwrap().unwrap();
    let second = std::process::Command::new(env!("CARGO_BIN_EXE_rust-calendar"))
        .current_dir(temp.path())
        .env("XDG_DATA_HOME", temp.path())
        .env("RUST_LOG", "info")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(String::from_utf8_lossy(&second.stderr).contains("already open"));
    assert!(!BackupService::directory_for(&path).unwrap().exists());
}

#[test]
fn startup_backs_up_before_migrations_and_aborts_if_backup_fails() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    {
        let db = Database::open_calendar(&path).unwrap().unwrap();
        db.connection()
            .execute_batch("ALTER TABLE settings DROP COLUMN show_countdown_cards;")
            .unwrap();
    }
    let dir = BackupService::directory_for(&path).unwrap();
    std::fs::write(&dir, "block backup directory").unwrap();
    assert!(Database::open_calendar(&path).is_err());
    assert!(!has_column(&path));
    std::fs::remove_file(&dir).unwrap();
    let _owner = Database::open_calendar(&path).unwrap().unwrap();
    assert!(has_column(&path));
    let backups = BackupService::list_backups(Some(&dir)).unwrap();
    assert_eq!(backups.len(), 1);
    assert!(!has_column(&backups[0].path));
    BackupService::restore_backup(&backups[0].path, &path).unwrap();
    assert!(has_column(&path));
    assert!(!has_column(&backups[0].path));
}

fn has_column(path: &Path) -> bool {
    let conn = Connection::open(path).unwrap();
    conn.query_row(
        "SELECT COUNT(*) FROM pragma_table_info('settings') WHERE name='show_countdown_cards'",
        [],
        |row| row.get::<_, bool>(0),
    )
    .unwrap()
}

#[test]
fn stale_geometry_save_cannot_erase_new_cards() {
    use rust_calendar::services::countdown::{CountdownCardGeometry, CountdownService};

    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let owner = Database::open_calendar(&path).unwrap().unwrap();
    let other = Database::new(owner.path()).unwrap();
    let mut live = CountdownService::load_from_database(owner.connection()).unwrap();
    let mut stale = CountdownService::load_from_database(other.connection()).unwrap();
    live.create_card(
        None,
        "Keep me",
        chrono::Local::now(),
        None,
        None,
        None,
        None,
        120.0,
        110.0,
    );
    live.save_to_database(owner.connection()).unwrap();
    stale.update_app_window_geometry(CountdownCardGeometry::default());
    assert!(stale.save_to_database(other.connection()).is_err());
    let saved = CountdownService::load_from_database(owner.connection()).unwrap();
    assert_eq!(saved.cards().len(), 1);
    assert_eq!(saved.cards()[0].effective_title(), "Keep me");
    assert!(saved.app_window_geometry().is_none());
}

#[test]
fn failed_save_rolls_back_card_deletion_and_can_be_retried() {
    use rust_calendar::services::countdown::CountdownService;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = Database::open_calendar(&path).unwrap().unwrap();
    let conn = db.connection();
    let mut live = CountdownService::load_from_database(conn).unwrap();
    let first = live.create_card(
        None,
        "First",
        chrono::Local::now(),
        None,
        None,
        None,
        None,
        120.0,
        110.0,
    );
    live.save_to_database(conn).unwrap();
    live.remove_card(first);
    live.create_card(
        None,
        "Second",
        chrono::Local::now(),
        None,
        None,
        None,
        None,
        120.0,
        110.0,
    );
    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_insert BEFORE INSERT ON countdown_cards
        BEGIN SELECT RAISE(ABORT, 'simulate write failure'); END;",
    )
    .unwrap();
    assert!(live.save_to_database(conn).is_err());
    assert!(live.is_dirty());
    let saved = CountdownService::load_from_database(conn).unwrap();
    assert_eq!(saved.cards()[0].effective_title(), "First");
    conn.execute_batch("DROP TRIGGER fail_insert").unwrap();
    live.save_to_database(conn).unwrap();
    let retried = CountdownService::load_from_database(conn).unwrap();
    assert_eq!(retried.cards().len(), 1);
    assert_eq!(retried.cards()[0].effective_title(), "Second");
}

#[test]
fn a_failed_schema_upgrade_is_atomic() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let db = Database::open_calendar(&path).unwrap().unwrap();
    db.connection()
        .execute_batch(
            "ALTER TABLE settings DROP COLUMN show_countdown_cards;
        ALTER TABLE events RENAME COLUMN start_datetime TO old_start;",
        )
        .unwrap();
    drop(db);
    assert!(Database::open_calendar(&path).is_err());
    assert!(!has_column(&path));
    let dir = BackupService::directory_for(&path).unwrap();
    assert_eq!(BackupService::list_backups(Some(&dir)).unwrap().len(), 1);
}
