// Integration tests for database and settings persistence
use rust_calendar::services::database::Database;
use rust_calendar::services::settings::SettingsService;
use tempfile::tempdir;

#[test]
fn minimization_and_maximization_survive_reopening_with_independent_normal_bounds() {
    use rust_calendar::services::countdown::{CountdownCardGeometry, CountdownService};
    let directory = tempdir().unwrap();
    let path = directory.path().join("calendar.db");
    let bounds = CountdownCardGeometry {
        x: -1200.0,
        y: 40.0,
        width: 950.0,
        height: 700.0,
    };
    {
        let db = Database::open_calendar(&path).unwrap().unwrap();
        db.connection()
            .execute_batch(
                "ALTER TABLE countdown_settings DROP COLUMN app_window_minimized;
             ALTER TABLE countdown_settings DROP COLUMN app_window_maximized;
             UPDATE countdown_settings SET app_window_x=-1200,app_window_y=40,
             app_window_width=950,app_window_height=700;
             UPDATE settings SET ui_scale_percent=150;",
            )
            .unwrap();
    }
    let mut saved = (false, false);
    for next in [
        (true, false),
        (true, true),
        (true, false),
        (false, true),
        (false, false),
        (false, false),
    ] {
        let db = Database::open_calendar(&path).unwrap().unwrap();
        let mut layout = CountdownService::load_from_database(db.connection()).unwrap();
        assert_eq!(layout.app_window_geometry(), Some(bounds));
        assert_eq!(
            (layout.app_window_maximized(), layout.app_window_minimized()),
            saved
        );
        assert_eq!(
            SettingsService::new(&db).get().unwrap().ui_scale_percent,
            150
        );
        layout.set_app_window_maximized(next.0);
        layout.set_app_window_minimized(next.1);
        assert_eq!(layout.is_dirty(), saved != next);
        if layout.is_dirty() {
            layout.save_to_database(db.connection()).unwrap();
        }
        saved = next;
    }
}

#[test]
fn interface_scale_migrates_and_survives_a_restart() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("calendar.db");
    {
        let db = Database::open_calendar(&path).unwrap().unwrap();
        db.connection()
            .execute_batch(
                "ALTER TABLE settings DROP COLUMN ui_scale_percent;
                 ALTER TABLE settings DROP COLUMN countdown_scale_percent;
                 UPDATE settings SET prefer_xwayland=1, minimize_to_tray=1 WHERE id=1;",
            )
            .unwrap();
        db.initialize_schema().unwrap();
        let service = SettingsService::new(&db);
        let mut settings = service.get().unwrap();
        assert_eq!(settings.ui_scale_percent, 100);
        assert_eq!(settings.countdown_scale_percent, 100);
        for invalid in [0, 75, 101, 155, u16::MAX] {
            settings.ui_scale_percent = invalid;
            assert!(service.update(&settings).is_err());
            settings.ui_scale_percent = 150;
            settings.countdown_scale_percent = invalid;
            assert!(service.update(&settings).is_err());
        }
        settings.countdown_scale_percent = 85;
        for valid in [80, 150, 125] {
            settings.ui_scale_percent = valid;
            service.update(&settings).unwrap();
            assert_eq!(service.get().unwrap(), settings);
        }
    }
    let db = Database::open_calendar(&path).unwrap().unwrap();
    let service = SettingsService::new(&db);
    let settings = service.get().unwrap();
    assert_eq!(settings.ui_scale_percent, 125);
    assert_eq!(settings.countdown_scale_percent, 85);
    assert!(settings.prefer_xwayland && settings.minimize_to_tray);
    db.connection()
        .execute("UPDATE settings SET ui_scale_percent=-1", [])
        .unwrap();
    assert_eq!(service.get().unwrap().ui_scale_percent, 100);
    assert_eq!(service.get().unwrap().countdown_scale_percent, 85);
    db.connection()
        .execute(
            "UPDATE settings SET ui_scale_percent=150, countdown_scale_percent=121",
            [],
        )
        .unwrap();
    let repaired = service.get().unwrap();
    assert_eq!(
        (repaired.ui_scale_percent, repaired.countdown_scale_percent),
        (150, 100)
    );
}

