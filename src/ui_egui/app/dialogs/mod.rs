use super::countdown::OpenEventDialogRequest;
use super::CalendarApp;
use crate::models::event::Event;
use crate::services::event::EventService;
use crate::ui_egui::dialogs::backup_manager::render_backup_manager_dialog;
use crate::ui_egui::dialogs::category_manager::render_category_manager_dialog;
use crate::ui_egui::dialogs::countdown_category_manager::render_countdown_category_manager_dialog;
use crate::ui_egui::dialogs::countdown_template_manager::render_countdown_template_manager_dialog;
use crate::ui_egui::dialogs::export_dialog::{render_export_range_dialog, ExportDialogResult};
use crate::ui_egui::dialogs::search_dialog::{render_search_dialog, SearchDialogAction};
use crate::ui_egui::dialogs::template_manager::render_template_manager_dialog;
use crate::ui_egui::event_dialog::{
    render_event_dialog, CountdownCardChanges, EventDialogResult, EventDialogState,
};
use crate::ui_egui::settings_dialog::render_settings_dialog;
use crate::ui_egui::views::CountdownRequest;
use chrono::Local;

#[cfg(test)]
mod tests;
mod theme_handling;

impl CalendarApp {
    pub(super) fn handle_dialogs(&mut self, ctx: &egui::Context) {
        self.capture_root_geometry(ctx);

        if self.show_event_dialog {
            self.ensure_event_dialog_state();
            self.render_event_dialog(ctx);
        }

        if self.show_settings_dialog {
            self.render_settings_dialog(ctx);
        }

        if self.state.show_search_dialog {
            self.render_search_dialog(ctx);
        }

        self.render_theme_dialog(ctx);
        self.render_theme_creator(ctx);
        self.render_about_dialog(ctx);
        self.render_export_range_dialog(ctx);
        self.render_template_manager_dialog(ctx);
        self.render_category_manager_dialog(ctx);
        self.render_countdown_category_manager_dialog(ctx);
        self.render_countdown_template_manager_dialog(ctx);

        if let Some(action) =
            render_backup_manager_dialog(ctx, &mut self.state.backup_manager_state)
        {
            self.handle_backup_action(ctx, action);
        }
    }

    fn ensure_event_dialog_state(&mut self) {
        if self.event_dialog_state.is_some() {
            return;
        }

        if let Some(event_id) = self.event_to_edit {
            if self.is_read_only_synced_event_id(event_id) {
                self.notify_synced_event_read_only_for(event_id);
                self.show_event_dialog = false;
                self.event_to_edit = None;
                self.event_dialog_state = None;
                return;
            }

            let service = self.context.event_service();
            if let Ok(Some(event)) = service.get(event_id) {
                let mut state = EventDialogState::from_event(&event, &self.settings);

                // Auto-link countdown card if one exists for this event
                if let Some(card) = self
                    .context
                    .countdown_service()
                    .find_card_by_event_id(event_id)
                {
                    state.link_countdown_card(card.id, card.visuals.clone());
                }

                self.event_dialog_state = Some(state);
            } else {
                self.event_dialog_state = Some(EventDialogState::new_event(
                    self.event_dialog_date.unwrap_or(self.current_date),
                    &self.settings,
                ));
            }
        } else {
            self.event_dialog_state = Some(EventDialogState::new_event_with_time(
                self.event_dialog_date.unwrap_or(self.current_date),
                self.event_dialog_time,
                &self.settings,
            ));

            if let (Some(ref mut state), Some(ref rrule)) =
                (&mut self.event_dialog_state, &self.event_dialog_recurrence)
            {
                state.is_recurring = true;
                if rrule.contains("WEEKLY") {
                    state.frequency = crate::ui_egui::event_dialog::RecurrenceFrequency::Weekly;
                } else if rrule.contains("MONTHLY") {
                    state.frequency = crate::ui_egui::event_dialog::RecurrenceFrequency::Monthly;
                } else if rrule.contains("YEARLY") {
                    state.frequency = crate::ui_egui::event_dialog::RecurrenceFrequency::Yearly;
                } else {
                    state.frequency = crate::ui_egui::event_dialog::RecurrenceFrequency::Daily;
                }
            }
        }
    }

