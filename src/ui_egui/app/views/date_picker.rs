//! Mini-calendar date picker popup.
//!
//! Provides the "Go to Date" floating window used by the toolbar 📅 button.

use super::super::CalendarApp;
use chrono::{Datelike, Local, NaiveDate};

impl CalendarApp {
    /// Render the mini calendar date picker popup as a floating window
    pub(in crate::ui_egui) fn render_date_picker_popup(&mut self, ctx: &egui::Context) {
        if !self.state.date_picker_state.is_open {
            return;
        }

        let viewing_date = self
            .state
            .date_picker_state
            .viewing_date
            .unwrap_or(self.current_date);
        let today = Local::now().date_naive();

        let mut is_open = true;
        egui::Window::new("📅 Go to Date")
            .collapsible(false)
            .resizable(false)
            .auto_sized()
            .open(&mut is_open)
            .show(ctx, |ui| {
                ui.set_width(240.0);
                self.render_date_picker_header(ui, viewing_date, today);
                ui.separator();
                if let Some(date) = self.mini_calendar_grid(
                    ui,
                    viewing_date,
                    today,
                    self.active_theme.app_background,
                ) {
                    self.current_date = date;
                    self.state.date_picker_state.close();
                    self.focus_on_current_time_if_visible();
                }
                ui.separator();

                // Quick actions
                ui.horizontal(|ui| {
                    if ui.button("Today").clicked() {
                        self.current_date = today;
                        self.state.date_picker_state.close();
                        self.focus_on_current_time_if_visible();
                    }
                });
            });

        if !is_open {
            self.state.date_picker_state.close();
        }
    }

    /// Month/Year header with year and month navigation arrows.
    fn render_date_picker_header(
        &mut self,
        ui: &mut egui::Ui,
        viewing_date: NaiveDate,
        today: NaiveDate,
    ) {
        ui.horizontal(|ui| {
            let width = ui.available_width();
            if ui
                .small_button("◀◀")
                .on_hover_text("Previous year")
                .clicked()
            {
                if let Some(new_date) = viewing_date.with_year(viewing_date.year() - 1) {
                    self.state.date_picker_state.viewing_date = Some(new_date);
                }
            }
            if ui
                .small_button("◀")
                .on_hover_text("Previous month")
                .clicked()
            {
                self.state.date_picker_state.viewing_date = Some(shift_month(viewing_date, -1));
            }

            let middle = 2.0 * ui.available_width() - width;
            let title = egui::RichText::new(viewing_date.format("%B %Y").to_string()).color(
                self.active_theme
                    .accent_text(self.active_theme.app_background),
            );
            if ui
                .add_sized(
                    [middle, ui.spacing().interact_size.y],
                    egui::SelectableLabel::new(false, title),
                )
                .on_hover_text("Click to go to today")
                .clicked()
            {
                self.state.date_picker_state.viewing_date = Some(today);
            }

            if ui.small_button("▶").on_hover_text("Next month").clicked() {
                self.state.date_picker_state.viewing_date = Some(shift_month(viewing_date, 1));
            }
            if ui.small_button("▶▶").on_hover_text("Next year").clicked() {
                if let Some(new_date) = viewing_date.with_year(viewing_date.year() + 1) {
                    self.state.date_picker_state.viewing_date = Some(new_date);
                }
            }
        });
    }

    /// The sidebar and Go to Date share a filled selection. Keep today's
    /// outline visible when the user is looking at another date.
    fn mini_calendar_day(
        &self,
        ui: &mut egui::Ui,
        date: NaiveDate,
        month: NaiveDate,
        today: NaiveDate,
        size: egui::Vec2,
    ) -> bool {
        let selected = date == self.current_date;
        let mut text = egui::RichText::new(date.day().to_string());
        if !selected && date.month() != month.month() && date != today {
            text = text.weak();
        }
        let response = ui.add_sized(size, egui::SelectableLabel::new(selected, text));
        if date == today && !selected {
            ui.painter().rect_stroke(
                response.rect,
                3.,
                egui::Stroke::new(1.5_f32, self.active_theme.today_border),
            );
        }
        response.clicked()
    }

    /// Give each date the same target width, including on a narrow sidebar.
    pub(in crate::ui_egui::app) fn mini_calendar_grid(
        &self,
        ui: &mut egui::Ui,
        month: NaiveDate,
        today: NaiveDate,
        background: egui::Color32,
    ) -> Option<NaiveDate> {
        let heading = self.active_theme.accent_text(background);
        let width = ((ui.available_width() - 6.0) / 7.0).floor();
        let size = egui::vec2(width, ui.spacing().interact_size.y);
        let first = month.with_day(1).unwrap();
        let mut date =
            first - chrono::Duration::days(first.weekday().num_days_from_sunday().into());
        let mut chosen = None;
        egui::Grid::new("mini_calendar")
            .num_columns(7)
            .spacing([1.0, 1.0])
            .min_col_width(width)
            .show(ui, |ui| {
                ui.spacing_mut().button_padding.x = 1.5;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                self.active_theme.navigation_selection(ui);
                for name in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] {
                    let label = egui::RichText::new(name).small().color(heading);
                    ui.add_sized(size, egui::Label::new(label));
                }
                ui.end_row();

                for _week in 0..6 {
                    for _day in 0..7 {
                        if self.mini_calendar_day(ui, date, month, today, size) {
                            chosen = Some(date);
                        }
                        date += chrono::Duration::days(1);
                    }
                    ui.end_row();
                }
            });
        chosen
    }
}

/// Shift a date by the given number of months.
fn shift_month(date: NaiveDate, delta: i32) -> NaiveDate {
    let total_months = (date.year() * 12) + (date.month() as i32 - 1) + delta;
    let new_year = total_months.div_euclid(12);
    let new_month = (total_months.rem_euclid(12) + 1) as u32;
    let max_day = days_in_month(new_year, new_month);
    let day = date.day().min(max_day);
    NaiveDate::from_ymd_opt(new_year, new_month, day).unwrap_or(date)
}

/// Get the number of days in a given month.
fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(30)
}
