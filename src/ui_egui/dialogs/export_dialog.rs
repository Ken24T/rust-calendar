//! Export date range dialog for exporting events to .ics files.

use crate::ui_egui::inline_date_picker::{render_inline_date_picker, DatePickerAction};
use chrono::{Datelike, Local, NaiveDate};
use egui::Context;

/// Result from the export dialog
pub enum ExportDialogResult {
    /// User hasn't made a choice yet
    None,
    /// User cancelled the dialog
    Cancelled,
    /// User confirmed export with the given date range
    Export { start: NaiveDate, end: NaiveDate },
}

/// Which date picker is currently active
#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveDatePicker {
    Start,
    End,
}

/// State for the export dialog
pub struct ExportDialogState {
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    active_picker: Option<ActiveDatePicker>,
    viewing_date: NaiveDate,
}

impl Default for ExportDialogState {
    fn default() -> Self {
        let today = Local::now().date_naive();
        let start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
        let end = (start + chrono::Months::new(1)) - chrono::Duration::days(1);
        Self {
            start_date: start,
            end_date: end,
            active_picker: None,
            viewing_date: today,
        }
    }
}

impl ExportDialogState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Renders the export date range dialog
pub fn render_export_range_dialog(
    ctx: &Context,
    state: &mut ExportDialogState,
) -> ExportDialogResult {
    let mut result = ExportDialogResult::None;
    let mut open = true;

    super::form_window(ctx, "Export Events", [350.0, 480.0])
        .open(&mut open)
        .resizable(false)
        .show(ctx, |ui| {
            // Let the picker expand on large displays without pushing the
            // export and cancel buttons off the bottom of a short window.
            egui::ScrollArea::vertical()
                .auto_shrink([false, true])
                .max_height(super::form_body_height(ui))
                .show(ui, |ui| render_date_range_fields(ui, state));
            super::form_separator(ui);

            // Buttons
            ui.horizontal(|ui| {
                let can_export = state.end_date >= state.start_date;

                ui.add_enabled_ui(can_export, |ui| {
                    if ui.button("Export...").clicked() {
                        result = ExportDialogResult::Export {
                            start: state.start_date,
                            end: state.end_date,
                        };
                    }
                });

                ui.add_space(5.0);

                if ui.button("Cancel").clicked() {
                    result = ExportDialogResult::Cancelled;
                }
            });
        });

    if !open {
        result = ExportDialogResult::Cancelled;
    }

    result
}

fn render_date_range_fields(ui: &mut egui::Ui, state: &mut ExportDialogState) {
    let today = Local::now().date_naive();
    ui.label("Select the date range for events to export:");
    ui.add_space(10.0);

    let fields = super::fields::FieldColumn(76.0);
    fields.row(ui, "Start Date:", |ui| {
        let is_start_open = state.active_picker == Some(ActiveDatePicker::Start);
        let btn_text = state.start_date.format("%B %d, %Y").to_string();

        if ui
            .selectable_label(is_start_open, format!("📅 {}", btn_text))
            .on_hover_text("Click to select date")
            .clicked()
        {
            if is_start_open {
                state.active_picker = None;
            } else {
                state.active_picker = Some(ActiveDatePicker::Start);
                state.viewing_date = state.start_date;
            }
        }
    });

    // Show inline calendar for start date
    if state.active_picker == Some(ActiveDatePicker::Start) {
        fields.row(ui, "", |ui| {
            let action = render_inline_date_picker(
                ui,
                "export_start",
                state.start_date,
                &mut state.viewing_date,
                None, // No constraint for start date
                today,
            );

            match action {
                DatePickerAction::Selected(date) => {
                    state.start_date = date;
                    // Ensure end date is not before start date
                    if state.end_date < state.start_date {
                        state.end_date = state.start_date;
                    }
                    state.active_picker = None;
                }
                DatePickerAction::Close => {
                    state.active_picker = None;
                }
                DatePickerAction::None => {}
            }
        });
    }

    ui.add_space(5.0);

    fields.row(ui, "End Date:", |ui| {
        let is_end_open = state.active_picker == Some(ActiveDatePicker::End);
        let btn_text = state.end_date.format("%B %d, %Y").to_string();

        if ui
            .selectable_label(is_end_open, format!("📅 {}", btn_text))
            .on_hover_text("Click to select date")
            .clicked()
        {
            if is_end_open {
                state.active_picker = None;
            } else {
                state.active_picker = Some(ActiveDatePicker::End);
                state.viewing_date = state.end_date;
            }
        }
    });

    // Show inline calendar for end date
    if state.active_picker == Some(ActiveDatePicker::End) {
        fields.row(ui, "", |ui| {
            let action = render_inline_date_picker(
                ui,
                "export_end",
                state.end_date,
                &mut state.viewing_date,
                Some(state.start_date), // Constrain: end date cannot be before start
                today,
            );

            match action {
                DatePickerAction::Selected(date) => {
                    state.end_date = date;
                    state.active_picker = None;
                }
                DatePickerAction::Close => {
                    state.active_picker = None;
                }
                DatePickerAction::None => {}
            }
        });
    }

    // Quick range buttons
    ui.add_space(10.0);
    fields.wrapped(ui, "Quick select:", |ui| {
        if ui.small_button("This Month").clicked() {
            let start = NaiveDate::from_ymd_opt(today.year(), today.month(), 1).unwrap_or(today);
            let end = (start + chrono::Months::new(1)) - chrono::Duration::days(1);
            state.start_date = start;
            state.end_date = end;
            state.active_picker = None;
        }
        if ui.small_button("This Year").clicked() {
            let start = NaiveDate::from_ymd_opt(today.year(), 1, 1).unwrap_or(today);
            let end = NaiveDate::from_ymd_opt(today.year(), 12, 31).unwrap_or(today);
            state.start_date = start;
            state.end_date = end;
            state.active_picker = None;
        }
        if ui.small_button("Last 30 Days").clicked() {
            let end = today;
            let start = end - chrono::Duration::days(30);
            state.start_date = start;
            state.end_date = end;
            state.active_picker = None;
        }
    });

    if state.end_date < state.start_date {
        ui.add_space(5.0);
        ui.colored_label(egui::Color32::RED, "End date must be after start date");
    }
}
