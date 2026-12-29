//! Context menu rendering for month view day cells.
//!
//! Extracts the popup context menu logic from `render_day_cell` to reduce
//! the size of the main `month_view` module.

use chrono::{Local, NaiveDate};
use egui::{Color32, Pos2, Rect, Vec2};
use std::collections::HashSet;

use super::week_shared::DeleteConfirmRequest;
use super::{
    countdown_menu_state, is_synced_event, CountdownCategoriesCache, CountdownMenuState,
    CountdownRequest, COUNTDOWN_CATEGORIES_CACHE_ID,
};
use crate::models::event::Event;
use crate::models::template::EventTemplate;
use crate::services::calendar_sync::mapping::EventSyncMapService;
use crate::services::database::Database;
use crate::services::event::EventService;
use crate::services::template::TemplateService;

use super::month_view::MonthViewAction;

fn synced_source_name(database: &'static Database, event_id: Option<i64>) -> Option<String> {
    let id = event_id?;
    EventSyncMapService::new(database.connection())
        .get_source_name_for_local_event(id)
        .ok()
        .flatten()
}

/// Result of context menu interactions within a month day cell.
pub struct MonthContextMenuResult {
    /// Delete confirmation request, if triggered
    pub delete_confirm_request: Option<DeleteConfirmRequest>,
    /// Template-based event creation, if triggered
    pub template_action: Option<MonthViewAction>,
    /// Recurring instance to detach and edit as a single occurrence
    pub occurrence_to_edit: Option<Event>,
}

/// Build a `CountdownRequest` for a month event, resolving the canonical event
/// from the database for non-recurring events.
fn countdown_request_for_month_event(
    event: &Event,
    database: &'static Database,
) -> CountdownRequest {
    let canonical_event = event
        .id
        .and_then(|event_id| {
            let has_recurrence = event
                .recurrence_rule
                .as_deref()
                .map(str::trim)
                .is_some_and(|rule| !rule.is_empty() && rule != "None");

            if has_recurrence {
                None
            } else {
                EventService::new(database.connection())
                    .get(event_id)
                    .ok()
                    .flatten()
            }
        })
        .unwrap_or_else(|| event.clone());

    CountdownRequest::from_event(&canonical_event)
}

