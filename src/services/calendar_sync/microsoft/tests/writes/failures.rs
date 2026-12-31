use super::*;

#[test]
fn lost_create_response_reuses_the_transaction_id_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("outlook.db");
    let open = || Database::new(path.to_str().unwrap()).unwrap();
    let (source, tx, local_id) = {
        let db = open();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source = writable(conn, "a");
        let id = source.id.unwrap();
        let service = Outlook::new(conn);
        let saved = service.create_appointment(id, local()).unwrap();
        let tx = service.pending(id).unwrap()[0].id.clone();
        let err = run(conn, &source, true, json!([]), |req| {
            assert_eq!(body(&req)["transactionId"], tx);
            Err(anyhow!("Simulated lost connection"))
        })
        .unwrap_err();
        assert!(err.to_string().contains("lost"));
        assert_eq!(service.pending(id).unwrap()[0].id, tx);
        (source, tx, saved.id.unwrap())
    };
    let db = open();
    db.initialize_schema().unwrap();
    let conn = db.connection();
    let mut calls = 0;
    let item = single("Example", V1);
    run(conn, &source, true, json!([item]), |req| {
        calls += 1;
        assert_eq!(req.method(), Method::POST);
        assert_eq!(body(&req)["transactionId"], tx);
        Ok(response(201, item.clone()))
    })
    .unwrap();
    assert_eq!(calls, 1);
    let events = EventService::new(conn).list_all().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].id, Some(local_id));
    assert!(Outlook::new(conn)
        .pending(source.id.unwrap())
        .unwrap()
        .is_empty());
}

#[test]
fn lost_patch_and_delete_replies_are_confirmed_without_resending() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let mut event = import(conn, &source);
    let events = EventService::new(conn);
    event.location = None;
    event.start += Span::minutes(15);
    events.update_local(&event).unwrap();
    let original = single("Example", V1);
    let mut updated = single("Example", V2);
    updated["location"]["displayName"] = json!("");
    updated["start"]["dateTime"] = json!("2026-04-04T15:45:00");
    for method in [Method::PATCH, Method::DELETE] {
        let delete = method == Method::DELETE;
        if delete {
            events.delete_local(event.id.unwrap()).unwrap();
        }
        let mut sent = 0;
        let failure = run(conn, &source, true, json!([]), |req| {
            if req.method() == Method::GET {
                return Ok(response(
                    200,
                    if delete {
                        updated.clone()
                    } else {
                        original.clone()
                    },
                ));
            }
            sent += 1;
            assert_eq!(req.method(), method);
            if !delete {
                let patch = body(&req);
                assert_eq!(patch["location"]["displayName"], "");
                assert_eq!(patch["start"]["dateTime"], "2026-04-04T15:45:00");
                assert!(patch.get("subject").is_none());
            }
            Err(anyhow!("Lost response"))
        });
        assert!(failure.is_err());
        assert_eq!(sent, 1);
        let view = if delete { json!([]) } else { json!([updated]) };
        run(conn, &source, true, view, |req| {
            assert_eq!(req.method(), Method::GET);
            Ok(if delete {
                response(404, json!({}))
            } else {
                response(200, updated.clone())
            })
        })
        .unwrap();
        assert!(!Outlook::new(conn).is_pending(event.id.unwrap()).unwrap());
    }
    assert!(events.list_all().unwrap().is_empty());
}

#[test]
fn conditional_write_conflict_keeps_local_change_until_review() {
    for status in [409, 412] {
        let db = db();
        let conn = db.connection();
        let source = writable(conn, "a");
        let id = source.id.unwrap();
        let events = EventService::new(conn);
        let mut local = import(conn, &source);
        let original = local.title.clone();
        local.title = "My edit".into();
        events.update_local(&local).unwrap();
        let error = run(conn, &source, true, json!([]), |req| {
            if req.method() == Method::GET {
                return Ok(response(200, single("Example", V1)));
            }
            assert_eq!(req.headers()["If-Match"], V1);
            Ok(response(status, json!({"error":{"message":SECRET}})))
        })
        .unwrap_err();
        assert!(!format!("{error:?}").contains(SECRET));
        let service = Outlook::new(conn);
        let pending = service.pending(id).unwrap();
        assert!(pending[0].review);
        assert_eq!(
            events.get(local.id.unwrap()).unwrap().unwrap().title,
            "My edit"
        );
        assert!(service.discard(id + 1, &pending[0].id).is_err());
        service.discard(id, &pending[0].id).unwrap();
        assert_eq!(
            events.get(local.id.unwrap()).unwrap().unwrap().title,
            original
        );
        run(
            conn,
            &source,
            true,
            json!([single("Server edit", V2)]),
            no_send,
        )
        .unwrap();
        assert_eq!(
            events.get(local.id.unwrap()).unwrap().unwrap().title,
            "Server edit"
        );
    }
}

