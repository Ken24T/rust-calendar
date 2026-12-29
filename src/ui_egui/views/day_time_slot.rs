//! Day view time label, background and event bars.
use chrono::{Local, Timelike};
use egui::{Color32, CursorIcon, Pos2, Sense, Stroke, Vec2};

use super::day_context_menu::render_slot_context_menu;
use super::day_event_rendering;
use super::day_view::DayView;
use super::is_synced_event;
use super::palette::TimeGridPalette;
use super::slot_interactions::SlotInteractions;
use super::time_slots::TimeSlot;
use super::week_shared::EventInteractionResult;
use crate::models::event::Event;

impl DayView {
    pub(super) fn render_time_slot(
        ui: &mut egui::Ui,
        slot: TimeSlot,
        events: &[Event],
        palette: &TimeGridPalette,
        interactions: &mut SlotInteractions<'_>,
    ) -> EventInteractionResult {
        let hour = slot.start.hour();
        let is_hour_start = slot.start.minute() == 0;
        let date = slot.start.date();
        let time = slot.start.time();
        let slot_end = slot.end_time();
        let mut result = EventInteractionResult::default();

        ui.horizontal(|ui| {
            // Time label with fixed width (only on hour starts)
            ui.allocate_ui_with_layout(
                Vec2::new(50.0, Self::SLOT_HEIGHT),
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if is_hour_start {
                        let time_str = format!("{:02}:00", hour);
                        ui.add_space(5.0);
                        ui.label(
                            egui::RichText::new(time_str)
                                .size(12.0)
                                .color(Color32::GRAY),
                        );
                    }
                },
            );

            // Time slot area
            let desired_size = Vec2::new(ui.available_width(), Self::SLOT_HEIGHT);
            let drag_sense = Sense::click_and_drag().union(Sense::hover());
            let (rect, response) = ui.allocate_exact_size(desired_size, drag_sense);

            let hour_bg = palette.hour_bg;
            let regular_bg = palette.regular_bg;
            let hour_line_color = palette.hour_line;
            let slot_line_color = palette.slot_line;
            let hover_overlay = palette.hover_overlay;

            // Check if this slot contains the current time (only for today)
            let today = Local::now().date_naive();
            let now = Local::now().time();
            let is_current_time_slot = date == today && now >= time && now < slot_end;

            // Background - highlight current time slot with a subtle tint
            let bg_color = if is_current_time_slot {
                let highlight = Color32::from_rgba_unmultiplied(100, 180, 255, 25);
                let base = if is_hour_start { hour_bg } else { regular_bg };
                Color32::from_rgb(
                    ((base.r() as u16 * 230 + highlight.r() as u16 * 25) / 255) as u8,
                    ((base.g() as u16 * 230 + highlight.g() as u16 * 25) / 255) as u8,
                    ((base.b() as u16 * 230 + highlight.b() as u16 * 25) / 255) as u8,
                )
            } else if is_hour_start {
                hour_bg
            } else {
                regular_bg
            };
            ui.painter().rect_filled(rect, 0.0, bg_color);

            // Horizontal grid line
            let line_color = if is_hour_start {
                hour_line_color
            } else {
                slot_line_color
            };
            ui.painter().line_segment(
                [
                    Pos2::new(rect.left(), rect.top()),
                    Pos2::new(rect.right(), rect.top()),
                ],
                Stroke::new(1.0_f32, line_color),
            );

            // Hover effect with cursor change
            if response.hovered() {
                ui.painter().rect_filled(rect, 0.0, hover_overlay);
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let (starting, continuing) = slot.events(events);
            let mut bars = Vec::with_capacity(starting.len() + continuing.len());
            for event in continuing {
                let bounds = day_event_rendering::render_event_continuation(ui, rect, event);
                bars.push((bounds, event));
            }
            for event in starting {
                let bounds = day_event_rendering::render_event_in_slot(
                    ui,
                    rect,
                    event,
                    is_synced_event(event.id, interactions.read_only),
                );
                bars.push((bounds, event));
            }

            let hit = interactions.handle(ui, &response, slot, &bars, &mut result);
            let only = match bars.as_slice() {
                [(_, event)] => Some(*event),
                _ => None,
            };
            render_slot_context_menu(
                ui,
                &response,
                rect,
                date,
                time,
                hit,
                only,
                interactions.read_only,
                interactions.countdown_requests,
                interactions.active_countdown_events,
                interactions.database,
                interactions.show_event_dialog,
                interactions.event_dialog_date,
                interactions.event_dialog_time,
                interactions.event_dialog_recurrence,
                &mut result,
            );
        });
        result
    }
}
