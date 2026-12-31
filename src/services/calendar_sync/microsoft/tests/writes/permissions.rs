use super::*;

#[test]
fn read_only_default_and_explicit_opt_in_are_source_specific() {
    let db = db();
    let conn = db.connection();
    let ms = Outlook::new(conn);
    let source = active(conn, "a");
    let id = source.id.unwrap();
    let second = active(conn, "b").id.unwrap();
    let event = import(conn, &source);
    let local_id = event.id.unwrap();
    let store = EventService::new(conn);
    let maps = EventSyncMapService::new(conn);
    assert!(ms.destinations().unwrap().is_empty());
    assert!(ms.create_appointment(id, local()).is_err());
    assert!(store.delete_local(local_id).is_err());
    ms.set_editing(id, true).unwrap();
    assert_eq!(ms.destinations().unwrap().len(), 1);
    assert!(ms.create_appointment(second, local()).is_err());
    assert!(maps.is_read_only_synced_local_event(local_id).unwrap());
    let sources = CalendarSourceService::new(conn);
    assert!(sources.update(&source).is_err());
    let writable = sources.get_by_id(id).unwrap().unwrap();
    run(
        conn,
        &writable,
        false,
        json!([single("Example", V1)]),
        no_send,
    )
    .unwrap();
    assert!(
        store.delete_local(local_id).is_err(),
        "preview granted edits"
    );
    run(
        conn,
        &writable,
        true,
        json!([single("Example", V1)]),
        no_send,
    )
    .unwrap();
    assert!(maps.is_writable_synced_local_event(local_id).unwrap());
    assert!(!maps
        .list_non_editable_event_ids()
        .unwrap()
        .contains(&local_id));
    assert!(!maps
        .list_read_only_synced_local_event_ids_for_enabled_source(id)
        .unwrap()
        .contains(&local_id));
    ms.set_editing(id, false).unwrap();
    assert!(maps.is_read_only_synced_local_event(local_id).unwrap());
    assert!(store.update_local(&event).is_err());
    assert!(OutboundSyncService::new(conn)
        .enqueue_delete_for_identity(id, UID, None)
        .is_err());
}

#[test]
fn attendees_series_sensitive_and_unknown_events_never_gain_edit_access() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let store = EventService::new(conn);
    let id = import(conn, &source).id.unwrap();
    for (field, value) in [
        ("type", json!("occurrence")),
        ("type", json!("exception")),
        ("attendees", json!([{"emailAddress":{"address":SECRET}}])),
        ("isOnlineMeeting", json!(true)),
        ("isOrganizer", json!(false)),
        ("isDraft", json!(true)),
        ("attendees", Value::Null),
        ("@odata.etag", json!("*")),
        ("@odata.etag", Value::Null),
        ("sensitivity", json!("private")),
        ("sensitivity", json!("confidential")),
    ] {
        let mut item = single("Example", V1);
        item[field] = value;
        run(conn, &source, true, json!([item]), no_send).unwrap();
        let event = store.get(id).unwrap().unwrap();
        assert!(store.update_local(&event).is_err(), "{field}");
        assert!(store.delete_local(id).is_err(), "{field}");
        assert!(EventSyncMapService::new(conn)
            .list_non_editable_event_ids()
            .unwrap()
            .contains(&id));
        assert!(Outlook::new(conn)
            .pending(source.id.unwrap())
            .unwrap()
            .is_empty());
    }
}

#[test]
fn edits_stop_if_an_invitee_is_added_or_version_changes_before_send() {
    for (field, value) in [
        ("attendees", json!([{}])),
        ("@odata.etag", json!(V2)),
        ("type", json!("occurrence")),
        ("id", json!("unexpected")),
    ] {
        let db = db();
        let conn = db.connection();
        let source = writable(conn, "a");
        let id = import(conn, &source).id.unwrap();
        EventService::new(conn).delete_local(id).unwrap();
        let mut server = single("Example", V1);
        server[field] = value;
        let result = run(conn, &source, true, json!([]), |req| {
            assert_eq!(req.method(), Method::GET);
            Ok(response(200, server.clone()))
        });
        assert!(result.is_err());
        let pending = Outlook::new(conn).pending(source.id.unwrap()).unwrap();
        assert!(pending[0].review);
        assert!(EventService::new(conn).get(id).unwrap().is_some());
    }
}

#[test]
fn pause_during_preflight_blocks_delete_and_reconnect_revokes_editing() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let id = source.id.unwrap();
    let local_id = import(conn, &source).id.unwrap();
    EventService::new(conn).delete_local(local_id).unwrap();
    let sources = CalendarSourceService::new(conn);
    assert!(run(conn, &source, true, json!([]), |req| {
        assert_eq!(req.method(), Method::GET);
        sources.set_enabled(id, false)?;
        Ok(response(200, single("Example", V1)))
    })
    .is_err());
    let ms = Outlook::new(conn);
    assert!(ms.destinations().unwrap().is_empty());
    assert!(ms.is_pending(local_id).unwrap());
    assert!(run(conn, &source, true, json!([]), no_send).is_err());
    ms.disconnect(id).unwrap();
    let previous = ms.account(id).unwrap();
    let new = ms
        .save(&registration(), &identity("a"), SECRET, Some(&previous))
        .unwrap();
    assert!(!new.enabled && !new.outlook_edits());
    assert!(ms.pending(id).unwrap().len() == 1);
    assert!(ms.create_appointment(id, local()).is_err());
    let op = ms.pending(id).unwrap().remove(0);
    ms.discard(id, &op.id).unwrap();
    assert!(EventService::new(conn).get(local_id).unwrap().is_some());
}

#[test]
fn wrong_identity_or_unproven_token_scope_prevents_all_writes() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let ms = Outlook::new(conn);
    ms.create_appointment(source.id.unwrap(), local()).unwrap();
    for sub in ["a", "other"] {
        let token = |_: HttpRequest| {
            token_response(
                200,
                json!({"access_token":"volatile","token_type":"Bearer"}),
            )
        };
        let result = ms.fetch(
            &source,
            window(),
            true,
            &token,
            |_, url| Ok(metadata(&url, sub).unwrap().to_string().into_bytes()),
            |_, _| panic!("Credentials must be verified before sending anything"),
        );
        assert!(result.is_err());
    }
    assert_eq!(ms.pending(source.id.unwrap()).unwrap().len(), 1);
}

#[test]
fn recurrence_and_unsupported_fields_are_rejected_without_silent_data_loss() {
    let db = db();
    let conn = db.connection();
    let id = writable(conn, "a").id.unwrap();
    let ms = Outlook::new(conn);
    let mut recurring = local();
    recurring.recurrence_rule = Some("FREQ=WEEKLY".into());
    let mut notes = local();
    notes.description = Some("Local note".into());
    for item in [recurring, notes] {
        assert!(ms.create_appointment(id, item).is_err());
    }
    assert!(EventService::new(conn).list_all().unwrap().is_empty());
    assert!(ms.pending(id).unwrap().is_empty());
}
