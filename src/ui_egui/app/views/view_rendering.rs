//! Individual view rendering methods for `CalendarApp`.
//!
//! Contains the per-view render methods (`render_day_view`, `render_week_view`,
//! `render_workweek_view`, `render_month_view`), the shared
//! `handle_timed_view_result` helper, and `handle_delete_confirm_request`.

use super::super::confirm::ConfirmAction;
use super::super::state::ViewType;
use super::super::CalendarApp;
use crate::services::event::EventService;
use crate::ui_egui::commands::Command;
use crate::ui_egui::views::day_view::DayView;
use crate::ui_egui::views::month_view::{MonthView, MonthViewAction};
use crate::ui_egui::views::week_shared::{DeleteConfirmRequest, EventInteractionResult};
use crate::ui_egui::views::week_view::WeekView;
use crate::ui_egui::views::workweek_view::WorkWeekView;
use crate::ui_egui::views::{AutoFocusRequest, CountdownRequest};
use std::collections::HashSet;

impl CalendarApp {
    /// Handle a delete confirmation request from a view
    pub(in crate::ui_egui::app) fn handle_delete_confirm_request(
        &mut self,
        request: DeleteConfirmRequest,
    ) {
        if self.is_read_only_synced_event_id(request.event_id) {
            self.notify_synced_event_read_only_for(request.event_id);
            return;
        }

        let event_id = request.event_id;
        let Ok(Some(event)) = self.context.event_service().get(event_id) else {
            self.toast_manager
                .error("Unable to load the event for deletion.");
            return;
        };
        if event.title != request.event_title {
            self.toast_manager
                .warning("This event has changed. Review it before deleting it.");
            return;
        }
        let expected = Box::new(event);
        let action = if request.occurrence_only {
            let Some(occurrence_date) = request.occurrence_date else {
                self.toast_manager.error("Select the occurrence to delete.");
                return;
            };
            ConfirmAction::DeleteEventOccurrence {
                event_id,
                expected,
                occurrence_date,
            }
        } else {
            ConfirmAction::DeleteEvent { event_id, expected }
        };
        self.confirm_dialog.request(action);
    }

    /// Handle the common result fields returned by day, week, and workweek views.
    fn handle_timed_view_result(&mut self, view_result: EventInteractionResult) {
        if let Some(occurrence_event) = view_result.occurrence_to_edit {
            if let Some(event_id) = occurrence_event.id {
                if self.is_read_only_synced_event_id(event_id) {
                    self.notify_synced_event_read_only_for(event_id);
                } else {
                    self.open_event_dialog_for_occurrence(occurrence_event);
                }
            }
        }

        // Handle clicked event - open edit dialog
        if let Some(clicked_event) = view_result.event_to_edit {
            if let Some(event_id) = clicked_event.id {
                if self.is_read_only_synced_event_id(event_id) {
                    self.notify_synced_event_read_only_for(event_id);
                } else {
                    self.event_to_edit = Some(event_id);
                    self.show_event_dialog = true;
                }
            }
        }

        // Handle delete confirmation request
        if let Some(request) = view_result.delete_confirm_request {
            self.handle_delete_confirm_request(request);
        }

        // Handle template selection from context menu
        if let Some((template_id, date, time)) = view_result.template_selection {
            self.create_event_from_template_with_date(template_id, date, time);
        }

        // Handle deleted events - remove countdown cards (legacy path)
        for event_id in view_result.deleted_event_ids {
            self.context
                .countdown_service_mut()
                .remove_cards_for_event(event_id);
        }

        // Use the same guarded write and countdown update as Redo. Only a
        // successful commit should add history or clear the existing Redo stack.
        if let Some(drop) = view_result.event_drop {
            let command = match drop {
                Ok(command) => command,
                Err(reason) => {
                    self.toast_manager.warning(reason);
                    return;
                }
            };
            let events = EventService::new(self.context.database().connection());
            let cards = self.context.countdown_service_mut();
            match command.apply(&events, Some(cards), false) {
                Ok(()) => self.undo_manager.push(command),
                Err(error) => self
                    .toast_manager
                    .error(format!("Could not change the event. {error}")),
            }
        }
    }

