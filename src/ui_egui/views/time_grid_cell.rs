//! Week and Work Week grid lines, backgrounds and appointment bars.
use chrono::{Datelike, Local, Timelike};
use egui::{Color32, CursorIcon, Pos2, Sense, Stroke, Vec2};

use super::event_rendering::{render_event_continuation, render_event_in_cell};
use super::palette::TimeGridPalette;
use super::slot_interactions::SlotInteractions;
use super::time_grid_context_menu::render_time_cell_context_menu;
use super::time_slots::TimeSlot;
use super::week_shared::{EventInteractionResult, SLOT_HEIGHT};
use super::{event_time_segment_for_date, is_synced_event};
use crate::models::event::Event;

pub(super) fn render_time_cell(
    ui: &mut egui::Ui,
    col_width: f32,
    slot: TimeSlot,
    events: &[Event],
    palette: &TimeGridPalette,
    check_weekend: bool,
    interactions: &mut SlotInteractions<'_>,
) -> EventInteractionResult {
    let is_hour_start = slot.start.minute() == 0;
    let date = slot.start.date();
    let time = slot.start.time();
    let slot_end = slot.end_time();
    let mut result = EventInteractionResult::default();
    let today = Local::now().date_naive();
    let is_today = date == today;
    let is_weekend = check_weekend
        && (date.weekday().num_days_from_sunday() == 0
            || date.weekday().num_days_from_sunday() == 6);

    let desired_size = Vec2::new(col_width, SLOT_HEIGHT);
    let drag_sense = Sense::click_and_drag().union(Sense::hover());
    let (rect, response) = ui.allocate_exact_size(desired_size, drag_sense);

    // Check if this slot contains the current time (only for today)
    let now = Local::now().time();
    let is_current_time_slot = is_today && now >= time && now < slot_end;

    // Background color selection with current time highlight
    let base_bg = if is_today {
        palette.today_bg
    } else if is_weekend {
        palette.weekend_bg
    } else {
        palette.regular_bg
    };

    let bg_color = if is_current_time_slot {
        // Blend with a soft highlight color (light blue/cyan tint)
        Color32::from_rgb(
            ((base_bg.r() as u16 * 230 + 100 * 25) / 255) as u8,
            ((base_bg.g() as u16 * 230 + 180 * 25) / 255) as u8,
            ((base_bg.b() as u16 * 230 + 255 * 25) / 255) as u8,
        )
    } else {
        base_bg
    };
    ui.painter().rect_filled(rect, 0.0, bg_color);

    // Horizontal grid line
    let line_color = if is_hour_start {
        palette.hour_line
    } else {
        palette.slot_line
    };
    ui.painter().line_segment(
        [
            Pos2::new(rect.left(), rect.top()),
            Pos2::new(rect.right(), rect.top()),
        ],
        Stroke::new(1.0_f32, line_color),
    );

    // Vertical grid line
    ui.painter().line_segment(
        [
            Pos2::new(rect.right(), rect.top()),
            Pos2::new(rect.right(), rect.bottom()),
        ],
        Stroke::new(1.0_f32, palette.divider),
    );

    // Hover effect with cursor change
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, palette.hover_overlay);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let (starting, continuing) = slot.events(events);
    let mut bars = Vec::with_capacity(starting.len() + continuing.len());
    let continues = |event: &Event| {
        event_time_segment_for_date(event, date).is_some_and(|(_, end)| end > slot.end)
    };
    for event in continuing {
        let bounds = render_event_continuation(ui, rect, event, continues(event));
        bars.push((bounds, event));
    }
    for event in starting {
        let has_countdown = event
            .id
            .is_some_and(|id| interactions.active_countdown_events.contains(&id));
        let bounds = render_event_in_cell(
            ui,
            rect,
            event,
            has_countdown,
            is_synced_event(event.id, interactions.read_only),
            continues(event),
        );
        bars.push((bounds, event));
    }

    let hit = interactions.handle(ui, &response, slot, &bars, &mut result);
    let only = match bars.as_slice() {
        [(_, event)] => Some(*event),
        _ => None,
    };
    render_time_cell_context_menu(
        ui,
        &response,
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
    result
}
