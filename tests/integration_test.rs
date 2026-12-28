// Integration tests for database and settings persistence
use rust_calendar::services::database::Database;
use rust_calendar::services::settings::SettingsService;
use tempfile::tempdir;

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