    pub(super) fn render_day_view(
        &mut self,
        ui: &mut egui::Ui,
        countdown_requests: &mut Vec<CountdownRequest>,
        active_countdown_events: &HashSet<i64>,
        focus_request: &mut Option<AutoFocusRequest>,
        synced_source_id: Option<i64>,
    ) {
        let events = self.visible_events();
        let view_result = DayView::show(
            ui,
            &mut self.current_date,
            self.context.database(),
            events,
            &self.settings,
            &self.active_theme,
            &mut self.show_event_dialog,
            &mut self.event_dialog_date,
            &mut self.event_dialog_time,
            &mut self.event_dialog_recurrence,
            countdown_requests,
            active_countdown_events,
            focus_request,
            self.active_category_filter.as_deref(),
            self.show_synced_events_only,
            synced_source_id,
        );

        self.handle_timed_view_result(view_result);
    }

    pub(super) fn render_week_view(
        &mut self,
        ui: &mut egui::Ui,
        countdown_requests: &mut Vec<CountdownRequest>,
        active_countdown_events: &HashSet<i64>,
        show_ribbon: bool,
        focus_request: &mut Option<AutoFocusRequest>,
        synced_source_id: Option<i64>,
    ) {
        let events = self.visible_events();
        let view_result = WeekView::show(
            ui,
            &mut self.current_date,
            self.context.database(),
            events,
            &self.settings,
            &self.active_theme,
            &mut self.show_event_dialog,
            &mut self.event_dialog_date,
            &mut self.event_dialog_time,
            &mut self.event_dialog_recurrence,
            countdown_requests,
            active_countdown_events,
            show_ribbon,
            focus_request,
            self.active_category_filter.as_deref(),
            self.show_synced_events_only,
            synced_source_id,
        );

        self.handle_timed_view_result(view_result);
    }

    pub(super) fn render_workweek_view(
        &mut self,
        ui: &mut egui::Ui,
        countdown_requests: &mut Vec<CountdownRequest>,
        active_countdown_events: &HashSet<i64>,
        focus_request: &mut Option<AutoFocusRequest>,
        synced_source_id: Option<i64>,
    ) {
        let events = self.visible_events();
        let view_result = WorkWeekView::show(
            ui,
            &mut self.current_date,
            self.context.database(),
            events,
            &self.settings,
            &self.active_theme,
            &mut self.show_event_dialog,
            &mut self.event_dialog_date,
            &mut self.event_dialog_time,
            &mut self.event_dialog_recurrence,
            countdown_requests,
            active_countdown_events,
            self.show_ribbon,
            focus_request,
            self.active_category_filter.as_deref(),
            self.show_synced_events_only,
            synced_source_id,
        );

        self.handle_timed_view_result(view_result);
    }

    pub(super) fn render_month_view(
        &mut self,
        ui: &mut egui::Ui,
        countdown_requests: &mut Vec<CountdownRequest>,
        active_countdown_events: &HashSet<i64>,
        synced_source_id: Option<i64>,
    ) {
        let events = self.visible_events();
        let result = MonthView::show(
            ui,
            &mut self.current_date,
            self.context.database(),
            events,
            &self.settings,
            &self.active_theme,
            &mut self.show_event_dialog,
            &mut self.event_dialog_date,
            &mut self.event_dialog_recurrence,
            &mut self.event_to_edit,
            countdown_requests,
            active_countdown_events,
            self.active_category_filter.as_deref(),
            self.show_synced_events_only,
            synced_source_id,
        );

        if let Some(occurrence_event) = result.occurrence_to_edit {
            if let Some(event_id) = occurrence_event.id {
                if self.is_read_only_synced_event_id(event_id) {
                    self.notify_synced_event_read_only_for(event_id);
                } else {
                    self.open_event_dialog_for_occurrence(occurrence_event);
                }
            }
        }

        // Handle month view actions
        match result.action {
            MonthViewAction::SwitchToDayView(date) => {
                self.current_date = date;
                self.current_view = ViewType::Day;
            }
            MonthViewAction::SwitchToDefaultView(date) => {
                self.current_date = date;
                // Parse the default view from settings
                self.current_view = match self.settings.current_view.as_str() {
                    "Day" => ViewType::Day,
                    "Week" => ViewType::Week,
                    "WorkWeek" => ViewType::WorkWeek,
                    "Month" => ViewType::Day, // If already in Month, go to Day
                    _ => ViewType::Day,       // Default fallback
                };
            }
            MonthViewAction::CreateFromTemplate(template_id, date) => {
                self.create_event_from_template_with_date(template_id, date, None);
            }
            MonthViewAction::None => {}
        }

        // Handle delete confirmation request
        if let Some(request) = result.delete_confirm_request {
            self.handle_delete_confirm_request(request);
        }
    }
}
