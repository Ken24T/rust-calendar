//! Week and Work Week differ in the dates they display and the identity of
//! an in-progress gesture. The date strip, ribbon and grid share one layout.
use super::event_gesture::GestureFrame;
use super::palette::{DayStripPalette, TimeGridPalette};
use super::ribbon::{split_events, RibbonSegment};
use super::slot_interactions::SlotInteractions;
use super::time_grid::render_time_grid;
use super::week_columns::WeekColumns;
use super::week_shared::{get_week_start, render_ribbon_event, EventInteractionResult};
use super::{
    event_display_end_date, filter_events_by_category, filter_events_by_sync_scope,
    load_read_only_synced_event_ids, AutoFocusRequest, CountdownRequest,
};
use crate::models::{event::Event, settings::Settings};
use crate::services::database::Database;
use crate::ui_egui::{drag::DragView, theme::CalendarTheme};
use chrono::{Datelike, Duration, NaiveDate, NaiveTime};
use egui::{Align, Frame, Layout, Margin, Stroke, Ui, Vec2};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WeekKind {
    Full,
    Work,
}

impl WeekKind {
    /// Filter the week containing the selection, keeping calendar order.
    /// A Wednesday start can put Friday and the following Monday side by side.
    pub fn dates(
        self,
        selected: NaiveDate,
        settings: &Settings,
    ) -> impl DoubleEndedIterator<Item = NaiveDate> {
        let start = get_week_start(selected, settings.first_day_of_week);
        // Preserve the Monday fallback and wrapped ranges for older settings.
        let weekday = |day| if day <= 6 { day } else { 1 };
        let first = weekday(settings.first_day_of_work_week);
        let last = weekday(settings.last_day_of_work_week);
        (0..7)
            .map(move |i| start + Duration::days(i))
            .filter(move |date| {
                if self == Self::Full {
                    return true;
                }
                let day = date.weekday().num_days_from_sunday() as u8;
                if first <= last {
                    (first..=last).contains(&day)
                } else {
                    day >= first || day <= last
                }
            })
    }
}

/// A single frame borrows the controls it can update. Gesture state stays
/// scoped to the selected week type and date.
pub(crate) struct WeekView<'a> {
    pub kind: WeekKind,
    pub date: NaiveDate,
    pub database: &'static Database,
    pub settings: &'a Settings,
    pub theme: &'a CalendarTheme,
    pub show_ribbon: bool,
    pub category_filter: Option<&'a str>,
    pub synced_only: bool,
    pub synced_source_id: Option<i64>,
    pub show_event_dialog: &'a mut bool,
    pub event_dialog_date: &'a mut Option<NaiveDate>,
    pub event_dialog_time: &'a mut Option<NaiveTime>,
    pub event_dialog_recurrence: &'a mut Option<String>,
    pub countdown_requests: &'a mut Vec<CountdownRequest>,
    pub active_countdown_events: &'a HashSet<i64>,
    pub focus_request: &'a mut Option<AutoFocusRequest>,
}

