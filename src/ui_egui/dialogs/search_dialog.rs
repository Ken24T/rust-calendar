//! Search dialog for finding events

use chrono::NaiveDate;
use egui::{Color32, Margin, RichText, Stroke, Vec2};

use crate::services::database::Database;
use crate::services::event::queries::SearchResult;
use crate::ui_egui::theme::CalendarTheme;

mod results;
#[cfg(test)]
mod tests;

/// State for the search dialog
#[derive(Default)]
pub struct SearchDialogState {
    pub query: String,
    pub results: Vec<SearchResult>,
    pub selected_event: Option<i64>,
    cache: results::SearchCache,
}

/// Action result from the search dialog
pub enum SearchDialogAction {
    /// No action
    None,
    /// Navigate to a specific date (to view the event)
    NavigateToDate(NaiveDate),
    /// Edit the selected event
    EditEvent(i64),
    /// Create a countdown card from the selected event
    CreateCountdown(i64),
    /// Close the dialog
    Close,
}

/// Render the search dialog
pub fn render_search_dialog(
    ctx: &egui::Context,
    state: &mut SearchDialogState,
    database: &Database,
    theme: &CalendarTheme,
    open: &mut bool,
) -> SearchDialogAction {
    let mut action = SearchDialogAction::None;
    let mut dialog_open = *open;
    super::form_window(ctx, "🔍 Search Events", [500.0, 450.0])
        .open(&mut dialog_open)
        .min_size([400.0, 300.0])
        .show(ctx, |ui| {
            let button_size = egui::vec2(48.0, ui.spacing().interact_size.y);
            // Search input
            ui.horizontal(|ui| {
                ui.label("Search:");
                let width = ui.available_width() - button_size.x - ui.spacing().item_spacing.x;
                let response = ui.add_sized(
                    [width, button_size.y],
                    egui::TextEdit::singleline(&mut state.query)
                        .hint_text("Type to search events..."),
                );

                // Auto-focus on open
                if response.gained_focus() || state.query.is_empty() {
                    response.request_focus();
                }

                if ui
                    .add_sized(button_size, egui::Button::new("Clear"))
                    .clicked()
                {
                    state.query.clear();
                }
            });

            ui.add_space(8.0);

            if let Err(error) = state.refresh(database) {
                log::warn!("Could not refresh search results: {error}");
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    "Could not load search results.",
                );
                return;
            }
            let synced_event_ids = &state.cache.read_only;
            let synced_source_names = &state.cache.names;

            // Results count
            if state.query.is_empty() {
                ui.label(RichText::new("Enter a search term to find events").italics());
            } else if state.results.is_empty() {
                ui.label(RichText::new("No events found").italics());
            } else {
                ui.label(format!("{} event(s) found", state.results.len()));
            }

            ui.separator();

            // Keep the action row visible when the calendar is short.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .max_height(super::form_body_height(ui))
                .show(ui, |ui| {
                    let rows = &mut state.cache.rows;
                    rows.prepare(ui, state.results.len());
                    let render_all =
                        ui.is_sizing_pass() || ui.memory(|memory| memory.any_popup_open());
                    for (index, event) in state.results.iter().enumerate() {
                        if !render_all && rows.reserve_offscreen(ui, index) {
                            continue;
                        }
                        let is_selected = state.selected_event == Some(event.id);
                        let event_is_synced = synced_event_ids.contains(&event.id);
                        let source_name = synced_source_names.get(&event.id);

                        let frame_bg = if is_selected {
                            theme.today_background
                        } else {
                            theme.day_background
                        };

                        let event_color = event
                            .color
                            .as_deref()
                            .and_then(parse_color)
                            .unwrap_or(Color32::from_rgb(100, 150, 200));

                        let response = egui::Frame::none()
                            .fill(frame_bg)
                            .rounding(egui::Rounding::same(6.0))
                            .stroke(Stroke::new(1.0_f32, theme.day_border))
                            .inner_margin(Margin::same(8.0))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    // Color indicator
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(4.0, 40.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(rect, 2.0, event_color);

                                    ui.add_space(8.0);

                                    ui.vertical(|ui| {
                                        // Title
                                        ui.label(
                                            RichText::new(&event.title)
                                                .strong()
                                                .color(theme.text_primary),
                                        );

                                        // Date/time
                                        let date_str = if event.all_day {
                                            event.start.format("%B %d, %Y").to_string()
                                        } else {
                                            event.start.format("%B %d, %Y at %I:%M %p").to_string()
                                        };
                                        ui.label(
                                            RichText::new(date_str)
                                                .size(11.0)
                                                .color(theme.text_secondary),
                                        );

                                        // Location if present
                                        if let Some(ref loc) = event.location {
                                            if !loc.is_empty() {
                                                ui.label(
                                                    RichText::new(format!("📍 {}", loc))
                                                        .size(10.0)
                                                        .color(theme.text_secondary),
                                                );
                                            }
                                        }

                                        if event_is_synced {
                                            let label = source_name
                                                .map(|name| format!("🔒 Synced from {}", name))
                                                .unwrap_or_else(|| {
                                                    "🔒 Synced read-only event".to_string()
                                                });
                                            ui.label(
                                                RichText::new(label)
                                                    .size(10.0)
                                                    .italics()
                                                    .color(theme.text_secondary),
                                            );
                                        }
                                    });
                                });
                            })
                            .response;
                        rows.record(index, response.rect.size());

                        // Handle clicks - single click navigates to date
                        if response.clicked() {
                            state.selected_event = Some(event.id);
                            action = SearchDialogAction::NavigateToDate(event.start.date_naive());
                        }

                        if response.double_clicked() {
                            action = if event_is_synced {
                                SearchDialogAction::CreateCountdown(event.id)
                            } else {
                                SearchDialogAction::EditEvent(event.id)
                            };
                        }

                        // Context menu
                        response.context_menu(|ui| {
                            if ui.button("📅 Go to date").clicked() {
                                action =
                                    SearchDialogAction::NavigateToDate(event.start.date_naive());
                                ui.close_menu();
                            }
                            if event_is_synced {
                                if let Some(source_name) = source_name {
                                    ui.label(
                                        RichText::new(format!("Source: {}", source_name))
                                            .italics()
                                            .size(11.0),
                                    );
                                }
                                ui.label(
                                    RichText::new("🔒 Synced read-only event")
                                        .italics()
                                        .size(11.0),
                                );
                                ui.add_enabled(false, egui::Button::new("✏ Edit event"));
                            } else if ui.button("✏ Edit event").clicked() {
                                action = SearchDialogAction::EditEvent(event.id);
                                ui.close_menu();
                            }
                            if ui.button("⏱ Create Countdown").clicked() {
                                action = SearchDialogAction::CreateCountdown(event.id);
                                ui.close_menu();
                            }
                        });

                        ui.add_space(4.0);
                    }
                });

            super::form_separator(ui);

            // Action buttons
            ui.horizontal(|ui| {
                if let Some(event_id) = state.selected_event {
                    let selected_is_synced = synced_event_ids.contains(&event_id);
                    let selected_source_name = synced_source_names.get(&event_id);

                    if ui.button("📅 Go to date").clicked() {
                        if let Some(event) = state.results.iter().find(|e| e.id == event_id) {
                            action = SearchDialogAction::NavigateToDate(event.start.date_naive());
                        }
                    }

                    if ui
                        .add_enabled(!selected_is_synced, egui::Button::new("✏ Edit"))
                        .clicked()
                    {
                        action = SearchDialogAction::EditEvent(event_id);
                    }

                    if selected_is_synced {
                        let label = selected_source_name
                            .map(|name| format!("Read-only sync source: {}", name))
                            .unwrap_or_else(|| "Read-only synced event".to_string());
                        ui.label(RichText::new(label).size(10.0).italics());
                    }

                    if ui.button("⏱ Create Countdown").clicked() {
                        action = SearchDialogAction::CreateCountdown(event_id);
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_sized(button_size, egui::Button::new("Close"))
                        .clicked()
                    {
                        action = SearchDialogAction::Close;
                        *open = false;
                    }
                });
            });

            // Handle keyboard shortcuts
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                action = SearchDialogAction::Close;
                *open = false;
            }

            if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                if let Some(id) = state.selected_event {
                    action = if synced_event_ids.contains(&id) {
                        SearchDialogAction::CreateCountdown(id)
                    } else {
                        SearchDialogAction::EditEvent(id)
                    };
                }
            }
        });

    if !dialog_open {
        *open = false;
    }

    if !*open || !matches!(action, SearchDialogAction::None) {
        state.release_results();
    }
    action
}

fn parse_color(hex: &str) -> Option<Color32> {
    if hex.is_empty() {
        return None;
    }

    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }

    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;

    Some(Color32::from_rgb(r, g, b))
}