    pub(super) fn render_event_dialog(&mut self, ctx: &egui::Context) {
        let Some(state) = self.event_dialog_state.as_mut() else {
            self.show_event_dialog = false;
            return;
        };

        let countdown_categories: Vec<_> = self
            .context
            .countdown_service()
            .categories()
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let EventDialogResult {
            saved_event,
            card_changes,
            delete_request,
            history,
        } = render_event_dialog(
            ctx,
            state,
            self.context.database(),
            &self.settings,
            &mut self.show_event_dialog,
            &countdown_categories,
        );
        let parent_id = state.detached_occurrence_parent_id;
        let was_new_event = state.event_id.is_none() && !state.is_occurrence_edit();
        let auto_create_card = state.create_countdown
            && state.event_id.is_none()
            && saved_event
                .as_ref()
                .is_some_and(|event| event.end > Local::now());
        let countdown_category = Some(state.countdown_category_id);
        let description_changed = state.event_id.is_some()
            && state
                .original
                .as_ref()
                .zip(saved_event.as_ref())
                .is_some_and(|(old, event)| old.description != event.description);

        // If delete was requested, trigger confirmation dialog
        if let Some(request) = delete_request {
            use super::confirm::ConfirmAction;
            if let Some(original) = state.original.take() {
                self.confirm_dialog.request(ConfirmAction::DeleteEvent {
                    event_id: request.event_id,
                    expected: Box::new(original),
                });
            }
        }

        // Apply card changes if any
        if let Some(changes) = card_changes {
            self.apply_countdown_card_changes(changes);
        }

        if let Some(ref event) = saved_event {
            if let Some(command) = history {
                self.undo_manager.push(command);
            } else if let Some(id) = parent_id {
                // Restoring only one side would leave a remote exception.
                self.undo_manager.forget_event(id);
                self.toast_manager
                    .info("This synced occurrence edit cannot be undone here.");
            }
            if description_changed {
                if let Some(id) = event.id {
                    self.context
                        .countdown_service_mut()
                        .sync_comment_for_event(id, event.description.clone());
                }
            }

            if auto_create_card {
                let mut req = CountdownRequest::from_event(event);
                req.category_id = countdown_category;
                self.consume_countdown_requests(vec![req]);
            }
            self.sync_cards_from_event(event);

            let queued = event.id.is_some_and(|id| {
                crate::services::calendar_sync::microsoft::Outlook::new(
                    self.context.database().connection(),
                )
                .is_pending(id)
                .unwrap_or(false)
            });
            if queued {
                if was_new_event {
                    self.focus_on_event(event);
                }
                self.toast_manager
                    .info("Appointment saved locally. Outlook will receive it on the next sync.");
            } else if was_new_event {
                self.focus_on_event(event);
                self.toast_manager
                    .success(format!("Created \"{}\"", event.title));
            } else {
                self.toast_manager.success("Event saved");
            }
        }

        if saved_event.is_some() || !self.show_event_dialog {
            self.event_dialog_state = None;
            self.event_dialog_time = None;
        }
    }

    /// Apply changes from the unified event dialog to the linked countdown card
    fn apply_countdown_card_changes(&mut self, changes: CountdownCardChanges) {
        let service = self.context.countdown_service_mut();

        // Update card-specific visuals
        service.set_always_on_top(changes.card_id, changes.always_on_top);
        service.set_title_font_size(changes.card_id, changes.title_font_size);
        service.set_days_font_size(changes.card_id, changes.days_font_size);

        log::info!(
            "Applied countdown card changes from event dialog for card {:?}",
            changes.card_id
        );
    }

    /// Open the event dialog for a countdown card, linking the card for bidirectional updates
    pub(super) fn open_event_dialog_for_card(&mut self, request: OpenEventDialogRequest) {
        // Load the event from the database
        let service = EventService::new(self.context.database().connection());
        let event = match service.get(request.event_id) {
            Ok(Some(event)) => event,
            Ok(None) => {
                log::warn!(
                    "Event {} not found for countdown card {:?}",
                    request.event_id,
                    request.card_id
                );
                return;
            }
            Err(e) => {
                log::error!("Failed to load event {}: {}", request.event_id, e);
                return;
            }
        };

        if self.is_read_only_synced_event_id(request.event_id) {
            self.notify_synced_event_read_only_for(request.event_id);
            return;
        }

        // Create event dialog state from the event
        let mut state = EventDialogState::from_event(&event, &self.settings);

        // Link the countdown card
        state.link_countdown_card(request.card_id, request.visuals);

        // Open the dialog
        self.event_dialog_state = Some(state);
        self.show_event_dialog = true;

        log::info!(
            "Opened event dialog for card {:?} (event {})",
            request.card_id,
            request.event_id
        );
    }

