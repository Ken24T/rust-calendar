use super::CalendarApp;
use crate::models::event::Event;
use crate::services::countdown::CountdownService;
use crate::services::database::Database;
use crate::services::event::EventService;
use std::collections::HashSet;

impl CalendarApp {
    pub(in super::super) fn refresh_linked_countdowns(&mut self, ctx: &egui::Context) {
        let database = self.context.database();
        Self::load_linked_events(self.context.countdown_service_mut(), database);
        ctx.request_repaint();
    }

    /// Refresh saved links on startup and after sync, without replacing notes,
    /// manual labels, appearance or an individual occurrence with its master.
    pub(crate) fn load_linked_events(
        countdown_service: &mut CountdownService,
        database: &Database,
    ) {
        let mut seen_ids = HashSet::new();
        let mut event_ids = Vec::new();

        for card in countdown_service.cards() {
            if let Some(event_id) = card.event_id {
                if seen_ids.insert(event_id) {
                    event_ids.push(event_id);
                }
            }
        }

        if event_ids.is_empty() {
            return;
        }

        let event_service = EventService::new(database.connection());
        let mut orphaned_event_ids = Vec::new();

        for event_id in event_ids {
            match event_service.get(event_id) {
                Ok(Some(event)) => {
                    if !event.is_recurring() {
                        countdown_service.sync_event_window(event_id, event.start, event.end);
                    }
                    countdown_service.sync_title_for_event(event_id, event.title);
                }
                Ok(None) => {
                    log::warn!(
                        "Countdown card references missing event id {}; will remove orphaned card(s)",
                        event_id
                    );
                    orphaned_event_ids.push(event_id);
                }
                Err(err) => {
                    log::error!(
                        "Failed to load event {} while refreshing countdowns: {}",
                        event_id,
                        err
                    );
                }
            }
        }

        if !orphaned_event_ids.is_empty() {
            let removed = countdown_service.remove_cards_for_events(&orphaned_event_ids);
            log::info!(
                "Removed {} orphaned countdown card(s) for deleted events",
                removed
            );
        }
    }

    pub(crate) fn flush_pending_event_bodies(&mut self) {
        let updates = self.countdown_ui.drain_pending_event_bodies();
        if updates.is_empty() {
            return;
        }

        for (event_id, body) in updates {
            match self.context.event_service().get(event_id) {
                Ok(Some(original)) => {
                    if original.description == body {
                        continue;
                    }
                    let mut event = original.clone();
                    event.description = body.clone();
                    if let Err(err) = self
                        .context
                        .event_service()
                        .update_if_current(&original, &event)
                    {
                        log::error!(
                            "Failed to update event {} body from countdown settings: {err}",
                            event_id
                        );
                        self.toast_manager
                            .error(format!("The event description could not be updated. {err}"));
                        continue;
                    }
                    self.undo_manager.push(Box::new(
                        crate::ui_egui::commands::UpdateEventCommand::new(original, event),
                    ));
                    self.context
                        .countdown_service_mut()
                        .sync_comment_for_event(event_id, body.clone());
                }
                Ok(None) => {
                    log::warn!(
                        "Countdown requested update for missing event id {}",
                        event_id
                    );
                }
                Err(err) => {
                    log::error!(
                        "Failed to load event {} for countdown body sync: {err}",
                        event_id
                    );
                }
            }
        }
    }

    pub(crate) fn sync_cards_from_event(&mut self, event: &Event) {
        self.context.countdown_service_mut().sync_from_event(event);
    }
}

#[test]
fn linked_titles_survive_restart_reset_and_event_changes() {
    use chrono::{Duration, Local};

    let db = Database::new(":memory:").unwrap();
    db.initialize_schema().unwrap();
    let conn = db.connection();
    let start = Local::now() + Duration::days(8);
    let mut event = Event::new("Team outing", start, start + Duration::hours(2)).unwrap();
    event.location = Some("Harbour".into());
    let mut event = EventService::new(conn).create(event).unwrap();
    let mut cards = CountdownService::load_from_database(conn).unwrap();
    let id = cards.create_card(
        event.id,
        "Team outing",
        start,
        Some(start),
        Some(event.end),
        None,
        Some("Keep this note".into()),
        160.,
        120.,
    );
    // Earlier releases saved the location as an automatic title.
    cards.set_auto_title_override(id, event.location.clone());
    cards.save_to_database(conn).unwrap();
    let reload = || {
        let mut cards = CountdownService::load_from_database(conn).unwrap();
        CalendarApp::load_linked_events(&mut cards, &db);
        cards
    };
    let mut cards = reload();
    assert_eq!(cards.cards()[0].effective_title(), "Team outing");
    assert!(!cards.cards()[0].auto_title_override);
    cards.save_to_database(conn).unwrap();
    assert!(!reload().is_dirty());

    // The exact same label chosen by the user is a manual override.
    cards.set_title_override(id, event.location.clone());
    cards.save_to_database(conn).unwrap();
    let mut cards = reload();
    event.location = Some("Jetty".into());
    cards.sync_from_event(&event);
    assert_eq!(cards.cards()[0].effective_title(), "Harbour");

    // Typing the event name and using Reset to event name both clear the override.
    cards.set_title_override(id, None);
    cards.save_to_database(conn).unwrap();
    let mut cards = reload();
    assert_eq!(cards.cards()[0].effective_title(), "Team outing");
    event.title = "Team lunch".into();
    cards.sync_from_event(&event);
    assert_eq!(cards.cards()[0].effective_title(), "Team lunch");
    assert_eq!(cards.cards()[0].comment.as_deref(), Some("Keep this note"));
    let original = EventService::new(conn)
        .get(event.id.unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(original.location.as_deref(), Some("Harbour"));
}
