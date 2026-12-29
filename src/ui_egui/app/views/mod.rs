use super::state::ViewType;
use super::CalendarApp;
use crate::models::event::Event;
use crate::services::calendar_sync::CalendarSourceService;
use crate::ui_egui::views::week_view::WeekKind;
use crate::ui_egui::views::{AutoFocusRequest, CountdownCategoriesCache, CountdownRequest};
use chrono::Local;
use std::collections::HashSet;

mod date_picker;
#[cfg(test)]
mod tests;
mod view_rendering;

// Leave room for the navigation row and seven day columns, including a
// week-number gutter. Only the displayed sidebar is constrained by this.
const PANEL_MARGIN: f32 = 8.0;
pub(super) const MIN_CALENDAR_WIDTH: f32 = 450.0 + 2.0 * PANEL_MARGIN;

impl CalendarApp {
    pub(super) fn render_main_panel(
        &mut self,
        ctx: &egui::Context,
        countdown_requests: &mut Vec<CountdownRequest>,
    ) {
        let active_countdown_events: HashSet<i64> = self
            .context
            .countdown_service()
            .cards()
            .iter()
            .filter_map(|card| card.event_id)
            .collect();

        // Store countdown categories in egui per-frame data so context menus
        // can offer a category picker without threading the list everywhere.
        let categories: Vec<_> = self
            .context
            .countdown_service()
            .categories()
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::new("countdown_categories_cache"),
                CountdownCategoriesCache(categories),
            );
        });

        // Keep the inner padding in step with the sidebar's width limit.
        let panel_frame = egui::Frame::central_panel(&ctx.style())
            .outer_margin(egui::Margin::ZERO)
            .inner_margin(egui::Margin::same(PANEL_MARGIN));

        let panel = egui::CentralPanel::default().frame(panel_frame);
        let mut render_calendar = |ui: &mut egui::Ui| {
            let mut enabled_synced_sources: Vec<(i64, String)> =
                CalendarSourceService::new(self.context.database().connection())
                    .list_all()
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|source| source.enabled)
                    .filter_map(|source| source.id.map(|id| (id, source.name)))
                    .collect();
            enabled_synced_sources.sort_by_key(|source| source.1.to_lowercase());

            if self.selected_synced_source_id.is_some_and(|selected_id| {
                !enabled_synced_sources
                    .iter()
                    .any(|(source_id, _)| *source_id == selected_id)
            }) {
                self.selected_synced_source_id = None;
            }

            // Clickable heading - double-click to go to today
            let heading_text = format!(
                "{} View - {}",
                match self.current_view {
                    ViewType::Day => "Day",
                    ViewType::Week => "Week",
                    ViewType::WorkWeek => "Work Week",
                    ViewType::Month => "Month",
                },
                self.current_date.format("%B %Y")
            );
            let heading_response = ui.heading(&heading_text);
            if heading_response.double_clicked() {
                self.jump_to_today();
            }
            heading_response.on_hover_text("Double-click to go to today");

            ui.separator();

            ui.horizontal_wrapped(|ui| {
                if ui.available_width() < 480.0 {
                    ui.spacing_mut().item_spacing.x = 4.0;
                }
                // Navigation buttons with keyboard hint tooltips
                if ui.button("◀").on_hover_text("Previous (← Arrow)").clicked() {
                    self.navigate_previous();
                }
                if ui.button("Today").on_hover_text("Ctrl+T").clicked() {
                    self.jump_to_today();
                }
                if ui.button("▶").on_hover_text("Next (→ Arrow)").clicked() {
                    self.navigate_next();
                }

                ui.separator();

                // Date picker button with mini calendar popup
                if ui.button("📅").on_hover_text("Go to date...").clicked() {
                    if self.state.date_picker_state.is_open {
                        self.state.date_picker_state.close();
                    } else {
                        self.state.date_picker_state.open(self.current_date);
                    }
                }

                ui.separator();

                // View type buttons with keyboard shortcuts
                ui.label("View:");
                if ui
                    .selectable_label(self.current_view == ViewType::Day, "Day")
                    .on_hover_text("Press D")
                    .clicked()
                {
                    self.current_view = ViewType::Day;
                    self.focus_on_current_time_if_visible();
                }
                if ui
                    .selectable_label(self.current_view == ViewType::Week, "Week")
                    .on_hover_text("Press W")
                    .clicked()
                {
                    self.current_view = ViewType::Week;
                    self.focus_on_current_time_if_visible();
                }
                if ui
                    .selectable_label(self.current_view == ViewType::WorkWeek, "Work Week")
                    .on_hover_text("Press K")
                    .clicked()
                {
                    self.current_view = ViewType::WorkWeek;
                    self.focus_on_current_time_if_visible();
                }
                if ui
                    .selectable_label(self.current_view == ViewType::Month, "Month")
                    .on_hover_text("Press M")
                    .clicked()
                {
                    self.current_view = ViewType::Month;
                }

                self.render_calendar_filter(ui, &enabled_synced_sources);
            });

            ui.separator();

            let synced_source_filter = self.selected_synced_source_id;

            let mut focus_request = self.pending_focus.take();
            match self.current_view {
                ViewType::Day => self.render_day_view(
                    ui,
                    countdown_requests,
                    &active_countdown_events,
                    &mut focus_request,
                    synced_source_filter,
                ),
                ViewType::Week => self.render_week_view(
                    ui,
                    countdown_requests,
                    &active_countdown_events,
                    WeekKind::Full,
                    &mut focus_request,
                    synced_source_filter,
                ),
                ViewType::WorkWeek => self.render_week_view(
                    ui,
                    countdown_requests,
                    &active_countdown_events,
                    WeekKind::Work,
                    &mut focus_request,
                    synced_source_filter,
                ),
                ViewType::Month => self.render_month_view(
                    ui,
                    countdown_requests,
                    &active_countdown_events,
                    synced_source_filter,
                ),
            }
            self.pending_focus = focus_request;
        };
        panel.show(ctx, |ui| {
            // The minimum native window can be smaller than the seven-column
            // grid at high interface scales. Keep every day reachable.
            let minimum = egui::vec2(MIN_CALENDAR_WIDTH - 2.0 * PANEL_MARGIN, 320.0);
            if ui.available_width() < minimum.x || ui.available_height() < minimum.y {
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_min_size(minimum);
                        render_calendar(ui);
                    });
            } else {
                render_calendar(ui);
            }
        });
    }

    fn render_calendar_filter(&mut self, ui: &mut egui::Ui, sources: &[(i64, String)]) {
        // Keep the filters together. Reserve room for the optional hint so
        // selecting a source never widens the grid or pushes it down a row.
        const FILTER_CONTROLS_WIDTH: f32 = 200.0;
        const LOCAL_HINT_WIDTH: f32 = 80.0;
        if ui.available_size_before_wrap().x
            < FILTER_CONTROLS_WIDTH + ui.spacing().combo_width + LOCAL_HINT_WIDTH
        {
            ui.end_row();
        } else {
            ui.separator();
        }
        ui.checkbox(&mut self.show_synced_events_only, "🔒 Synced only")
            .on_hover_text(
                "Show only synced events (optionally scoped to a selected synced calendar)",
            );
        ui.label("Calendar:");

        let selected = self.selected_synced_source_id.and_then(|id| {
            sources
                .iter()
                .find(|(source, _)| *source == id)
                .map(|(_, name)| name.as_str())
        });
        let include_local = selected.is_some() && !self.show_synced_events_only;
        let mut space = ui.available_size_before_wrap();
        if include_local {
            space.x -= LOCAL_HINT_WIDTH;
        }
        ui.allocate_ui(space, |ui| {
            let combo = egui::ComboBox::from_id_source("synced_source_filter")
                .truncate()
                .selected_text(selected.unwrap_or("All synced"))
                .show_ui(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                    ui.selectable_value(&mut self.selected_synced_source_id, None, "All synced");
                    for (id, name) in sources {
                        ui.selectable_value(&mut self.selected_synced_source_id, Some(*id), name);
                    }
                });
            if let Some(name) = selected {
                combo.response.on_hover_text(name);
            }
        });
        if include_local {
            ui.label(egui::RichText::new("+ local events").small().italics())
                .on_hover_text("With Synced only off, a selected calendar source shows that source plus local events.");
        }
    }

    pub(super) fn focus_on_event(&mut self, event: &Event) {
        self.current_date = event.start.date_naive();
        if matches!(
            self.current_view,
            ViewType::Day | ViewType::Week | ViewType::WorkWeek
        ) {
            self.pending_focus = Some(AutoFocusRequest::from_event(event));
        }
    }

    pub(super) fn focus_on_current_time_if_visible(&mut self) {
        if !matches!(
            self.current_view,
            ViewType::Day | ViewType::Week | ViewType::WorkWeek
        ) {
            return;
        }

        let now = Local::now();
        let today = now.date_naive();

        let includes_today = |week: WeekKind| {
            week.dates(self.current_date, &self.settings)
                .any(|date| date == today)
        };
        let should_focus = match self.current_view {
            ViewType::Day => self.current_date == today,
            ViewType::Week => includes_today(WeekKind::Full),
            ViewType::WorkWeek => includes_today(WeekKind::Work),
            ViewType::Month => false,
        };

        if should_focus {
            self.pending_focus = Some(AutoFocusRequest {
                date: today,
                time: Some(now.time()),
            });
        }
    }
}