impl WeekView<'_> {
    pub fn show(mut self, ui: &mut Ui, events: Vec<Event>) -> EventInteractionResult {
        let dates: Vec<_> = self.kind.dates(self.date, self.settings).collect();
        let Some(columns) = WeekColumns::new(ui.available_width(), &dates) else {
            return EventInteractionResult::default();
        };
        let events = filter_events_by_category(events, self.category_filter);
        let events = filter_events_by_sync_scope(
            events,
            self.database,
            self.synced_only,
            self.synced_source_id,
        );
        let (ribbon, timed) = split_events(events, self.show_ribbon);
        let read_only = load_read_only_synced_event_ids(ui.ctx(), self.database, None);
        let view = match self.kind {
            WeekKind::Full => DragView::Week,
            WeekKind::Work => DragView::WorkWeek,
        };
        let mut gesture = GestureFrame::begin(ui.ctx(), view, self.date);
        let mut result = EventInteractionResult::default();
        let palette = DayStripPalette::from_theme(self.theme);
        let strip = Frame::none()
            .fill(palette.strip_bg)
            .rounding(10.0)
            .stroke(Stroke::new(1.0_f32, palette.strip_border))
            .inner_margin(Margin::symmetric(0.0, 10.0))
            .show(ui, |ui| {
                columns.header(ui, self.settings, &palette);
                if self.show_ribbon && !ribbon.is_empty() {
                    result.merge(self.render_ribbon(
                        ui,
                        &columns,
                        &ribbon,
                        &mut gesture,
                        &read_only,
                    ));
                }
            })
            .response
            .rect;
        ui.painter().hline(
            strip.x_range(),
            strip.bottom(),
            Stroke::new(1.0_f32, palette.accent),
        );
        ui.add_space(8.0);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut interactions = SlotInteractions {
                    gesture: &mut gesture,
                    database: self.database,
                    read_only: &read_only,
                    show_event_dialog: self.show_event_dialog,
                    event_dialog_date: self.event_dialog_date,
                    event_dialog_time: self.event_dialog_time,
                    event_dialog_recurrence: self.event_dialog_recurrence,
                    countdown_requests: self.countdown_requests,
                    active_countdown_events: self.active_countdown_events,
                    focus_request: self.focus_request,
                };
                result.merge(render_time_grid(
                    ui,
                    &columns,
                    &timed,
                    &TimeGridPalette::from_theme(self.theme),
                    self.kind == WeekKind::Full,
                    &mut interactions,
                ));
                result.event_drop = gesture.finish(ui);
            });
        result
    }

    fn render_ribbon(
        &mut self,
        ui: &mut Ui,
        columns: &WeekColumns<'_>,
        events: &[Event],
        gesture: &mut GestureFrame,
        read_only: &HashSet<i64>,
    ) -> EventInteractionResult {
        const LANE_HEIGHT: f32 = 18.0;
        let lanes = ribbon_lanes(columns.dates, events);
        if lanes.is_empty() {
            return EventInteractionResult::default();
        }
        ui.add_space(2.0);
        let height = LANE_HEIGHT * lanes.len() as f32;
        let cell_size = Vec2::new(columns.width, LANE_HEIGHT);
        let mut result = EventInteractionResult::default();
        columns.row(ui, height, |ui, index, date| {
            let column = ui.allocate_ui_with_layout(
                Vec2::new(columns.width, height),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for lane in &lanes {
                        ui.allocate_ui_with_layout(
                            cell_size,
                            Layout::left_to_right(Align::Min),
                            |ui| {
                                // Empty cells are also resize targets. Reserve their full area.
                                ui.set_min_size(cell_size);
                                if let Some(event) = lane[index] {
                                    result.merge(render_ribbon_event(
                                        ui,
                                        RibbonSegment {
                                            event,
                                            column: Some(date),
                                            time_format: &self.settings.time_format,
                                        },
                                        self.countdown_requests,
                                        self.active_countdown_events,
                                        gesture,
                                        read_only,
                                    ));
                                }
                            },
                        );
                    }
                },
            );
            gesture.ribbon(ui, column.response.rect, date);
        });
        result
    }
}

/// Pack ribbon bars into visible columns. An overlap on a hidden weekend
/// leaves both bars free to use the same row. Midnight ends are exclusive.
pub(super) fn ribbon_lanes<'a>(
    dates: &[NaiveDate],
    events: &'a [Event],
) -> Vec<Vec<Option<&'a Event>>> {
    let mut bars = Vec::new();
    for event in events {
        let start = event.start.date_naive();
        let end = event_display_end_date(event);
        let first = dates.partition_point(|&date| date < start);
        let after = dates.partition_point(|&date| date <= end);
        if first < after {
            bars.push((start, std::cmp::Reverse(end), first..after, event));
        }
    }
    // Keep the existing order: earliest start, longest span, then title.
    bars.sort_by_key(|&(start, end, _, event)| (start, end, &event.title));
    let mut lanes: Vec<Vec<Option<&Event>>> = Vec::new();
    for (_, _, covered, event) in bars {
        let free = lanes
            .iter_mut()
            .find(|row| row[covered.clone()].iter().all(Option::is_none));
        if let Some(row) = free {
            row[covered].fill(Some(event));
        } else {
            let mut row = vec![None; dates.len()];
            row[covered].fill(Some(event));
            lanes.push(row);
        }
    }
    lanes
}