#[test]
fn xwayland_is_opt_in_after_migration_and_persists_on_restart() {
    let directory = tempdir().unwrap();
    let path = directory.path().join("calendar.db");
    {
        let db = Database::new(path.to_str().unwrap()).unwrap();
        db.initialize_schema().unwrap();
        // Recreate the previous schema with a non-default tray preference.
        db.connection()
            .execute_batch(
                "ALTER TABLE settings DROP COLUMN prefer_xwayland;
                 UPDATE settings SET minimize_to_tray=1 WHERE id=1;",
            )
            .unwrap();
        db.initialize_schema().unwrap();
        let service = SettingsService::new(&db);
        let mut settings = service.get().unwrap();
        assert!(settings.minimize_to_tray);
        assert!(!settings.prefer_xwayland);
        settings.prefer_xwayland = true;
        service.update(&settings).unwrap();
    }
    let db = Database::new(path.to_str().unwrap()).unwrap();
    db.initialize_schema().unwrap();
    let settings = SettingsService::new(&db).get().unwrap();
    assert!(settings.minimize_to_tray && settings.prefer_xwayland);
}

#[test]
fn test_settings_persistence() {
    let directory = tempdir().expect("Failed to create test directory");
    let test_db_path = directory.path().join("calendar.db");

    // Initialize database
    let db = Database::new(test_db_path.to_str().unwrap()).expect("Failed to create database");
    db.initialize_schema().expect("Failed to initialize schema");

    let settings_service = SettingsService::new(&db);

    // Get default settings
    let mut settings = settings_service.get().expect("Failed to get settings");
    assert_eq!(settings.theme, "light");
    assert!(!settings.show_my_day);
    assert!(!settings.show_ribbon);
    assert_eq!(settings.current_view, "Month");

    // Update settings to simulate UI changes
    settings.theme = "dark".to_string();
    settings.show_my_day = true;
    settings.show_ribbon = true;
    settings.current_view = "Week".to_string();

    settings_service
        .update(&settings)
        .expect("Failed to update settings");

    // Verify persistence by reading again
    let loaded_settings = settings_service.get().expect("Failed to load settings");
    assert_eq!(loaded_settings.theme, "dark");
    assert!(loaded_settings.show_my_day);
    assert!(loaded_settings.show_ribbon);
    assert_eq!(loaded_settings.current_view, "Week");
}

#[test]
fn test_app_lifecycle_simulation() {
    let directory = tempdir().expect("Failed to create test directory");
    let test_db_path = directory.path().join("calendar.db");

    // Simulate first app launch
    {
        let db = Database::new(test_db_path.to_str().unwrap()).expect("Failed to create database");
        db.initialize_schema().expect("Failed to initialize schema");

        let settings_service = SettingsService::new(&db);
        let mut settings = settings_service.get().expect("Failed to get settings");

        // User changes theme to dark
        settings.theme = "dark".to_string();
        settings_service
            .update(&settings)
            .expect("Failed to save theme");
    } // Database connection closed

    // Simulate second app launch - settings should persist
    {
        let db = Database::new(test_db_path.to_str().unwrap()).expect("Failed to open database");
        let settings_service = SettingsService::new(&db);
        let settings = settings_service.get().expect("Failed to load settings");

        // Verify theme persisted across app restarts
        assert_eq!(
            settings.theme, "dark",
            "Theme should persist across app restarts"
        );
    }
}

#[test]
fn test_view_type_persistence() {
    let directory = tempdir().expect("Failed to create test directory");
    let test_db_path = directory.path().join("calendar.db");

    let db = Database::new(test_db_path.to_str().unwrap()).expect("Failed to create database");
    db.initialize_schema().expect("Failed to initialize schema");

    let settings_service = SettingsService::new(&db);

    // Test each view type
    let view_types = vec!["Day", "WorkWeek", "Week", "Month", "Quarter"];

    for view_type in view_types {
        let mut settings = settings_service.get().expect("Failed to get settings");
        settings.current_view = view_type.to_string();
        settings_service
            .update(&settings)
            .expect("Failed to update view");

        let loaded = settings_service.get().expect("Failed to load settings");
        assert_eq!(
            loaded.current_view, view_type,
            "View type '{}' should persist",
            view_type
        );
    }
}
