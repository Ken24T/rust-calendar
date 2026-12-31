use chrono::{Local, NaiveDate, NaiveTime, Timelike};
use egui::{Color32, Margin, Stroke};
use std::collections::HashSet;

use super::event_gesture::GestureFrame;
use super::palette::{DayStripPalette, TimeGridPalette};
use super::ribbon::{split_events, RibbonSegment};
use super::slot_interactions::SlotInteractions;
use super::time_grid::render_time_rows;
use super::week_shared::{render_ribbon_event, EventInteractionResult, TIME_LABEL_WIDTH};
use super::{
    filter_events_by_category, filter_events_by_sync_scope, load_read_only_synced_event_ids,
    AutoFocusRequest, CountdownRequest,
};

use crate::models::event::Event;
use crate::models::settings::Settings;
use crate::services::database::Database;
use crate::ui_egui::drag::DragView;
use crate::ui_egui::theme::CalendarTheme;

pub struct DayView;

impl DayView {
    pub(super) const SLOT_HEIGHT: f32 = 40.0;

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        ui: &mut egui::Ui,
        current_date: &mut NaiveDate,
        database: &'static Database,
        events: Vec<Event>,
        settings: &Settings,
        theme: &CalendarTheme,
        show_event_dialog: &mut bool,
        event_dialog_date: &mut Option<NaiveDate>,
        event_dialog_time: &mut Option<NaiveTime>,
        event_dialog_recurrence: &mut Option<String>,
        countdown_requests: &mut Vec<CountdownRequest>,
        active_countdown_events: &HashSet<i64>,
        focus_request: &mut Option<AutoFocusRequest>,
        category_filter: Option<&str>,
        synced_only: bool,
        synced_source_id: Option<i64>,
    ) -> EventInteractionResult {
        let mut result = EventInteractionResult::default();
        let today = Local::now().date_naive();
        let is_today = *current_date == today;
        let day_strip_palette = DayStripPalette::from_theme(theme);
        let time_palette = TimeGridPalette::from_theme(theme);

        // Get events for this day
        let events = filter_events_by_category(events, category_filter);
        let events = filter_events_by_sync_scope(events, database, synced_only, synced_source_id);
        let (ribbon, timed) = split_events(events, settings.show_ribbon);
        let synced_event_ids = load_read_only_synced_event_ids(ui.ctx(), database, None);
        let mut gesture = GestureFrame::begin(ui.ctx(), DragView::Day, *current_date);

        // Day header
        let day_name = current_date.format("%A").to_string();
        let date_label = current_date.format("%B %d, %Y").to_string();
        let header_frame = egui::Frame::none()
            .fill(day_strip_palette.header_bg)
            .rounding(egui::Rounding::same(12.0))
            .stroke(Stroke::new(1.0_f32, day_strip_palette.strip_border))
            .inner_margin(Margin::symmetric(16.0, 12.0));

        let header_response = header_frame.show(ui, |strip_ui| {
            strip_ui.horizontal(|row_ui| {
                row_ui.vertical(|text_ui| {
                    let heading_color = if is_today {
                        theme.accent_text(day_strip_palette.header_bg)
                    } else {
                        day_strip_palette.header_text
                    };

                    text_ui.label(
                        egui::RichText::new(&day_name)
                            .size(24.0)
                            .color(heading_color)
                            .strong(),
                    );
                    text_ui.label(
                        egui::RichText::new(&date_label)
                            .size(14.0)
                            .color(day_strip_palette.header_text),
                    );
                });

                let remaining_width = row_ui.available_width();
                row_ui.with_layout(
                    egui::Layout::right_to_left(egui::Align::Center),
                    |today_ui| {
                        today_ui.set_width(remaining_width);
                        if is_today {
                            egui::Frame::none()
                                .fill(day_strip_palette.accent)
                                .rounding(egui::Rounding::same(10.0))
                                .inner_margin(Margin::symmetric(12.0, 6.0))
                                .show(today_ui, |badge_ui| {
                                    badge_ui.label(
                                        egui::RichText::new("Today")
                                            .color(day_strip_palette.on_accent)
                                            .size(12.0)
                                            .strong(),
                                    );
                                });
                        }
                    },
                );
            });
        });

        let header_rect = header_response.response.rect;
        ui.painter().hline(
            header_rect.x_range(),
            header_rect.bottom(),
            Stroke::new(1.0_f32, day_strip_palette.accent),
        );

        ui.add_space(8.0);

        if settings.show_ribbon && !ribbon.is_empty() {
            let heading = if ribbon.iter().all(|event| event.all_day) {
                "All day"
            } else {
                "Events"
            };
            Self::show_ribbon(ui, *current_date, heading, |ui| {
                for event in &ribbon {
                    // Day has no adjacent date columns to resize into.
                    let interaction = render_ribbon_event(
                        ui,
                        RibbonSegment {
                            event,
                            column: None,
                            time_format: &settings.time_format,
                        },
                        countdown_requests,
                        active_countdown_events,
                        &mut gesture,
                        &synced_event_ids,
                    );
                    result.merge(interaction);
                }
            });
        }

        // Scrollable time slots
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut interactions = SlotInteractions {
                    gesture: &mut gesture,
                    database,
                    read_only: &synced_event_ids,
                    show_event_dialog,
                    event_dialog_date,
                    event_dialog_time,
                    event_dialog_recurrence,
                    countdown_requests,
                    active_countdown_events,
                    focus_request,
                };
                result.merge(Self::render_time_slots(
                    ui,
                    *current_date,
                    &timed,
                    &time_palette,
                    &mut interactions,
                ));
                result.event_drop = gesture.finish(ui);
            });
        result
    }

    /// Keep the ribbon above the grid and scroll it separately on busy days.
    fn show_ribbon(
        ui: &mut egui::Ui,
        date: NaiveDate,
        heading: &str,
        rows: impl FnOnce(&mut egui::Ui),
    ) {
        let max_height = (ui.available_height() / 3.0).max(22.0);
        ui.horizontal_top(|ui| {
            ui.add_sized(
                [TIME_LABEL_WIDTH, 20.0],
                egui::Label::new(egui::RichText::new(heading).small().strong()),
            );
            ui.vertical(|ui| {
                egui::ScrollArea::vertical()
                    .id_source(("day_all_day_ribbon", date))
                    .max_height(max_height)
                    .min_scrolled_height(20.0)
                    .auto_shrink([false, true])
                    .show(ui, rows);
            });
        });
    }

    fn render_time_slots(
        ui: &mut egui::Ui,
        date: NaiveDate,
        events: &[Event],
        palette: &TimeGridPalette,
        interactions: &mut SlotInteractions<'_>,
    ) -> EventInteractionResult {
        let mut result = EventInteractionResult::default();

        render_time_rows(
            ui,
            Self::SLOT_HEIGHT,
            interactions,
            |ui, time, interactions| {
                let slot = super::time_slots::TimeSlot::new(date, time);
                result.merge(Self::render_time_slot(
                    ui,
                    slot,
                    events,
                    palette,
                    interactions,
                ));
            },
        );

        // Draw current time indicator if viewing today
        let now = Local::now();
        let now_date = now.date_naive();
        let now_time = now.time();

        if date == now_date {
            // Calculate Y position based on time
            const SLOTS_PER_HOUR: f32 = 4.0;

            let hours_since_midnight = now_time.hour() as f32 + (now_time.minute() as f32 / 60.0);
            let relative_y = hours_since_midnight * SLOTS_PER_HOUR * Self::SLOT_HEIGHT;

            // Get the UI's current position to calculate absolute coordinates
            let ui_top = ui.min_rect().top();
            let y_position = ui_top + relative_y;

            // Calculate X position across the full width
            let ui_left = ui.min_rect().left();
            let ui_right = ui.min_rect().right();
            let x_start = ui_left + 50.0; // After time labels
            let x_end = ui_right;

            // Draw the indicator line
            let painter = ui.painter();
            let line_color = Color32::from_rgb(255, 100, 100); // Red indicator
            let circle_center = egui::pos2(ui_left + 46.0, y_position);

            // Draw a small circle at the start
            painter.circle_filled(circle_center, 3.0, line_color);

            // Draw the horizontal line
            painter.line_segment(
                [
                    egui::pos2(x_start, y_position),
                    egui::pos2(x_end, y_position),
                ],
                egui::Stroke::new(2.0_f32, line_color),
            );
        }

        result
    }
}