#[test]
fn rejected_or_throttled_requests_preserve_the_queue_and_redact_diagnostics() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let ms = Outlook::new(conn);
    let id = source.id.unwrap();
    let event = ms.create_appointment(id, local()).unwrap();
    for code in [401, 403, 429, 503, 500, 302] {
        let err = run(conn, &source, true, json!([]), |_| {
            Ok(http::Response::builder()
                .status(code)
                .header("Retry-After", "126")
                .header("Location", "https://example.invalid/private")
                .body(SECRET.to_owned())
                .unwrap()
                .into())
        })
        .unwrap_err();
        assert!(!format!("{err:?}").contains(SECRET));
        assert!(!err.to_string().contains("private"));
        if matches!(code, 429 | 503) {
            assert_eq!(err.downcast_ref::<RetryAfter>().unwrap().0, 3);
        }
        assert_eq!(ms.pending(id).unwrap().len(), 1);
        assert!(ms.is_pending(event.id.unwrap()).unwrap());
    }
    let queued = ms.pending(id).unwrap();
    ms.discard(id, &queued[0].id).unwrap();
    assert!(EventService::new(conn).list_all().unwrap().is_empty());
}

#[test]
fn a_failed_local_acknowledgement_keeps_the_original_queue_and_mapping() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let id = source.id.unwrap();
    let ms = Outlook::new(conn);
    let event = ms.create_appointment(id, local()).unwrap();
    let tx = ms.pending(id).unwrap()[0].id.clone();
    conn.execute_batch(
        "CREATE TRIGGER reject_mapping BEFORE UPDATE OF external_uid ON event_sync_map
        BEGIN SELECT RAISE(ABORT, 'Simulated disk error'); END;",
    )
    .unwrap();
    assert!(run(conn, &source, true, json!([]), |_| Ok(response(
        201,
        single("Example", V1)
    )))
    .is_err());
    assert_eq!(ms.pending(id).unwrap()[0].id, tx);
    let maps = EventSyncMapService::new(conn)
        .list_by_source_id(id)
        .unwrap();
    assert_eq!(maps.len(), 1);
    assert_eq!(maps[0].local_event_id, event.id.unwrap());
    assert!(maps[0].external_uid.starts_with("pending:"));
}

#[test]
fn restoring_a_backup_never_replays_old_edits_automatically() {
    use crate::services::backup::BackupService;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("calendar.db");
    let (id, backup, tx) = {
        let db = Database::new(path.to_str().unwrap()).unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let id = writable(conn, "a").id.unwrap();
        let ms = Outlook::new(conn);
        ms.create_appointment(id, local()).unwrap();
        let tx = ms.pending(id).unwrap()[0].id.clone();
        let backup =
            BackupService::create_backup(&path, Some(&dir.path().join("backups"))).unwrap();
        assert!(CalendarSourceService::new(conn)
            .get_by_id(id)
            .unwrap()
            .unwrap()
            .outlook_edits());
        (id, backup, tx)
    };
    BackupService::restore_backup(&backup, &path).unwrap();
    let db = Database::new(path.to_str().unwrap()).unwrap();
    let conn = db.connection();
    let source = CalendarSourceService::new(conn)
        .get_by_id(id)
        .unwrap()
        .unwrap();
    assert!(!source.enabled && !source.outlook_edits());
    assert_eq!(Outlook::new(conn).pending(id).unwrap()[0].id, tx);
    assert!(CalendarSyncEngine::new(conn)
        .unwrap()
        .sync_source(id)
        .is_err());
}

