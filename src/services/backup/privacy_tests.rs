use super::BackupService;
use crate::services::{
    calendar_sync::{links::MISSING_FEED, CalendarSourceService},
    credentials::LOCKED,
    database::Database,
    google_account::GoogleAccountService,
};
use rusqlite::Connection;
use std::{fs, path::Path};

fn legacy(path: &Path) {
    let db = Database::new(path.to_str().unwrap()).unwrap();
    db.initialize_schema().unwrap();
    db.connection().execute_batch(
        "INSERT INTO google_account(id,oauth_client_id,account_email,access_token,refresh_token,expires_at,last_error)
           VALUES(1,'mock.apps.googleusercontent.com','synthetic@example.com','test-access-998','test-refresh-998','2100-01-01T00:00:00Z','test-provider-error-998');
         INSERT INTO calendar_sources(name,ics_url) VALUES('Example','https://calendar.google.com/calendar/ical/user/private-test-998/basic.ics');").unwrap();
}

fn no_plaintext(path: &Path) {
    let bytes = fs::read(path).unwrap();
    for secret in [
        "test-access-998",
        "test-refresh-998",
        "private-test-998",
        "test-provider-error-998",
    ] {
        assert!(!bytes
            .windows(secret.len())
            .any(|chunk| chunk == secret.as_bytes()));
    }
    assert_eq!(
        Connection::open(path)
            .unwrap()
            .query_row("pragma integrity_check", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "ok"
    );
}

#[test]
fn first_snapshot_does_not_publish_legacy_secrets_or_change_the_original() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    legacy(&path);
    let initial = fs::read(&path).unwrap();
    let backup = BackupService::auto_backup_on_startup(&path, None)
        .unwrap()
        .unwrap();
    no_plaintext(&backup);
    assert!(fs::read(&path).unwrap() == initial);
    let reopened = Database::open_calendar(&path).unwrap().unwrap();
    let service = GoogleAccountService::new(reopened.connection()).unwrap();
    assert!(service.valid_access_token().unwrap() == "test-access-998");
    let sources = CalendarSourceService::new(reopened.connection());
    assert!(sources
        .get_by_id(1)
        .unwrap()
        .unwrap()
        .ics_url
        .starts_with("feed:"));
    let protected = BackupService::create_backup(&path, None).unwrap();
    no_plaintext(&protected);
    drop(reopened);
    no_plaintext(&path);
    let copy = temp.path().join("other.db");
    BackupService::restore_backup(&protected, &copy).unwrap();
    let other = Database::new(copy.to_str().unwrap()).unwrap();
    assert!(GoogleAccountService::new(other.connection())
        .unwrap()
        .valid_access_token()
        .is_err());
}

#[test]
fn restoring_an_old_backup_does_not_reintroduce_its_tokens() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    let old = temp.path().join("old.db");
    legacy(&old);
    BackupService::restore_backup(&old, &path).unwrap();
    no_plaintext(&path);
    let conn = Connection::open(&path).unwrap();
    assert_eq!(
        CalendarSourceService::new(&conn)
            .get_by_id(1)
            .unwrap()
            .unwrap()
            .ics_url,
        MISSING_FEED
    );
    assert!(!GoogleAccountService::status(&conn).unwrap().is_connected());
}

#[test]
fn locked_store_allows_local_use_and_failed_reload_preserves_unmigrated_credentials() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("calendar.db");
    legacy(&path);
    LOCKED.set(true);
    let owner = Database::open_calendar(&path).unwrap().unwrap();
    let conn = owner.connection();
    assert!(GoogleAccountService::status(conn).unwrap().legacy_pending);
    let backup = BackupService::create_backup(&path, None).unwrap();
    no_plaintext(&backup);
    let result: anyhow::Result<()> = BackupService::restore_and_reload(&backup, &path, || {
        anyhow::bail!("simulated failed reload")
    });
    assert!(result.is_err());
    assert!(GoogleAccountService::status(conn).unwrap().legacy_pending);
    drop(owner);
    LOCKED.set(false);
    let db = Database::open_calendar(&path).unwrap().unwrap();
    assert!(
        GoogleAccountService::new(db.connection())
            .unwrap()
            .valid_access_token()
            .unwrap()
            == "test-access-998"
    );
}

#[cfg(unix)]
#[test]
fn private_files_and_managed_directories_leave_custom_directories_unchanged() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("managed/calendar.db");
    let db = Database::open_calendar(&path).unwrap().unwrap();
    let backup = BackupService::create_backup(&path, None).unwrap();
    let custom = temp.path().join("custom");
    fs::create_dir(&custom).unwrap();
    fs::set_permissions(&custom, fs::Permissions::from_mode(0o755)).unwrap();
    let export = BackupService::create_backup(&path, Some(&custom)).unwrap();
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    for file in [
        &path,
        &path.with_extension("db-wal"),
        &path.with_extension("db-shm"),
        &backup,
        &export,
    ] {
        assert_eq!(mode(file), 0o600);
    }
    assert_eq!(mode(backup.parent().unwrap()), 0o700);
    assert_eq!(mode(&custom), 0o755);
    drop(db);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let _reopen = Database::open_calendar(&path).unwrap().unwrap();
    assert_eq!(mode(&path), 0o600);
}
