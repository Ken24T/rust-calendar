//! Shared inline calendar for event dates and export ranges.
use chrono::{Datelike, NaiveDate};

pub(super) enum DatePickerAction {
    /// No action taken
    None,
    /// User selected a date
    Selected(NaiveDate),
    /// User wants to close the picker without selecting
    Close,
}

/// Render the calendar below a date field. The optional lower bound
/// prevents picking an end date before its start.
pub(super) fn render_inline_date_picker(
    ui: &mut egui::Ui,
    id_suffix: &str,
    current_date: NaiveDate,
    viewing_date: &mut NaiveDate,
    constraint_date: Option<NaiveDate>,
    today: NaiveDate,
) -> DatePickerAction {
    let mut action = DatePickerAction::None;

    ui.vertical(|ui| {
        ui.set_width(220.0);

        // Month/Year header with navigation
        ui.horizontal(|ui| {
            let width = ui.available_width();
            if ui
                .small_button("◀◀")
                .on_hover_text("Previous year")
                .clicked()
            {
                if let Some(new_date) = viewing_date.with_year(viewing_date.year() - 1) {
                    *viewing_date = new_date;
                }
            }
            if ui
                .small_button("◀")
                .on_hover_text("Previous month")
                .clicked()
            {
                *viewing_date = shift_month(*viewing_date, -1);
            }

            // Reserve equal space on both sides for the two pairs of arrows.
            let middle = 2.0 * ui.available_width() - width;
            let header = viewing_date.format("%b %Y").to_string();
            if ui
                .add_sized(
                    [middle, ui.spacing().interact_size.y],
                    egui::SelectableLabel::new(false, header),
                )
                .on_hover_text("Go to today")
                .clicked()
            {
                *viewing_date = today;
            }

            if ui.small_button("▶").on_hover_text("Next month").clicked() {
                *viewing_date = shift_month(*viewing_date, 1);
            }
            if ui.small_button("▶▶").on_hover_text("Next year").clicked() {
                if let Some(new_date) = viewing_date.with_year(viewing_date.year() + 1) {
                    *viewing_date = new_date;
                }
            }
        });

        ui.separator();

        // Day of week headers and calendar grid
        let day_names = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

        let gap = 2.0;
        let width = (ui.available_width() - 6.0 * gap) / 7.0;
        let cell_size = egui::vec2(width, ui.spacing().interact_size.y);
        egui::Grid::new(("date_picker_grid", id_suffix))
            .num_columns(7)
            .spacing([gap, gap])
            .min_col_width(width)
            .show(ui, |ui| {
                // Header row
                for name in &day_names {
                    let label = egui::RichText::new(*name).small().strong();
                    ui.add_sized(cell_size, egui::Label::new(label));
                }
                ui.end_row();

                // Calendar grid
                let first_of_month = viewing_date.with_day(1).unwrap();
                let start_weekday = first_of_month.weekday().num_days_from_sunday() as i64;

                // Start from the Sunday before the first of the month
                let grid_start = first_of_month - chrono::Duration::days(start_weekday);

                let mut current = grid_start;
                for _week in 0..6 {
                    for _day in 0..7 {
                        let is_current_month = current.month() == viewing_date.month();
                        let is_today = current == today;
                        let is_selected = current == current_date;

                        // Check if date is constrained (for end date, can't be before start)
                        let is_disabled = constraint_date.is_some_and(|min| current < min);

                        let day_str = format!("{}", current.day());

                        let text = if is_today {
                            egui::RichText::new(&day_str)
                                .strong()
                                .color(egui::Color32::from_rgb(50, 150, 50))
                        } else if is_disabled {
                            egui::RichText::new(&day_str).weak().strikethrough()
                        } else if !is_current_month {
                            egui::RichText::new(&day_str).weak()
                        } else {
                            egui::RichText::new(&day_str)
                        };

                        let response = ui
                            .add_enabled_ui(!is_disabled, |ui| {
                                ui.add_sized(
                                    cell_size,
                                    egui::SelectableLabel::new(is_selected, text),
                                )
                            })
                            .inner;

                        if response.clicked() && !is_disabled {
                            action = DatePickerAction::Selected(current);
                        }

                        current += chrono::Duration::days(1);
                    }
                    ui.end_row();

                    // Stop if we've gone past this month
                    if current.month() != viewing_date.month() && current.day() > 7 {
                        break;
                    }
                }
            });

        ui.separator();

        // Quick actions
        ui.horizontal(|ui| {
            if ui.button("Today").clicked() {
                // Only select today if it's not disabled
                if constraint_date.is_none_or(|min| today >= min) {
                    action = DatePickerAction::Selected(today);
                } else {
                    // Jump to view today but don't select
                    *viewing_date = today;
                }
            }
            if ui.button("Close").clicked() {
                action = DatePickerAction::Close;
            }
        });
    });

    action
}

/// Shift a date by the given number of months
fn shift_month(date: NaiveDate, delta: i32) -> NaiveDate {
    let total_months = (date.year() * 12) + (date.month() as i32 - 1) + delta;
    let new_year = total_months.div_euclid(12);
    let new_month = (total_months.rem_euclid(12) + 1) as u32;
    let max_day = days_in_month(new_year, new_month);
    let day = date.day().min(max_day);
    NaiveDate::from_ymd_opt(new_year, new_month, day).unwrap_or(date)
}

/// Get the number of days in a given month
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