    pub(super) fn open_event_dialog_for_occurrence(&mut self, occurrence: Event) {
        let Some(parent_event_id) = occurrence.id else {
            return;
        };

        if self.is_read_only_synced_event_id(parent_event_id) {
            self.notify_synced_event_read_only_for(parent_event_id);
            return;
        }

        self.event_to_edit = None;
        self.event_dialog_date = Some(occurrence.start.date_naive());
        self.event_dialog_time = (!occurrence.all_day).then_some(occurrence.start.time());
        self.event_dialog_recurrence = None;
        let Ok(Some(parent)) = self.context.event_service().get(parent_event_id) else {
            self.toast_manager
                .error("Unable to load the series. Reopen the event.");
            return;
        };
        let mut state = EventDialogState::from_occurrence(
            &occurrence,
            &self.settings,
            parent_event_id,
            occurrence.start,
        );
        state.original = Some(parent);
        self.event_dialog_state = Some(state);
        self.show_event_dialog = true;
    }

    pub(super) fn render_settings_dialog(&mut self, ctx: &egui::Context) {
        self.state.settings_dialog_state.sync.scheduled_active =
            self.calendar_sync_in_progress || self.calendar_sync_result_rx.is_some();
        let response = render_settings_dialog(
            ctx,
            &mut self.settings,
            self.context.database(),
            &mut self.state.settings_dialog_state,
            &mut self.show_settings_dialog,
        );

        self.show_ribbon = response.show_ribbon;

        if response.saved {
            self.apply_theme_from_db(ctx);
            self.sync_tray_to_settings(ctx);
        }
    }

    pub(super) fn render_search_dialog(&mut self, ctx: &egui::Context) {
        let action = render_search_dialog(
            ctx,
            &mut self.state.search_dialog_state,
            self.context.database(),
            &self.active_theme,
            &mut self.state.show_search_dialog,
        );

        match action {
            SearchDialogAction::None => {}
            SearchDialogAction::NavigateToDate(date) => {
                self.current_date = date;
                self.state.show_search_dialog = false;
            }
            SearchDialogAction::EditEvent(event_id) => {
                if self.is_read_only_synced_event_id(event_id) {
                    self.notify_synced_event_read_only_for(event_id);
                } else {
                    self.event_to_edit = Some(event_id);
                    self.show_event_dialog = true;
                }
                self.state.show_search_dialog = false;
            }
            SearchDialogAction::CreateCountdown(event_id) => {
                match self.context.event_service().get(event_id) {
                    Ok(Some(event)) => {
                        self.consume_countdown_requests(vec![CountdownRequest::from_event(&event)]);
                    }
                    Ok(None) => {
                        log::warn!(
                            "Search dialog requested countdown for missing event {}",
                            event_id
                        );
                    }
                    Err(err) => {
                        log::error!(
                            "Failed to load event {} for countdown from search dialog: {}",
                            event_id,
                            err
                        );
                    }
                }
                self.state.show_search_dialog = false;
            }
            SearchDialogAction::Close => {
                self.state.show_search_dialog = false;
            }
        }
    }

    fn render_export_range_dialog(&mut self, ctx: &egui::Context) {
        if !self.state.show_export_range_dialog {
            return;
        }

        let result = render_export_range_dialog(ctx, &mut self.state.export_dialog_state);

        match result {
            ExportDialogResult::None => {}
            ExportDialogResult::Cancelled => {
                self.state.show_export_range_dialog = false;
                self.state.export_dialog_state.reset();
            }
            ExportDialogResult::Export { start, end } => {
                self.state.show_export_range_dialog = false;
                self.export_events_in_range(start, end);
                self.state.export_dialog_state.reset();
            }
        }
    }

    fn render_template_manager_dialog(&mut self, ctx: &egui::Context) {
        render_template_manager_dialog(
            ctx,
            &mut self.state.template_manager_state,
            self.context.database(),
            &self.settings,
        );
    }

    fn render_category_manager_dialog(&mut self, ctx: &egui::Context) {
        let response = render_category_manager_dialog(
            ctx,
            &mut self.state.category_manager_state,
            self.context.database(),
        );

        if response.categories_changed {
            // Categories were modified - could refresh event display if needed
            log::info!("Categories changed");
        }
    }

    fn render_countdown_category_manager_dialog(&mut self, ctx: &egui::Context) {
        let response = render_countdown_category_manager_dialog(
            ctx,
            &mut self.state.countdown_category_manager_state,
            self.context.countdown_service_mut(),
        );

        if response.categories_changed {
            log::info!("Countdown categories changed — will persist on next save cycle");
        }
    }

    fn render_countdown_template_manager_dialog(&mut self, ctx: &egui::Context) {
        let response = render_countdown_template_manager_dialog(
            ctx,
            &mut self.state.countdown_template_manager_state,
            self.context.countdown_service_mut(),
        );

        if response.templates_changed {
            log::info!("Countdown templates changed — will persist on next save cycle");
        }
    }
}
