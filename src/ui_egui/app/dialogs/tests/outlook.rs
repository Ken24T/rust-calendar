use super::*;
use crate::services::calendar_sync::{microsoft::Outlook, CalendarSourceService};

fn editor() -> (Editor, i64) {
    let editor = Editor::new(vec2(1200., 1000.));
    let conn = editor.app.context.database().connection();
    conn.execute_batch("INSERT INTO calendar_sources (name,source_type,ics_url,enabled)
        VALUES ('Work','microsoft_graph','',0);
        INSERT INTO microsoft_accounts(source_id,tenant_id,client_id,subject,calendar_id,address,credential_ref)
        VALUES(last_insert_rowid(),'t','c','subject','primary','work@example.com','microsoft:abcdefghijklmnopqrstuv');").unwrap();
    let id = conn.last_insert_rowid();
    CalendarSourceService::new(conn)
        .set_enabled(id, true)
        .unwrap();
    (editor, id)
}

fn new_dialog(editor: &mut Editor) {
    editor.app.event_to_edit = None;
    editor.app.show_event_dialog = true;
    editor.frame(vec![]);
    let state = editor.app.event_dialog_state.as_mut().unwrap();
    state.title = "Appointment".into();
    assert_eq!(state.outlook_destination, None);
}

fn choose_work(editor: &mut Editor) {
    editor.click("Local calendar");
    editor.click("Work (work@example.com)");
}

#[test]
fn new_event_stays_local_unless_user_chooses_outlook() {
    let (mut editor, id) = editor();
    let conn = editor.app.context.database().connection();
    let ms = Outlook::new(conn);
    ms.set_editing(id, true).unwrap();
    new_dialog(&mut editor);
    editor.click("Save");
    assert!(ms.pending(id).unwrap().is_empty());
    new_dialog(&mut editor);
    choose_work(&mut editor);
    assert_eq!(
        editor
            .app
            .event_dialog_state
            .as_ref()
            .unwrap()
            .outlook_destination,
        Some(id)
    );
    editor.click("Save");
    assert!(!editor.app.show_event_dialog);
    assert_eq!(ms.pending(id).unwrap().len(), 1);
    assert!(ms.pending(id).unwrap()[0].creating);
    new_dialog(&mut editor);
    choose_work(&mut editor);
    ms.set_editing(id, false).unwrap();
    editor.click("Save");
    assert!(editor.app.show_event_dialog);
    assert!(editor
        .app
        .event_dialog_state
        .as_ref()
        .unwrap()
        .error_message
        .is_some());
    assert_eq!(EventService::new(conn).list_all().unwrap().len(), 3);
}

#[test]
fn outlook_editor_queues_changes_and_only_deletes_after_confirmation() {
    for deleting in [false, true] {
        let (mut editor, id) = editor();
        let conn = editor.app.context.database().connection();
        let local = editor.event.id.unwrap();
        let ms = Outlook::new(conn);
        ms.set_editing(id, true).unwrap();
        conn.execute(
            "INSERT INTO event_sync_map (source_id,external_uid,local_event_id,external_etag_hash)
            VALUES(?1,'uid',?2,'version')",
            [id, local],
        )
        .unwrap();
        editor.edit();
        editor.button("Outlook · work@example.com");
        if deleting {
            editor.click("Delete");
            editor.click("Cancel");
            assert!(ms.pending(id).unwrap().is_empty());
            editor.edit();
            editor.click("Delete");
            editor.click("Delete");
        } else {
            editor.app.event_dialog_state.as_mut().unwrap().title = "Changed".into();
            editor.click("Save");
            assert_eq!(
                EventService::new(conn).get(local).unwrap().unwrap().title,
                "Changed"
            );
        }
        assert!(ms.is_pending(local).unwrap());
        assert!(EventService::new(conn).get(local).unwrap().is_some());
        assert!(ms.pending(id).unwrap()[0].label.starts_with(if deleting {
            "delete"
        } else {
            "update"
        }));
    }
}