#[test]
fn immediately_stale_calendar_view_cannot_undo_an_acknowledged_write() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let mut event = import(conn, &source);
    let id = event.id.unwrap();
    let store = EventService::new(conn);
    event.title = "Moved".into();
    store.update_local(&event).unwrap();
    let old = single("Example", V1);
    let changed = single("Moved", V2);
    run(conn, &source, true, json!([old]), |req| {
        Ok(response(
            200,
            if req.method() == Method::GET {
                old.clone()
            } else {
                changed.clone()
            },
        ))
    })
    .unwrap();
    assert_eq!(store.get(id).unwrap().unwrap().title, "Moved");
    store.delete_local(id).unwrap();
    run(conn, &source, true, json!([changed]), |req| {
        if req.method() == Method::GET {
            return Ok(response(200, changed.clone()));
        }
        assert_eq!(req.headers()["If-Match"], V2);
        Ok(response(204, Value::Null))
    })
    .unwrap();
    assert!(store.list_all().unwrap().is_empty());
}

#[test]
fn a_conflict_leaves_other_appointments_syncing_and_pending_edit_intact() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let mut event = import(conn, &source);
    event.title = "My version".into();
    let store = EventService::new(conn);
    store.update_local(&event).unwrap();
    assert!(run(conn, &source, true, json!([]), |_| Ok(response(
        200,
        single("Changed", V2)
    )))
    .is_err());
    let mut other = single("Other", V2);
    other["id"] = json!("unrelated");
    let result = run(
        conn,
        &source,
        true,
        json!([single("Changed", V2), other]),
        no_send,
    )
    .unwrap();
    assert_eq!((result.conflicts, result.created), (1, 1));
    assert_eq!(store.list_all().unwrap().len(), 2);
    assert_eq!(
        store.get(event.id.unwrap()).unwrap().unwrap().title,
        "My version"
    );
}

#[test]
fn confirmed_delete_before_invalid_download_still_refreshes_linked_events() {
    use crate::services::calendar_sync::scheduler::CalendarSyncScheduler;
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let local_id = import(conn, &source).id.unwrap();
    let events = EventService::new(conn);
    events.delete_local(local_id).unwrap();
    let mut scheduler = CalendarSyncScheduler::with_startup_delay(Span::zero());
    let tick = scheduler
        .tick_with_runner_at(conn, Local::now(), |id| {
            assert_eq!(source.id, Some(id));
            run(conn, &source, true, json!([{}]), |req| {
                if req.method() == Method::GET {
                    return Ok(response(200, single("Example", V1)));
                }
                assert_eq!(req.method(), Method::DELETE);
                Ok(response(204, Value::Null))
            })
        })
        .unwrap();
    assert!(events.get(local_id).unwrap().is_none());
    assert!(!Outlook::new(conn).is_pending(local_id).unwrap());
    assert_eq!(tick.failed_sources.len(), 1);
    assert!(tick.successful.is_empty());
    assert!(tick.failed_after_possible_writes);
}

#[test]
fn local_edit_queued_during_download_survives_snapshot_and_pause() {
    let db = db();
    let conn = db.connection();
    let source = writable(conn, "a");
    let mut event = import(conn, &source);
    let snapshot = download(conn, &source, "a", json!({"value":[single("Old",V1)]})).unwrap();
    let store = EventService::new(conn);
    event.title = "Offline".into();
    store.update_local(&event).unwrap();
    CalendarSyncEngine::new(conn)
        .unwrap()
        .reconcile_outlook(&source, snapshot, true)
        .unwrap();
    assert_eq!(
        store.get(event.id.unwrap()).unwrap().unwrap().title,
        "Offline"
    );
    let id = source.id.unwrap();
    let ms = Outlook::new(conn);
    ms.set_editing(id, false).unwrap();
    let paused = CalendarSourceService::new(conn)
        .get_by_id(id)
        .unwrap()
        .unwrap();
    run(conn, &paused, true, json!([single("Old", V1)]), no_send).unwrap();
    assert!(ms.is_pending(event.id.unwrap()).unwrap());
    assert_eq!(
        store.get(event.id.unwrap()).unwrap().unwrap().title,
        "Offline"
    );
}
