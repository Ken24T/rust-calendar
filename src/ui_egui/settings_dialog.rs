mod draft;
#[cfg(target_os = "linux")]
mod xwayland;

use crate::models::settings::Settings;
use crate::services::database::Database;
pub use draft::SettingsDialogState;
use egui::{Color32, RichText};

use super::{interface_scale, settings_calendar_sync};

const MIN_CARD_DIMENSION: f32 = 20.0;
const MAX_CARD_DIMENSION: f32 = 600.0;

pub struct SettingsDialogResponse {
    pub saved: bool,
    pub show_ribbon: bool,
}

/// Render the settings dialog
pub fn render_settings_dialog(
    ctx: &egui::Context,
    committed: &mut Settings,
    database: &Database,
    dialog_state: &mut SettingsDialogState,
    show_dialog: &mut bool,
) -> SettingsDialogResponse {
    let mut save = false;
    let draft = dialog_state
        .draft
        .get_or_insert_with(|| draft::Draft::new(committed));
    draft.refresh(committed);
    let settings = &mut draft.values;
    let previous_scale = settings.ui_scale_percent;
    if let Some(percent) = interface_scale::shortcut(ctx, previous_scale) {
        settings.ui_scale_percent = percent;
    }
    let sync = &mut dialog_state.sync;
    let mut dialog_open = *show_dialog;

    egui::Window::new("Settings")
        .open(&mut dialog_open)
        .collapsible(false)
        .resizable(true)
        .default_width(550.0)
        .max_width((ctx.screen_rect().width() - 24.0).max(320.0))
        .default_height(720.0)
        .min_height(220.0)
        .max_height((ctx.screen_rect().height() - 48.0).max(220.0))
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            if let Some(error) = &dialog_state.error {
                ui.colored_label(Color32::RED, RichText::new(error).strong());
            }
            super::dialogs::scroll_form(ui, |ui| {
                // Two-column layout with right-aligned labels and left-aligned values
                let label_width = (ui.available_width() - 265.0).clamp(130.0, 180.0);

                // Calendar Settings Section
                ui.heading("Calendar");
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("First day of week:");
                        },
                    );
                    egui::ComboBox::from_id_source("first_day_combo")
                        .selected_text(weekday_name(settings.first_day_of_week))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut settings.first_day_of_week, 0, "Sunday");
                            ui.selectable_value(&mut settings.first_day_of_week, 1, "Monday");
                            ui.selectable_value(&mut settings.first_day_of_week, 2, "Tuesday");
                            ui.selectable_value(&mut settings.first_day_of_week, 3, "Wednesday");
                            ui.selectable_value(&mut settings.first_day_of_week, 4, "Thursday");
                            ui.selectable_value(&mut settings.first_day_of_week, 5, "Friday");
                            ui.selectable_value(&mut settings.first_day_of_week, 6, "Saturday");
                        });
                });

                ui.add_space(8.0);

                // Work Week Settings
                ui.label(RichText::new("Work Week").strong());
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("First day:");
                        },
                    );
                    egui::ComboBox::from_id_source("work_week_start_combo")
                        .selected_text(weekday_name(settings.first_day_of_work_week))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut settings.first_day_of_work_week, 1, "Monday");
                            ui.selectable_value(&mut settings.first_day_of_work_week, 2, "Tuesday");
                            ui.selectable_value(
                                &mut settings.first_day_of_work_week,
                                3,
                                "Wednesday",
                            );
                            ui.selectable_value(
                                &mut settings.first_day_of_work_week,
                                4,
                                "Thursday",
                            );
                            ui.selectable_value(&mut settings.first_day_of_work_week, 5, "Friday");
                        });
                });

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Last day:");
                        },
                    );
                    egui::ComboBox::from_id_source("work_week_end_combo")
                        .selected_text(weekday_name(settings.last_day_of_work_week))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut settings.last_day_of_work_week, 1, "Monday");
                            ui.selectable_value(&mut settings.last_day_of_work_week, 2, "Tuesday");
                            ui.selectable_value(
                                &mut settings.last_day_of_work_week,
                                3,
                                "Wednesday",
                            );
                            ui.selectable_value(&mut settings.last_day_of_work_week, 4, "Thursday");
                            ui.selectable_value(&mut settings.last_day_of_work_week, 5, "Friday");
                        });
                });

                if settings.first_day_of_work_week > settings.last_day_of_work_week {
                    ui.horizontal(|ui| {
                        ui.add_space(label_width);
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            "⚠ First day should be before last day",
                        );
                    });
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                // Time Settings Section
                ui.heading("Time");
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Time format:");
                        },
                    );
                    egui::ComboBox::from_id_source("time_format_combo")
                        .selected_text(&settings.time_format)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings.time_format,
                                "12h".to_string(),
                                "12-hour",
                            );
                            ui.selectable_value(
                                &mut settings.time_format,
                                "24h".to_string(),
                                "24-hour",
                            );
                        });
                });

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Date format:");
                        },
                    );
                    egui::ComboBox::from_id_source("date_format_combo")
                        .selected_text(&settings.date_format)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings.date_format,
                                "DD/MM/YYYY".to_string(),
                                "DD/MM/YYYY",
                            );
                            ui.selectable_value(
                                &mut settings.date_format,
                                "MM/DD/YYYY".to_string(),
                                "MM/DD/YYYY",
                            );
                            ui.selectable_value(
                                &mut settings.date_format,
                                "YYYY-MM-DD".to_string(),
                                "YYYY-MM-DD",
                            );
                        });
                });

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Default Event Duration:");
                        },
                    );
                    egui::ComboBox::from_id_source("default_event_duration_combo")
                        .selected_text(format!("{} minutes", settings.default_event_duration))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings.default_event_duration,
                                15,
                                "15 minutes",
                            );
                            ui.selectable_value(
                                &mut settings.default_event_duration,
                                30,
                                "30 minutes",
                            );
                            ui.selectable_value(
                                &mut settings.default_event_duration,
                                45,
                                "45 minutes",
                            );
                            ui.selectable_value(
                                &mut settings.default_event_duration,
                                60,
                                "60 minutes (1 hour)",
                            );
                            ui.selectable_value(
                                &mut settings.default_event_duration,
                                90,
                                "90 minutes (1.5 hours)",
                            );
                            ui.selectable_value(
                                &mut settings.default_event_duration,
                                120,
                                "120 minutes (2 hours)",
                            );
                        });
                });

                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Default Event Start Time:");
                        },
                    );
                    ui.add_sized(
                        [80.0, 20.0],
                        egui::TextEdit::singleline(&mut settings.default_event_start_time),
                    );
                    ui.label("(HH:MM)");
                });

                if !is_valid_time_format(&settings.default_event_start_time) {
                    ui.horizontal(|ui| {
                        ui.add_space(label_width);
                        ui.colored_label(Color32::LIGHT_RED, "⚠ Invalid time format");
                    });
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                // View Settings Section
                ui.heading("View");
                ui.add_space(4.0);

                let calendar = interface_scale::control(ui, "Calendar scale:", label_width, &mut settings.ui_scale_percent);
                let countdowns = interface_scale::control(ui, "Countdown scale:", label_width, &mut settings.countdown_scale_percent);
                // The new zoom takes effect on the following frame. Keep the
                // controls reachable if the preview shortened the form.
                if draft.reveal_scale {
                    ui.scroll_to_rect(calendar.rect.union(countdowns.rect).expand2(egui::vec2(0.0, 12.0)), None);
                }
                draft.reveal_scale = previous_scale != settings.ui_scale_percent;
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Default view:");
                        },
                    );
                    egui::ComboBox::from_id_source("default_view_combo")
                        .selected_text(&settings.current_view)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut settings.current_view,
                                "Day".to_string(),
                                "Day",
                            );
                            ui.selectable_value(
                                &mut settings.current_view,
                                "WorkWeek".to_string(),
                                "Work Week",
                            );
                            ui.selectable_value(
                                &mut settings.current_view,
                                "Week".to_string(),
                                "Week",
                            );
                            ui.selectable_value(
                                &mut settings.current_view,
                                "Month".to_string(),
                                "Month",
                            );
                        });
                });

                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.checkbox(&mut settings.show_sidebar, "Show Sidebar");
                });

                if settings.show_sidebar {
                    ui.horizontal(|ui| {
                        ui.add_space(label_width + 20.0);
                        ui.checkbox(
                            &mut settings.my_day_position_right,
                            "Position on right side",
                        );
                    });
                }

                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.checkbox(&mut settings.use_system_theme, "Use system theme")
                        .on_hover_text("Automatically switch between Light and Dark based on your system settings");
                });

                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.checkbox(&mut settings.show_week_numbers, "Show week numbers")
                        .on_hover_text("Display ISO week numbers on calendar views");
                });

                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.checkbox(&mut settings.show_ribbon, "Show ribbon");
                });

                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.checkbox(&mut settings.minimize_to_tray, "Minimise to system tray on close")
                        .on_hover_text(
                            "Keep countdown cards and sync running when you close the calendar. \
                             On native Wayland, the calendar minimises to the taskbar. Use Exit in the File menu to quit.",
                        );
                });

                #[cfg(target_os = "linux")]
                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.vertical(|ui| {
                        xwayland::compatibility_option(
                            ui,
                            &mut settings.prefer_xwayland,
                            dialog_state.wayland_desktop,
                        );
                    });
                });

                ui.add_space(16.0);
                ui.separator();
                ui.add_space(8.0);

                ui.heading("Card");
                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Default card width:");
                        },
                    );
                    ui.add(
                        egui::DragValue::new(&mut settings.default_card_width)
                            .range(MIN_CARD_DIMENSION..=MAX_CARD_DIMENSION)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                });

                if !is_valid_card_dimension(settings.default_card_width) {
                    ui.horizontal(|ui| {
                        ui.add_space(label_width);
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            format!(
                                "⚠ Width must be between {:.0} and {:.0} px",
                                MIN_CARD_DIMENSION, MAX_CARD_DIMENSION
                            ),
                        );
                    });
                }

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::Vec2::new(label_width, 20.0),
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            ui.label("Default card height:");
                        },
                    );
                    ui.add(
                        egui::DragValue::new(&mut settings.default_card_height)
                            .range(MIN_CARD_DIMENSION..=MAX_CARD_DIMENSION)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                });

                if !is_valid_card_dimension(settings.default_card_height) {
                    ui.horizontal(|ui| {
                        ui.add_space(label_width);
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            format!(
                                "⚠ Height must be between {:.0} and {:.0} px",
                                MIN_CARD_DIMENSION, MAX_CARD_DIMENSION
                            ),
                        );
                    });
                }

                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.checkbox(
                        &mut settings.auto_create_countdown_on_import,
                        "Auto-create countdown cards on ICS import",
                    );
                });

                ui.horizontal(|ui| {
                    ui.add_space(label_width);
                    ui.checkbox(
                        &mut settings.edit_before_import,
                        "Open event dialog when importing/dragging ICS files",
                    );
                });

                ui.add_space(16.0);
                ui.separator();
                ui.add_space(8.0);

                settings_calendar_sync::render_calendar_sync_section(
                    ui,
                    label_width,
                    settings,
                    database,
                    sync,
                );
            });

            ui.horizontal(|ui| {
                save = ui.button("💾 Save").clicked();

                if ui.button("✖ Cancel").clicked() {
                    *show_dialog = false;
                }

                ui.add_space(20.0);

                if ui
                    .button(RichText::new("↺ Reset to Defaults").color(Color32::LIGHT_BLUE))
                    .clicked()
                {
                    *settings = Settings::default();
                }
            });
        });

    let saved = save && dialog_state.save(committed, database);
    if saved || !dialog_open || !*show_dialog {
        *show_dialog = false;
        dialog_state.discard();
    }
    // Preview the draft while editing. Cancel and the title-bar close restore
    // the committed values, even after Reset to Defaults.
    let preview = dialog_state
        .draft
        .as_ref()
        .map_or(&*committed, |draft| &draft.values);
    if previous_scale != preview.ui_scale_percent {
        interface_scale::apply(ctx, preview.ui_scale_percent);
    }
    SettingsDialogResponse {
        saved,
        show_ribbon: preview.show_ribbon,
    }
}

/// Convert weekday number to name
fn weekday_name(day: u8) -> &'static str {
    match day {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        _ => "Unknown",
    }
}

/// Validate time format (HH:MM)
fn is_valid_time_format(time_str: &str) -> bool {
    if !time_str.contains(':') {
        return false;
    }

    let parts: Vec<&str> = time_str.split(':').collect();
    if parts.len() != 2 {
        return false;
    }

    if let (Ok(hour), Ok(minute)) = (parts[0].parse::<u32>(), parts[1].parse::<u32>()) {
        hour < 24 && minute < 60
    } else {
        false
    }
}

fn is_valid_card_dimension(value: f32) -> bool {
    value.is_finite() && (MIN_CARD_DIMENSION..=MAX_CARD_DIMENSION).contains(&value)
}