/// Render the context menu popup for a month-view day cell.
///
/// Handles both event-specific menus (edit, delete, countdown) and
/// empty-cell menus (new event, recurring event, templates).
///
/// Returns a `MonthContextMenuResult` containing any pending delete or
/// template actions that need to bubble up to the caller.
#[allow(clippy::too_many_arguments)]
pub fn render_cell_context_menu(
    ui: &mut egui::Ui,
    response: &egui::Response,
    rect: Rect,
    date: NaiveDate,
    events: &[&Event],
    pointer_event: &Option<Event>,
    single_event_fallback: &Option<Event>,
    pointer_hit: &Option<(Rect, Event)>,
    synced_event_ids: &HashSet<i64>,
    countdown_requests: &mut Vec<CountdownRequest>,
    active_countdown_events: &HashSet<i64>,
    database: &'static Database,
    show_event_dialog: &mut bool,
    event_dialog_date: &mut Option<NaiveDate>,
    event_dialog_recurrence: &mut Option<String>,
    event_to_edit: &mut Option<i64>,
) -> MonthContextMenuResult {
    let popup_id = response.id.with(format!("month_context_menu_{}", date));
    let popup_event_id_key = popup_id.with("context_event_id");
    let mut popup_anchor_response = response.clone();
    popup_anchor_response.rect = Rect::from_min_size(
        Pos2::new(rect.left() + 5.0, rect.top()),
        Vec2::new(200.0, 30.0),
    );

    let mut delete_confirm_request: Option<DeleteConfirmRequest> = None;
    let mut occurrence_to_edit: Option<Event> = None;

    // Check for pending delete request from previous frame
    let pending_delete_id = ui.ctx().memory_mut(|mem| {
        mem.data
            .remove_temp::<(i64, String)>(popup_id.with("pending_delete"))
    });
    if let Some((event_id, event_title)) = pending_delete_id {
        delete_confirm_request = Some(DeleteConfirmRequest {
            event_id,
            event_title,
            occurrence_only: false,
            occurrence_date: None,
        });
    }

    // Check for pending template selection from previous frame
    let pending_template = ui.ctx().memory_mut(|mem| {
        mem.data
            .remove_temp::<i64>(popup_id.with("pending_template"))
    });

    if response.secondary_clicked() {
        if let Some(event_id) = pointer_event
            .as_ref()
            .and_then(|event| event.id)
            .or_else(|| single_event_fallback.as_ref().and_then(|event| event.id))
        {
            ui.ctx().memory_mut(|mem| {
                mem.data.insert_temp(popup_event_id_key, event_id);
            });
        } else {
            ui.ctx().memory_mut(|mem| {
                mem.data.remove_temp::<i64>(popup_event_id_key);
            });
        }

        if let Some((hit_rect, _)) = pointer_hit {
            popup_anchor_response.rect = *hit_rect;
        }

        ui.memory_mut(|mem| mem.open_popup(popup_id));
    }

    egui::popup::popup_above_or_below_widget(
        ui,
        popup_id,
        &popup_anchor_response,
        egui::AboveOrBelow::Below,
        egui::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_width(190.0);

            let popup_event_id = ui
                .ctx()
                .memory(|mem| mem.data.get_temp::<i64>(popup_event_id_key));
            let popup_event = popup_event_id
                .and_then(|selected_id| {
                    events
                        .iter()
                        .find(|event| event.id == Some(selected_id))
                        .map(|event| (*event).clone())
                })
                .or_else(|| pointer_event.clone())
                .or_else(|| single_event_fallback.clone());

            if let Some(event) = popup_event {
                let event_is_synced = is_synced_event(event.id, synced_event_ids);
                let source_name = synced_source_name(database, event.id);
                ui.label(format!("Event: {}", event.title));
                ui.separator();

                if event_is_synced {
                    if let Some(source_name) = source_name {
                        ui.label(
                            egui::RichText::new(format!("Source: {}", source_name))
                                .italics()
                                .size(11.0),
                        );
                    }
                    ui.label(
                        egui::RichText::new("🔒 Synced read-only event")
                            .italics()
                            .size(11.0),
                    );
                    ui.add_enabled(false, egui::Button::new("✏ Edit"));
                } else if event.recurrence_rule.is_some() {
                    if ui.button("✏ Edit This Occurrence").clicked() {
                        occurrence_to_edit = Some(event.clone());
                        ui.ctx().memory_mut(|mem| {
                            mem.data.remove_temp::<i64>(popup_event_id_key);
                        });
                        ui.memory_mut(|mem| mem.close_popup());
                    }
                    if ui.button("✏ Edit All Occurrences").clicked() {
                        if let Some(id) = event.id {
                            *event_to_edit = Some(id);
                            *show_event_dialog = true;
                            *event_dialog_date = Some(date);
                        }
                        ui.ctx().memory_mut(|mem| {
                            mem.data.remove_temp::<i64>(popup_event_id_key);
                        });
                        ui.memory_mut(|mem| mem.close_popup());
                    }
                } else if ui.button("✏ Edit").clicked() {
                    if let Some(id) = event.id {
                        *event_to_edit = Some(id);
                        *show_event_dialog = true;
                        *event_dialog_date = Some(date);
                    }
                    ui.ctx().memory_mut(|mem| {
                        mem.data.remove_temp::<i64>(popup_event_id_key);
                    });
                    ui.memory_mut(|mem| mem.close_popup());
                }

                // Show countdown option prominently for future events
                match countdown_menu_state(&event, active_countdown_events, Local::now()) {
                    CountdownMenuState::Hidden => {}
                    CountdownMenuState::Active => {
                        ui.label(
                            egui::RichText::new("⏱ Countdown active")
                                .italics()
                                .color(Color32::from_rgb(100, 200, 100))
                                .size(11.0),
                        );
                        ui.separator();
                    }
                    CountdownMenuState::Available => {
                        let categories = ui
                            .ctx()
                            .data(|data| {
                                data.get_temp::<CountdownCategoriesCache>(egui::Id::new(
                                    COUNTDOWN_CATEGORIES_CACHE_ID,
                                ))
                            })
                            .map(|c| c.0)
                            .unwrap_or_default();

                        let mut created = false;

                        if categories.len() <= 1 {
                            if ui.button("⏱ Create Countdown").clicked() {
                                countdown_requests
                                    .push(countdown_request_for_month_event(&event, database));
                                created = true;
                            }
                        } else {
                            ui.menu_button("⏱ Create Countdown", |ui| {
                                for (cat_id, cat_name) in &categories {
                                    if ui.button(cat_name).clicked() {
                                        let mut req =
                                            countdown_request_for_month_event(&event, database);
                                        req.category_id = Some(*cat_id);
                                        countdown_requests.push(req);
                                        created = true;
                                        ui.close_menu();
                                    }
                                }
                            });
                        }

                        if created {
                            ui.ctx().memory_mut(|mem| {
                                mem.data.remove_temp::<i64>(popup_event_id_key);
                            });
                            ui.memory_mut(|mem| mem.close_popup());
                        }
                        ui.separator();
                    }
                }

                if event_is_synced {
                    if event.recurrence_rule.is_some() {
                        ui.add_enabled(false, egui::Button::new("🗑 Delete This Occurrence"));
                        ui.add_enabled(false, egui::Button::new("🗑 Delete All Occurrences"));
                    } else {
                        ui.add_enabled(false, egui::Button::new("🗑 Delete"));
                    }
                } else if event.recurrence_rule.is_some() {
                    if ui.button("🗑 Delete This Occurrence").clicked() {
                        if let Some(id) = event.id {
                            delete_confirm_request = Some(DeleteConfirmRequest {
                                event_id: id,
                                event_title: event.title.clone(),
                                occurrence_only: true,
                                occurrence_date: Some(event.start),
                            });
                            ui.ctx().memory_mut(|mem| {
                                mem.data.remove_temp::<i64>(popup_event_id_key);
                            });
                        }
                        ui.memory_mut(|mem| mem.close_popup());
                    }
                    if ui.button("🗑 Delete All Occurrences").clicked() {
                        if let Some(id) = event.id {
                            delete_confirm_request = Some(DeleteConfirmRequest {
                                event_id: id,
                                event_title: event.title.clone(),
                                occurrence_only: false,
                                occurrence_date: None,
                            });
                            ui.ctx().memory_mut(|mem| {
                                mem.data.remove_temp::<i64>(popup_event_id_key);
                            });
                        }
                        ui.memory_mut(|mem| mem.close_popup());
                    }
                } else if ui.button("🗑 Delete").clicked() {
                    if let Some(id) = event.id {
                        delete_confirm_request = Some(DeleteConfirmRequest {
                            event_id: id,
                            event_title: event.title.clone(),
                            occurrence_only: false,
                            occurrence_date: None,
                        });
                        ui.ctx().memory_mut(|mem| {
                            mem.data.remove_temp::<i64>(popup_event_id_key);
                        });
                    }
                    ui.memory_mut(|mem| mem.close_popup());
                }
            } else {
                ui.label("Create event");
                ui.separator();

                if ui.button("📅 New Event").clicked() {
                    *show_event_dialog = true;
                    *event_dialog_date = Some(date);
                    *event_dialog_recurrence = None;
                    ui.memory_mut(|mem| mem.close_popup());
                }

                if ui.button("🔄 New Recurring Event").clicked() {
                    *show_event_dialog = true;
                    *event_dialog_date = Some(date);
                    *event_dialog_recurrence = Some("FREQ=MONTHLY".to_string());
                    ui.memory_mut(|mem| mem.close_popup());
                }

                // Only the open creation menu needs templates. Each day renders this cell.
                let templates: Vec<EventTemplate> = TemplateService::new(database.connection())
                    .list_all()
                    .unwrap_or_default();
                if !templates.is_empty() {
                    ui.separator();
                    ui.menu_button("📋 From Template", |ui| {
                        for template in &templates {
                            let label = template.name.to_string();
                            if ui
                                .button(&label)
                                .on_hover_text(format!(
                                    "Create '{}' event\nDuration: {}",
                                    template.title,
                                    if template.all_day {
                                        "All day".to_string()
                                    } else {
                                        let h = template.duration_minutes / 60;
                                        let m = template.duration_minutes % 60;
                                        if h > 0 && m > 0 {
                                            format!("{}h {}m", h, m)
                                        } else if h > 0 {
                                            format!("{}h", h)
                                        } else {
                                            format!("{}m", m)
                                        }
                                    }
                                ))
                                .clicked()
                            {
                                if let Some(id) = template.id {
                                    ui.ctx().memory_mut(|mem| {
                                        mem.data.insert_temp(popup_id.with("pending_template"), id);
                                    });
                                }
                                ui.memory_mut(|mem| mem.close_popup());
                            }
                        }
                    });
                }
            }
        },
    );

    let popup_open = ui.memory(|mem| mem.is_popup_open(popup_id));
    if !popup_open {
        ui.ctx().memory_mut(|mem| {
            mem.data.remove_temp::<i64>(popup_event_id_key);
        });
    }

    // Build template action if one was selected
    let template_action =
        pending_template.map(|template_id| MonthViewAction::CreateFromTemplate(template_id, date));

    MonthContextMenuResult {
        delete_confirm_request,
        template_action,
        occurrence_to_edit,
    }
}
