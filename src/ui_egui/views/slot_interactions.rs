//! Shared input handling for the two time grid painters.
use super::event_change::{editable, Action};
use super::event_gesture::GestureFrame;
use super::event_rendering::format_event_tooltip;
use super::palette::EventPalette;
use super::time_slots::TimeSlot;
use super::week_shared::{maybe_focus_slot, EventInteractionResult};
use super::{is_synced_event, AutoFocusRequest, CountdownRequest};
use crate::models::event::Event;
use crate::services::database::Database;
use crate::ui_egui::resize::{draw_handles, HandleRects};
use chrono::{Local, NaiveDate, NaiveTime};
use egui::{Rect, Response, Ui};
use std::collections::HashSet;

pub(super) struct SlotInteractions<'a> {
    pub gesture: &'a mut GestureFrame,
    pub database: &'static Database,
    pub read_only: &'a HashSet<i64>,
    pub show_event_dialog: &'a mut bool,
    pub event_dialog_date: &'a mut Option<NaiveDate>,
    pub event_dialog_time: &'a mut Option<NaiveTime>,
    pub event_dialog_recurrence: &'a mut Option<String>,
    pub countdown_requests: &'a mut Vec<CountdownRequest>,
    pub active_countdown_events: &'a HashSet<i64>,
    pub focus_request: &'a mut Option<AutoFocusRequest>,
}

impl SlotInteractions<'_> {
    pub fn handle<'a>(
        &mut self,
        ui: &mut Ui,
        response: &Response,
        slot: TimeSlot,
        bars: &[(Rect, &'a Event)],
        result: &mut EventInteractionResult,
    ) -> Option<&'a Event> {
        let date = slot.start.date();
        let time = slot.start.time();
        maybe_focus_slot(
            ui,
            response.rect,
            date,
            time,
            slot.end_time(),
            self.focus_request,
        );
        self.gesture.slot(ui, slot, response);

        // Only the uppermost painted event can own the pointer. A locked bar
        // must not expose the resize handle of an editable event underneath it.
        if !response.contains_pointer() && !response.is_pointer_button_down_on() {
            return None;
        }
        let pos = ui.input(|i| {
            if i.pointer.primary_pressed() {
                i.pointer.press_origin()
            } else {
                i.pointer.interact_pos()
            }
        })?;
        let Some(&(rect, event)) = bars.iter().rev().find(|(rect, _)| rect.contains(pos)) else {
            if response.double_clicked() {
                *self.show_event_dialog = true;
                *self.event_dialog_date = Some(date);
                *self.event_dialog_time = Some(time);
                *self.event_dialog_recurrence = None;
            }
            return None;
        };
        let read_only = is_synced_event(event.id, self.read_only);
        if response.double_clicked() && !read_only {
            result.event_to_edit = Some(event.clone());
        }
        if !self.gesture.dragging() {
            self.interact_with_bar(ui, response, slot, rect, event, read_only);
        }
        Some(event)
    }

    fn interact_with_bar(
        &mut self,
        ui: &mut Ui,
        response: &Response,
        slot: TimeSlot,
        rect: Rect,
        event: &Event,
        read_only: bool,
    ) {
        let colors = EventPalette::for_event(event, Local::now());
        if editable(event, read_only) && !colors.is_past {
            let handles = HandleRects::for_timed_event_in_slot(
                rect,
                slot.starts_in_slot(event),
                slot.ends_in_slot(event),
            );
            let edge = ui
                .input(|i| {
                    i.pointer
                        .press_origin()
                        .or_else(|| i.pointer.interact_pos())
                })
                .and_then(|p| handles.hit_test(p));
            draw_handles(ui, &handles, edge, colors.background);
            self.gesture
                .press(response, event, edge.map_or(Action::Move, Action::Resize));
            if let Some(edge) = edge {
                ui.ctx().set_cursor_icon(edge.cursor_icon());
                return;
            }
        }
        // Anchor to the cell, since a tooltip attached to the moving
        // pointer can intercept a press on the next frame.
        if response.hovered() && !response.is_pointer_button_down_on() {
            response
                .clone()
                .on_hover_text(format_event_tooltip(event, read_only));
        }
    }
}
