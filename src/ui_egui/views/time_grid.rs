//! Time rows shared by Day, Week and Work Week, and the week column painter.

use chrono::{Local, NaiveTime, Timelike};
use egui::{Align2, Color32, FontId};

use super::palette::TimeGridPalette;
use super::slot_interactions::SlotInteractions;
use super::time_grid_cell::render_time_cell;
use super::week_columns::WeekColumns;
use super::week_shared::{EventInteractionResult, SLOT_HEIGHT, SLOT_INTERVAL};

use crate::models::event::Event;

/// Each row occupies one horizontal layout, even when its cells are off screen.
pub(super) fn render_time_rows(
    ui: &mut egui::Ui,
    height: f32,
    interactions: &mut SlotInteractions<'_>,
    mut row: impl FnMut(&mut egui::Ui, NaiveTime, &mut SlotInteractions<'_>),
) {
    ui.spacing_mut().item_spacing.y = 0.0;
    // Focus can target any time. A drag or popup can still own a scrolled-away cell.
    let render_all = interactions.focus_request.is_some()
        || interactions.gesture.dragging()
        || ui.memory(|memory| memory.any_popup_open());
    // Keep one extra row at either edge for labels and strokes crossing a boundary.
    let clip = ui.clip_rect().expand(height);
    for minute in (0..24 * 60).step_by(SLOT_INTERVAL as usize) {
        let top = ui.next_widget_position().y;
        if !render_all && (top + height < clip.top() || top > clip.bottom()) {
            // Reserve the same height and one auto ID as ui.horizontal. This keeps
            // the scroll range and the identities of subsequent cells stable.
            ui.allocate_space(egui::vec2(0.0, height));
            continue;
        }
        let time = NaiveTime::from_num_seconds_from_midnight_opt(minute * 60, 0).unwrap();
        row(ui, time, interactions);
    }
}

/// Draw the current time indicator line across a day column.
fn draw_current_time_indicator(ui: &mut egui::Ui, columns: &WeekColumns<'_>) {
    let now = Local::now();
    let now_date = now.date_naive();
    let now_time = now.time();

    if let Some(offset) = columns.offset_for(now_date) {
        // Calculate Y position based on time
        // Each hour has 4 slots (15 minutes each), each slot is SLOT_HEIGHT pixels
        const SLOTS_PER_HOUR: f32 = 4.0;

        let hours_since_midnight = now_time.hour() as f32 + (now_time.minute() as f32 / 60.0);
        let relative_y = hours_since_midnight * SLOTS_PER_HOUR * SLOT_HEIGHT;

        let ui_top = ui.min_rect().top();
        let y_position = ui_top + relative_y;

        let x_start = ui.min_rect().left() + offset;
        let x_end = x_start + columns.width;

        let painter = ui.painter();
        let line_color = Color32::from_rgb(255, 100, 100);
        let circle_center = egui::pos2(x_start - 4.0, y_position);

        painter.circle_filled(circle_center, 3.0, line_color);
        painter.line_segment(
            [
                egui::pos2(x_start, y_position),
                egui::pos2(x_end, y_position),
            ],
            egui::Stroke::new(2.0_f32, line_color),
        );
    }
}

/// Render the full time grid for a set of dates.
pub(super) fn render_time_grid(
    ui: &mut egui::Ui,
    columns: &WeekColumns<'_>,
    events: &[Event],
    palette: &TimeGridPalette,
    check_weekend: bool,
    interactions: &mut SlotInteractions<'_>,
) -> EventInteractionResult {
    let mut result = EventInteractionResult::default();

    render_time_rows(ui, SLOT_HEIGHT, interactions, |ui, time, interactions| {
        let gutter = columns.row(ui, SLOT_HEIGHT, |ui, _, date| {
            let slot = super::time_slots::TimeSlot::new(date, time);
            result.merge(render_time_cell(
                ui,
                columns.width,
                slot,
                events,
                palette,
                check_weekend,
                interactions,
            ));
        });
        ui.painter().rect_filled(gutter, 0.0, palette.gutter_bg);
        if time.minute() == 0 {
            ui.painter().text(
                gutter.right_center() - egui::vec2(5.0, 0.0),
                Align2::RIGHT_CENTER,
                format!("{:02}:00", time.hour()),
                FontId::proportional(12.0),
                palette.hour_text,
            );
        }
    });

    draw_current_time_indicator(ui, columns);
    result
}
