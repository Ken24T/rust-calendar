use super::*;
use crate::ui_egui::commands::CreateEventCommand;

#[test]
fn renaming_a_series_preserves_omitted_dates_and_the_original_rule() {
    let editor = Editor::new(vec2(1200., 900.));
    let mut series = editor.event.clone();
    series.recurrence_rule = Some("FREQ=MONTHLY;BYMONTHDAY=14;COUNT=6".into());
    series.recurrence_exceptions = Some(vec![series.start + Duration::days(31)]);
    let events = editor.app.context.event_service();
    events.update_local(&series).unwrap();
    let mut state = EventDialogState::from_event(&series, &editor.app.settings);
    state.title = "New name".into();
    state.save(editor.app.context.database()).unwrap();
    let saved = events.get(series.id.unwrap()).unwrap().unwrap();
    assert_eq!(saved.recurrence_exceptions, series.recurrence_exceptions);
    assert_eq!(saved.recurrence_rule, series.recurrence_rule);
}

#[test]
fn save_and_undo_do_not_overwrite_a_newer_change() {
    let mut editor = Editor::new(vec2(1200., 900.));
    let mut state = EventDialogState::from_event(&editor.event, &editor.app.settings);
    state.title = "Draft".into();
    let mut newer = editor.event.clone();
    newer.title = "Arrived from sync".into();
    editor.app.context.event_service().update(&newer).unwrap();
    assert!(state.save(editor.app.context.database()).is_err());
    editor
        .app
        .undo_manager
        .push(Box::new(CreateEventCommand::new(editor.event.clone())));
    editor.app.perform_undo();
    assert!(editor.app.undo_manager.can_undo());
    let event = editor
        .app
        .context
        .event_service()
        .get(newer.id.unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(event.title, newer.title);
}

#[test]
fn undoing_a_delete_restores_identity_countdown_and_prior_history() {
    let mut editor = Editor::new(vec2(1200., 1000.));
    let db = editor.app.context.database();
    let id = editor.event.id.unwrap();
    let cards = editor.app.context.countdown_service_mut();
    let card_id = cards.create_card(
        Some(id),
        "Original",
        editor.event.end,
        Some(editor.event.start),
        Some(editor.event.end),
        None,
        Some("Notes".into()),
        200.,
        180.,
    );
    cards.save_to_database(db.connection()).unwrap();
    editor.edit();
    editor.frame(vec![]);
    editor.app.event_dialog_state.as_mut().unwrap().title = "After edit".into();
    editor.click("Save");
    editor.edit();
    editor.click("Delete");
    editor.click("Delete");
    assert!(editor
        .app
        .context
        .event_service()
        .get(id)
        .unwrap()
        .is_none());
    editor.app.perform_undo();
    assert!(editor
        .app
        .context
        .event_service()
        .get(id)
        .unwrap()
        .is_some());
    editor.app.perform_undo();
    let event = editor.app.context.event_service().get(id).unwrap().unwrap();
    assert_eq!(event.title, "Original");
    let cards = editor.app.context.countdown_service_mut();
    let card = cards.find_card_by_event_id(id).unwrap();
    assert_eq!(card.id, card_id);
    assert_eq!(card.comment.as_deref(), Some("Notes"));
    assert_eq!(card.event_title, event.title);
    assert_eq!(card.start_at, event.end);
    cards.save_to_database(db.connection()).unwrap();
    let stored =
        crate::services::countdown::CountdownService::load_from_database(db.connection()).unwrap();
    assert_eq!(stored.find_card_by_event_id(id).unwrap().id, card_id);
    editor.app.perform_redo();
    assert_eq!(
        editor.app.context.countdown_service().cards()[0].event_title,
        "After edit"
    );
    editor.app.perform_redo();
    assert!(editor
        .app
        .context
        .event_service()
        .get(id)
        .unwrap()
        .is_none());
    assert!(editor.app.context.countdown_service().cards().is_empty());
}

#[test]
fn failed_card_restore_rolls_back_and_both_history_stacks_can_retry() {
    let mut editor = Editor::new(vec2(1200., 1000.));
    let db = editor.app.context.database();
    let conn = db.connection();
    let events = EventService::new(conn);
    let id = editor.event.id.unwrap();
    let cards = editor.app.context.countdown_service_mut();
    let linked = cards.create_card(
        Some(id),
        "Original",
        editor.event.start,
        Some(editor.event.start),
        Some(editor.event.end),
        None,
        None,
        200.,
        180.,
    );
    let other = cards.create_card(
        None,
        "Standalone",
        editor.event.start,
        None,
        None,
        None,
        None,
        180.,
        180.,
    );
    cards.reorder_cards(vec![linked, other]);
    cards.save_to_database(conn).unwrap();
    editor.edit();
    editor.click("Delete");
    editor.click("Delete");
    let cards = editor.app.context.countdown_service_mut();
    cards.save_to_database(conn).unwrap();
    cards.set_title_override(other, Some("Unrelated change".into()));
    conn.execute_batch(
        "CREATE TRIGGER fail_card BEFORE INSERT ON countdown_cards
        BEGIN SELECT RAISE(ABORT, 'simulated disk error'); END;",
    )
    .unwrap();
    editor.app.perform_undo();
    assert!(events.get(id).unwrap().is_none());
    assert!(editor.app.undo_manager.can_undo());
    assert!(!editor.app.undo_manager.can_redo());
    assert_eq!(editor.app.context.countdown_service().cards().len(), 1);
    conn.execute_batch("DROP TRIGGER fail_card").unwrap();
    editor.app.perform_undo();
    assert!(events.get(id).unwrap().is_some());
    let cards = editor.app.context.countdown_service();
    assert_eq!(cards.card_order(), &[linked, other]);
    assert_eq!(
        cards
            .cards()
            .iter()
            .find(|c| c.id == other)
            .unwrap()
            .title_override
            .as_deref(),
        Some("Unrelated change")
    );
    let stored = crate::services::countdown::CountdownService::load_from_database(conn).unwrap();
    assert_eq!(stored.card_order(), &[linked, other]);
    conn.execute_batch(
        "CREATE TRIGGER fail_event BEFORE DELETE ON events
        BEGIN SELECT RAISE(ABORT, 'simulated disk error'); END;",
    )
    .unwrap();
    editor.app.perform_redo();
    assert!(editor.app.undo_manager.can_redo());
    assert!(events.get(id).unwrap().is_some());
    assert_eq!(editor.app.context.countdown_service().cards().len(), 2);
    conn.execute_batch("DROP TRIGGER fail_event").unwrap();
    editor.app.perform_redo();
    assert!(events.get(id).unwrap().is_none());
    assert_eq!(
        editor.app.context.countdown_service().card_order(),
        &[other]
    );
}

#[test]
fn occurrence_edits_undo_as_one_change_without_losing_other_exclusions() {
    let mut editor = Editor::new(vec2(1200., 960.));
    let events = EventService::new(editor.app.context.database().connection());
    let mut series = editor.event.clone();
    let id = series.id.unwrap();
    series.recurrence_rule = Some("FREQ=DAILY;COUNT=5".into());
    series.recurrence_exceptions = Some(vec![series.start + Duration::days(3)]);
    events.update(&series).unwrap();
    let date = (series.start + Duration::days(1)).date_naive();
    let day = || events.events_for_day(date).unwrap();
    editor.app.open_event_dialog_for_occurrence(day().remove(0));
    editor.app.event_dialog_state.as_mut().unwrap().title = "One day only".into();
    editor.click("Save");
    assert_eq!(day().len(), 1);
    let detached = day().remove(0);
    assert_ne!(detached.id, Some(id));
    assert_eq!(detached.title, "One day only");
    editor.app.perform_undo();
    assert_eq!(day().len(), 1);
    assert_eq!(day()[0].id, Some(id));
    assert_eq!(
        events.get(id).unwrap().unwrap().recurrence_exceptions,
        series.recurrence_exceptions
    );
    editor.app.perform_redo();
    assert_eq!(day().len(), 1);
    assert_eq!(day()[0].id, detached.id);
    let mut changed = events.get(id).unwrap().unwrap();
    changed.title = "Updated series".into();
    events.update(&changed).unwrap();
    editor.app.perform_undo();
    assert!(events.get(detached.id.unwrap()).unwrap().is_some());
    assert_eq!(events.get(id).unwrap().unwrap().title, changed.title);
}

#[test]
fn occurrence_deletion_requires_a_date_and_preserves_the_series() {
    use crate::ui_egui::views::week_shared::DeleteConfirmRequest;
    let mut editor = Editor::new(vec2(1200., 960.));
    let events = EventService::new(editor.app.context.database().connection());
    let mut series = editor.event.clone();
    series.recurrence_rule = Some("FREQ=DAILY;COUNT=3".into());
    events.update(&series).unwrap();
    let mut request = DeleteConfirmRequest {
        event_id: series.id.unwrap(),
        event_title: series.title.clone(),
        occurrence_only: true,
        occurrence_date: None,
    };
    editor.app.handle_delete_confirm_request(request.clone());
    assert!(!editor.app.confirm_dialog.is_open());
    let second = series.start + Duration::days(1);
    request.occurrence_date = Some(second);
    editor.app.handle_delete_confirm_request(request);
    editor.click("Delete");
    let second_day = || events.events_for_day(second.date_naive()).unwrap();
    assert!(second_day().is_empty());
    assert_eq!(
        events
            .events_for_day(series.start.date_naive())
            .unwrap()
            .len(),
        1
    );
    editor.app.perform_undo();
    assert_eq!(second_day().len(), 1);
    editor.app.perform_redo();
    assert!(second_day().is_empty());
}

#[test]
fn delete_confirmation_cannot_remove_a_subsequent_edit() {
    let mut editor = Editor::new(vec2(1200., 960.));
    let events = EventService::new(editor.app.context.database().connection());
    editor.edit();
    editor.click("Delete");
    let mut updated = editor.event.clone();
    updated.description = Some("Changed elsewhere".into());
    events.update(&updated).unwrap();
    editor.click("Delete");
    assert_eq!(
        events
            .get(updated.id.unwrap())
            .unwrap()
            .unwrap()
            .description,
        updated.description
    );
    assert!(!editor.app.undo_manager.can_undo());
}

fn writable_calendar(editor: &Editor) -> &'static rusqlite::Connection {
    let conn = editor.app.context.database().connection();
    conn.execute_batch("INSERT INTO calendar_sources (id, name, source_type, ics_url, enabled, poll_interval_minutes, sync_capability)
        VALUES (40, 'Synthetic calendar', 'google_ics', 'https://example.com/calendar.ics', 1, 15, 'read_write');").unwrap();
    conn.execute("INSERT INTO event_sync_map (source_id, external_uid, local_event_id, created_at, updated_at)
        VALUES (40, 'test-event', ?1, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)", [editor.event.id.unwrap()]).unwrap();
    conn
}

#[test]
fn undo_checks_current_write_access_and_only_queues_successful_edits() {
    let mut editor = Editor::new(vec2(1200., 960.));
    let conn = writable_calendar(&editor);
    let events = EventService::new(conn);
    let id = editor.event.id.unwrap();
    editor.edit();
    editor.frame(vec![]);
    editor.app.event_dialog_state.as_mut().unwrap().title = "Edited".into();
    editor.click("Save");
    let check = |title: &str| {
        assert_eq!(events.get(id).unwrap().unwrap().title, title);
        let payload: String = conn
            .query_row(
                "SELECT payload_json FROM outbound_sync_operations WHERE external_uid='test-event'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&payload).unwrap()["title"],
            title
        );
    };
    check("Edited");
    conn.execute_batch("UPDATE calendar_sources SET sync_capability='read_only'")
        .unwrap();
    editor.app.perform_undo();
    check("Edited");
    assert!(events.delete_local(id).is_err());
    conn.execute_batch("UPDATE calendar_sources SET sync_capability='read_write', enabled=0")
        .unwrap();
    editor.app.perform_undo();
    check("Edited");
    conn.execute_batch("UPDATE calendar_sources SET enabled=1")
        .unwrap();
    editor.app.perform_undo();
    check("Original");
    editor.app.perform_redo();
    check("Edited");
}

#[test]
fn undo_does_not_create_an_unlinked_copy_of_a_pending_remote_deletion() {
    let mut editor = Editor::new(vec2(1200., 960.));
    let conn = writable_calendar(&editor);
    editor.edit();
    editor.click("Delete");
    editor.click("Delete");
    assert!(!editor.app.undo_manager.can_undo());
    editor.app.perform_undo();
    assert!(editor
        .app
        .context
        .event_service()
        .list_all()
        .unwrap()
        .is_empty());
    let operation: String = conn
        .query_row(
            "SELECT operation_type FROM outbound_sync_operations WHERE external_uid='test-event'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(
        operation,
        crate::models::outbound_sync_operation::OUTBOUND_OPERATION_DELETE
    );
}

#[test]
fn redoing_creation_restores_the_same_card_and_later_edits() {
    let mut editor = Editor::new(vec2(1200., 900.));
    let db = editor.app.context.database();
    let events = EventService::new(db.connection());
    let id = editor.event.id.unwrap();
    editor
        .app
        .undo_manager
        .push(Box::new(CreateEventCommand::new(editor.event.clone())));
    let cards = editor.app.context.countdown_service_mut();
    let card_id = cards.create_card(
        Some(id),
        "Original",
        editor.event.end,
        Some(editor.event.start),
        Some(editor.event.end),
        None,
        Some("Keep this".into()),
        180.,
        180.,
    );
    editor.edit();
    editor.frame(vec![]);
    let state = editor.app.event_dialog_state.as_mut().unwrap();
    state.title = "Moved".into();
    state.date += Duration::days(1);
    state.end_date += Duration::days(1);
    editor.click("Save");
    let moved = events.get(id).unwrap().unwrap();
    assert_ne!(moved.end, editor.event.end);
    assert_eq!(
        editor.app.context.countdown_service().cards()[0].start_at,
        moved.end
    );
    editor.app.perform_undo();
    assert_eq!(
        editor.app.context.countdown_service().cards()[0].start_at,
        editor.event.end
    );
    editor.app.perform_undo();
    assert!(editor.app.context.countdown_service().cards().is_empty());
    assert!(events.list_all().unwrap().is_empty());
    editor.app.perform_redo();
    editor.app.perform_redo();
    assert_eq!(events.list_all().unwrap().len(), 1);
    assert_eq!(events.get(id).unwrap().unwrap().title, "Moved");
    let card = editor
        .app
        .context
        .countdown_service()
        .find_card_by_event_id(id)
        .unwrap();
    assert_eq!(card.id, card_id);
    assert_eq!(card.start_at, moved.end);
    assert_eq!(card.comment.as_deref(), Some("Keep this"));
}

#[test]
fn saving_a_stale_draft_leaves_it_open_and_keeps_the_newer_edit() {
    let mut editor = Editor::new(vec2(950., 450.));
    let events = EventService::new(editor.app.context.database().connection());
    editor.edit();
    editor.frame(vec![]);
    editor.app.event_dialog_state.as_mut().unwrap().title = "Draft".into();
    let mut other = editor.event.clone();
    other.title = "Later edit".into();
    events.update(&other).unwrap();
    editor.click("Save");
    assert!(editor.app.show_event_dialog);
    let state = editor.app.event_dialog_state.as_ref().unwrap();
    assert_eq!(state.title, "Draft");
    assert!(state
        .error_message
        .as_deref()
        .unwrap()
        .contains("has changed"));
    assert_eq!(
        events.get(other.id.unwrap()).unwrap().unwrap().title,
        "Later edit"
    );
    assert!(!editor.app.undo_manager.can_undo());
}

#[test]
fn synced_deletion_leaves_unrelated_history_available() {
    let mut editor = Editor::new(vec2(1200., 960.));
    let conn = writable_calendar(&editor);
    let events = EventService::new(conn);
    let mut unrelated = editor.event.clone();
    unrelated.title = "Unrelated".into();
    let unrelated = events.create_local(unrelated).unwrap();
    editor
        .app
        .undo_manager
        .push(Box::new(CreateEventCommand::new(unrelated)));
    editor.edit();
    editor.frame(vec![]);
    editor.app.event_dialog_state.as_mut().unwrap().title = "Edit".into();
    editor.click("Save");
    editor.edit();
    editor.click("Delete");
    editor.click("Delete");
    assert_eq!(events.list_all().unwrap().len(), 1);
    assert!(editor
        .app
        .undo_manager
        .undo_description()
        .unwrap()
        .contains("Unrelated"));
}
