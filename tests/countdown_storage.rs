//! Exercise countdown saves against real SQLite transactions and independent writers.
use chrono::Local;
use rust_calendar::services::countdown::{
    CountdownCardGeometry, CountdownCardId, CountdownCardTemplate, CountdownCategory,
    CountdownService, CountdownWindow,
};
use rust_calendar::services::database::Database;

fn calendar() -> Database {
    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    db
}

fn add(cards: &mut CountdownService, title: &str) -> CountdownCardId {
    cards.create_card(
        None,
        title,
        Local::now(),
        None,
        None,
        None,
        None,
        120.0,
        110.0,
    )
}

#[test]
fn migration_rolls_back_every_card_and_retries_without_duplicates() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("countdowns.json");
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::new();
    add(&mut cards, "First");
    add(&mut cards, "Second");
    cards.save_to_disk(&file).unwrap();
    conn.execute_batch(
        "CREATE TEMP TRIGGER fail_second BEFORE INSERT ON countdown_cards
         WHEN NEW.id = 2 BEGIN SELECT RAISE(ABORT, 'write failed'); END;",
    )
    .unwrap();
    let result = CountdownService::migrate_json_to_database(&file, conn);
    let persisted = CountdownService::load_from_database(conn).unwrap();
    assert_eq!(
        (result.is_err(), file.exists(), persisted.cards().len()),
        (true, true, 0)
    );
    assert_eq!(
        conn.query_row("SELECT next_card_id FROM countdown_settings", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    conn.execute_batch("DROP TRIGGER fail_second").unwrap();
    assert!(CountdownService::migrate_json_to_database(&file, conn).unwrap());
    assert_eq!(
        CountdownService::load_from_database(conn)
            .unwrap()
            .cards()
            .len(),
        2
    );
    assert!(!file.exists());
    assert!(file.with_extension("json.migrated").exists());
    assert!(!CountdownService::migrate_json_to_database(&file, conn).unwrap());
}

#[test]
fn category_toolbar_preference_survives_upgrade_and_restart() {
    let db = calendar();
    let conn = db.connection();
    conn.execute_batch("ALTER TABLE countdown_settings DROP COLUMN category_toolbars_hidden")
        .unwrap();
    db.initialize_schema().unwrap();
    let mut service = CountdownService::load_from_database(conn).unwrap();
    assert!(service.category_toolbars_visible());
    service.set_category_toolbars_visible(true);
    assert!(!service.is_dirty());
    service.set_category_toolbars_visible(false);
    assert!(service.is_dirty());
    service.save_to_database(conn).unwrap();
    db.initialize_schema().unwrap();
    let mut reopened = CountdownService::load_from_database(conn).unwrap();
    assert!(!reopened.category_toolbars_visible());
    assert!(!CountdownService::from_snapshot(reopened.snapshot()).category_toolbars_visible());
    reopened.set_category_toolbars_visible(true);
    reopened.save_to_database(conn).unwrap();
    assert!(CountdownService::load_from_database(conn)
        .unwrap()
        .category_toolbars_visible());
}

#[test]
fn cards_only_survives_upgrade_and_restart_per_container() {
    use CountdownWindow::{Category, Individual, Shared};
    let db = calendar();
    let conn = db.connection();
    let mut original = CountdownService::load_from_database(conn).unwrap();
    let first = add(&mut original, "First");
    original.save_to_database(conn).unwrap();
    conn.execute_batch(
        "ALTER TABLE countdown_settings DROP COLUMN container_cards_only;
         ALTER TABLE countdown_categories DROP COLUMN cards_only;
         ALTER TABLE countdown_cards DROP COLUMN cards_only;
         UPDATE countdown_settings SET category_toolbars_hidden = 1;",
    )
    .unwrap();
    db.initialize_schema().unwrap();
    let mut service = CountdownService::load_from_database(conn).unwrap();
    let general = service.categories()[0].id;
    assert!(!service.categories()[0].cards_only);
    assert!(!service.container_cards_only());
    assert!(!service.cards()[0].cards_only);
    service.set_cards_only(Category(general), false);
    service.set_cards_only(Shared, false);
    service.set_cards_only(Individual(first), false);
    assert!(!service.is_dirty());
    service.set_cards_only(Category(general), true);
    assert!(service.is_dirty());
    let second = add(&mut service, "Second");
    service.set_cards_only(Individual(second), true);
    service.add_category(CountdownCategory {
        name: "Trips".into(),
        cards_only: true,
        ..Default::default()
    });
    service.save_to_database(conn).unwrap();

    db.initialize_schema().unwrap();
    let mut reopened = CountdownService::load_from_database(conn).unwrap();
    assert_eq!(reopened.categories().len(), 2);
    assert!(reopened.categories().iter().all(|c| c.cards_only));
    assert!(!reopened.container_cards_only());
    assert!(!reopened.cards()[0].cards_only);
    assert!(reopened.cards()[1].cards_only);
    reopened.set_cards_only(Shared, true);
    assert!(reopened.is_dirty());
    reopened.set_cards_only(Category(general), false);
    reopened.set_cards_only(Individual(second), false);
    reopened.set_cards_only(Individual(first), true);
    reopened.save_to_database(conn).unwrap();
    let loaded = CountdownService::load_from_database(conn).unwrap();
    for result in [&loaded, &CountdownService::from_snapshot(loaded.snapshot())] {
        assert!(!result.category_toolbars_visible());
        assert!(result.container_cards_only());
        for cat in result.categories() {
            assert_eq!(cat.cards_only, cat.id != general);
        }
        for card in result.cards() {
            assert_eq!(card.cards_only, card.id == first);
        }
    }
}

#[test]
fn moving_the_window_does_not_rewrite_unedited_records() {
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::load_from_database(conn).unwrap();
    add(&mut cards, "Untouched");
    cards.save_to_database(conn).unwrap();
    for table in [
        "countdown_card_templates",
        "countdown_categories",
        "countdown_cards",
    ] {
        conn.execute_batch(&format!(
            "CREATE TEMP TRIGGER detect_{table} BEFORE UPDATE ON {table}
             BEGIN SELECT RAISE(ABORT, 'unexpected update on {table}'); END;"
        ))
        .unwrap();
    }
    cards.update_app_window_geometry(CountdownCardGeometry::default());
    cards.save_to_database(conn).unwrap();
    assert_eq!(
        CountdownService::load_from_database(conn)
            .unwrap()
            .cards()
            .len(),
        1
    );
}

#[test]
fn a_new_row_missing_from_the_ui_is_never_treated_as_a_deletion() {
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::load_from_database(conn).unwrap();
    conn.execute(
        "INSERT INTO countdown_cards(id, event_title, start_at)
                  VALUES (9, 'Independent addition', '2030-04-01T12:00:00Z')",
        [],
    )
    .unwrap();
    cards.update_app_window_geometry(CountdownCardGeometry::default());
    cards.save_to_database(conn).unwrap();
    let mut reloaded = CountdownService::load_from_database(conn).unwrap();
    assert_eq!(reloaded.cards().len(), 1);
    assert!(add(&mut reloaded, "New").0 > 9);
}

#[test]
fn multiple_temporary_ids_cannot_chain_into_the_same_record() {
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::load_from_database(conn).unwrap();
    let discarded = cards
        .add_template(CountdownCardTemplate {
            name: "Discard".into(),
            ..Default::default()
        })
        .id;
    let discarded_cat = cards
        .add_category(CountdownCategory {
            name: "Discard".into(),
            ..Default::default()
        })
        .id;
    cards.save_to_database(conn).unwrap();
    assert!(cards.remove_category(discarded_cat));
    assert!(cards.remove_template(discarded));
    cards.save_to_database(conn).unwrap();
    for name in ["Alpha", "Beta"] {
        let template = cards
            .add_template(CountdownCardTemplate {
                name: name.into(),
                ..Default::default()
            })
            .id;
        let category = cards
            .add_category(CountdownCategory {
                name: name.into(),
                template_id: Some(template),
                ..Default::default()
            })
            .id;
        let id = add(&mut cards, name);
        cards.set_card_category(id, category);
    }
    cards.save_to_database(conn).unwrap();
    let reloaded = CountdownService::load_from_database(conn).unwrap();
    for card in reloaded.cards() {
        let category = reloaded
            .categories()
            .iter()
            .find(|c| c.id == card.category_id)
            .unwrap();
        assert_eq!(category.name, card.event_title);
        assert_eq!(
            reloaded
                .template(category.template_id.unwrap())
                .unwrap()
                .name,
            card.event_title
        );
    }
}

#[test]
fn damaged_countdown_in_backup_cannot_replace_live_calendar() {
    use rust_calendar::services::backup::BackupService;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("calendar.db");
    let db = Database::new(path.to_str().unwrap()).unwrap();
    db.initialize_schema().unwrap();
    db.connection()
        .execute_batch("UPDATE settings SET show_ribbon = 0")
        .unwrap();
    let backup = BackupService::create_backup(&path, Some(dir.path())).unwrap();
    rusqlite::Connection::open(&backup)
        .unwrap()
        .execute(
            "INSERT INTO countdown_cards(event_title, start_at) VALUES ('Damaged', 'no date')",
            [],
        )
        .unwrap();
    db.connection()
        .execute_batch("UPDATE settings SET show_ribbon = 1")
        .unwrap();
    assert!(BackupService::restore_backup(&backup, &path).is_err());
    assert!(db
        .connection()
        .query_row("SELECT show_ribbon FROM settings", [], |r| r
            .get::<_, bool>(0))
        .unwrap());
    assert!(CountdownService::load_from_database(db.connection())
        .unwrap()
        .cards()
        .is_empty());
}

#[test]
fn archived_file_is_preserved_and_old_cards_survive_missing_events() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("countdowns.json");
    let archive = file.with_extension("json.migrated");
    std::fs::write(&archive, "original").unwrap();
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::new();
    let id = add(&mut cards, "Previously linked");
    let mut snapshot = cards.snapshot();
    snapshot.cards[0].event_id = Some(911);
    snapshot.cards[0].visuals.use_default_body_bg = true;
    snapshot.categories.clear();
    snapshot.templates.clear();
    snapshot.next_id = 1;
    snapshot.card_order = vec![id, id, CountdownCardId(12)];
    std::fs::write(&file, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    assert!(CountdownService::migrate_json_to_database(&file, conn).unwrap());
    assert_eq!(std::fs::read_to_string(&archive).unwrap(), "original");
    assert!(file.exists());
    assert!(!CountdownService::migrate_json_to_database(&file, conn).unwrap());
    let mut reloaded = CountdownService::load_from_database(conn).unwrap();
    assert_eq!(reloaded.cards().len(), 1);
    assert_eq!(reloaded.cards()[0].event_id, None);
    assert!(reloaded.cards()[0].visuals.use_default_body_bg);
    assert_eq!(reloaded.snapshot().card_order, [id]);
    assert!(add(&mut reloaded, "Next").0 > id.0);
}

#[test]
fn skipped_card_or_settings_writes_do_not_commit_or_clear_dirty_state() {
    for statement in [
        "INSERT ON countdown_cards",
        "UPDATE OF next_card_id ON countdown_settings",
    ] {
        let db = calendar();
        let conn = db.connection();
        let mut cards = CountdownService::load_from_database(conn).unwrap();
        add(&mut cards, "Retry");
        conn.execute_batch(&format!(
            "CREATE TEMP TRIGGER skip BEFORE {statement} BEGIN SELECT RAISE(IGNORE); END;"
        ))
        .unwrap();
        assert!(cards.save_to_database(conn).is_err(), "{statement}");
        assert!(cards.is_dirty());
        assert!(CountdownService::load_from_database(conn)
            .unwrap()
            .cards()
            .is_empty());
        conn.execute_batch("DROP TRIGGER skip").unwrap();
        cards.save_to_database(conn).unwrap();
        assert!(!cards.is_dirty());
        assert_eq!(
            CountdownService::load_from_database(conn)
                .unwrap()
                .cards()
                .len(),
            1
        );
    }
}

#[test]
fn deleting_an_event_cannot_resurrect_its_card_on_the_next_save() {
    let db = calendar();
    let conn = db.connection();
    conn.execute(
        "INSERT INTO events (title, start_datetime, end_datetime, is_all_day)
         VALUES ('Linked', '2030-04-01T12:00:00Z', '2030-04-01T13:00:00Z', 0)",
        [],
    )
    .unwrap();
    let event = conn.last_insert_rowid();
    let mut cards = CountdownService::load_from_database(conn).unwrap();
    cards.create_card(
        Some(event),
        "Linked",
        Local::now(),
        None,
        None,
        None,
        None,
        120.0,
        110.0,
    );
    let other = add(&mut cards, "Keep");
    cards.save_to_database(conn).unwrap();
    conn.execute("DELETE FROM events WHERE id = ?", [event])
        .unwrap();
    cards.update_app_window_geometry(CountdownCardGeometry::default());
    cards.save_to_database(conn).unwrap();
    for view in [cards, CountdownService::load_from_database(conn).unwrap()] {
        assert_eq!(view.cards().len(), 1);
        assert_eq!(view.snapshot().card_order, [other]);
    }
}

#[test]
fn a_customised_seed_is_already_an_existing_calendar() {
    for table in ["countdown_categories", "countdown_card_templates"] {
        let db = calendar();
        let conn = db.connection();
        conn.execute(
            &format!("UPDATE {table} SET name = 'Custom' WHERE id = 1"),
            [],
        )
        .unwrap();
        let mut detached = CountdownService::new();
        add(&mut detached, "Different calendar");
        assert!(detached.save_to_database(conn).is_err(), "{table}");
        assert_eq!(
            conn.query_row(&format!("SELECT name FROM {table} WHERE id = 1"), [], |r| r
                .get::<_, String>(0))
                .unwrap(),
            "Custom"
        );
    }
}

#[test]
fn single_card_writes_leave_unrelated_edits_pending_and_reject_stale_deletes() {
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::load_from_database(conn).unwrap();
    let one = add(&mut cards, "One");
    let two = add(&mut cards, "Two");
    assert!(cards.save_card_to_database(conn, two).unwrap());
    let mut stale = CountdownService::load_from_database(conn).unwrap();
    assert!(cards.is_dirty());
    assert_eq!(stale.snapshot().card_order, [two]);
    assert_eq!(stale.cards().len(), 1);
    assert_eq!(stale.cards()[0].id, two);
    assert!(cards.save_card_to_database(conn, one).unwrap());
    assert!(stale.delete_card_from_database(conn, two).is_err());
    assert_eq!(stale.cards().len(), 1);
    let three = add(&mut cards, "Three");
    assert!(cards.delete_card_from_database(conn, one).unwrap());
    assert_eq!(
        CountdownService::load_from_database(conn)
            .unwrap()
            .snapshot()
            .card_order,
        [two]
    );
    cards.save_to_database(conn).unwrap();
    assert_eq!(
        CountdownService::load_from_database(conn)
            .unwrap()
            .snapshot()
            .card_order,
        [two, three]
    );
}

#[test]
fn an_ignored_delete_preserves_the_card_until_a_successful_retry() {
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::load_from_database(conn).unwrap();
    let id = add(&mut cards, "Keep");
    cards.save_to_database(conn).unwrap();
    conn.execute_batch("CREATE TEMP TRIGGER keep BEFORE DELETE ON countdown_cards BEGIN SELECT RAISE(IGNORE); END;").unwrap();
    assert!(cards.delete_card_from_database(conn, id).is_err());
    assert_eq!(cards.snapshot().card_order, [id]);
    conn.execute_batch("DROP TRIGGER keep").unwrap();
    assert!(cards.delete_card_from_database(conn, id).unwrap());
    assert!(cards.snapshot().card_order.is_empty());
    assert!(CountdownService::load_from_database(conn)
        .unwrap()
        .cards()
        .is_empty());
}

#[test]
fn single_card_save_from_a_new_service_keeps_seeded_categories() {
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::new();
    let id = add(&mut cards, "Initial");
    assert!(cards.save_card_to_database(conn, id).unwrap());
    add(&mut cards, "Next");
    cards.save_to_database(conn).unwrap();
    let loaded = CountdownService::load_from_database(conn).unwrap();
    assert_eq!(loaded.cards().len(), 2);
    assert_eq!(loaded.categories().len(), 1);
}

#[test]
fn legacy_import_rejects_duplicate_ids_without_archiving() {
    let db = calendar();
    let conn = db.connection();
    let mut cards = CountdownService::new();
    let id = add(&mut cards, "Initial");
    add(&mut cards, "Next");
    let mut snapshot = cards.snapshot();
    snapshot.cards[1].id = id;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("countdowns.json");
    std::fs::write(&file, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    assert!(CountdownService::migrate_json_to_database(&file, conn).is_err());
    assert!(file.exists());
    assert!(CountdownService::load_from_database(conn)
        .unwrap()
        .cards()
        .is_empty());
}
