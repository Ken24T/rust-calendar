//! Calendar account, subscription and sync history controls in Settings.

mod account;
mod fields;
mod history;
mod outlook;
mod outlook_edits;
mod source;
mod write_back;

use crate::models::calendar_source::{CalendarSource, SYNC_CAPABILITY_READ_WRITE};
use crate::models::settings::Settings;
use crate::services::calendar_sync::engine::SyncRunResult;
use crate::services::calendar_sync::{CalendarSourceService, SyncRunDiagnostics};
use crate::services::database::Database;
use egui::{Color32, RichText};
use fields::CalendarSourceDraft;
use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

#[derive(Clone, Copy)]
enum SyncJobKind {
    Preview,
    Apply,
}

type SyncWorkerMessage = Result<(String, SyncJobKind, SyncRunResult), String>;

/// Mutable state for the calendar sync section of the settings dialog.
#[derive(Default)]
pub struct CalendarSyncState {
    pub(crate) scheduled_active: bool,
    pub(crate) sources_changed: bool,
    source_drafts: BTreeMap<i64, CalendarSourceDraft>,
    new_source: Option<CalendarSourceDraft>,
    source_status_message: Option<String>,
    source_error_message: Option<String>,
    source_sync_in_progress_id: Option<i64>,
    source_sync_may_send_edits: bool,
    source_sync_result_rx: Option<Receiver<SyncWorkerMessage>>,
    account: account::AccountState,
    outlook: outlook::OutlookState,
    edit_controls: outlook_edits::EditControls,
    refresh_cards: bool,
}

impl CalendarSyncState {
    pub(super) fn clear_private_drafts(&mut self) {
        self.account.clear_draft();
        self.outlook.cancel();
        self.edit_controls = Default::default();
        self.new_source = None;
        self.source_drafts.clear();
    }

    pub(crate) fn has_active_worker(&self) -> bool {
        self.source_sync_result_rx.is_some() || self.account.busy() || self.outlook.busy()
    }

    pub fn new() -> Self {
        Self::default()
    }
}

/// Poll for completed sync results from background threads.
///
/// Returns true when a sync or a discarded edit may have changed linked events.
pub fn poll_sync_result(ctx: &egui::Context, state: &mut CalendarSyncState) -> bool {
    let mut changed = std::mem::take(&mut state.refresh_cards);
    if let Some(rx) = &state.source_sync_result_rx {
        match rx.try_recv() {
            Ok(Ok((source_name, kind, summary))) => {
                state.source_sync_result_rx = None;
                state.source_sync_in_progress_id = None;
                state.source_error_message = None;

                changed |= matches!(kind, SyncJobKind::Apply) && summary.affects_linked_events();
                state.source_status_message =
                    Some(history::completion(&source_name, kind, &summary));
            }
            Ok(Err(err)) => {
                // A delete can be confirmed before the next calendar read fails.
                changed |= state.source_sync_may_send_edits;
                state.source_sync_result_rx = None;
                state.source_sync_in_progress_id = None;
                state.source_status_message = None;
                state.source_error_message =
                    Some(format!("Sync failed. {}", history::error_text(&err)));
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            Err(TryRecvError::Disconnected) => {
                changed |= state.source_sync_may_send_edits;
                state.source_sync_result_rx = None;
                state.source_sync_in_progress_id = None;
                state.source_status_message = None;
                state.source_error_message =
                    Some("Sync worker disconnected unexpectedly".to_string());
            }
        }
    }

    state.account.poll(ctx);
    state.poll_outlook(ctx);
    changed
}

/// Render the Calendar Sync section of the settings dialog.
pub fn render_calendar_sync_section(
    ui: &mut egui::Ui,
    settings: &mut Settings,
    database: &Database,
    state: &mut CalendarSyncState,
) {
    let clock = history::Clock::new(&settings.time_format);
    ui.scope(|ui| {
        // Leave room for the floating Settings scrollbar beside full-width fields.
        ui.set_max_width((ui.available_width() - ui.spacing().scroll.bar_width).max(1.0));
        ui.spacing_mut().item_spacing.y = 6.0;
        let visuals = ui.visuals_mut();
        if visuals.dark_mode {
            visuals.error_fg_color = Color32::from_rgb(255, 155, 151);
            visuals.warn_fg_color = Color32::from_rgb(255, 202, 103);
        } else {
            visuals.error_fg_color = Color32::from_rgb(166, 34, 34);
            visuals.warn_fg_color = Color32::from_rgb(128, 73, 0);
        }
        ui.heading("Calendar Sync");
        ui.horizontal_wrapped(|ui| {
            ui.label("Wait");
            ui.add(
                egui::DragValue::new(&mut settings.sync_startup_delay_minutes)
                    .range(0..=1440)
                    .suffix(" min"),
            )
            .on_hover_text("Choose Save to keep this delay. Set it to 0 for no delay.");
            ui.label("after startup before syncing");
        });
        if let Some(message) = &state.source_status_message {
            ui.label(message);
        }
        if let Some(message) = &state.source_error_message {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        if state.scheduled_active {
            ui.label("Syncing calendars. You can make changes when sync finishes.");
        }

        ui.add_enabled_ui(
            !state.scheduled_active && !state.has_active_worker(),
            |ui| {
                render_sources(ui, database, state, clock);
            },
        );

        ui.add_space(6.0);
        ui.separator();
        let syncing = state.scheduled_active || state.source_sync_result_rx.is_some();
        ui.add_enabled_ui(!syncing && !state.outlook.busy(), |ui| {
            state.account.render(ui, database, clock)
        });
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        ui.add_enabled_ui(!syncing && !state.account.busy(), |ui| {
            state.outlook.render_add(ui, database)
        });
    });
}

fn render_sources(
    ui: &mut egui::Ui,
    database: &Database,
    state: &mut CalendarSyncState,
    clock: history::Clock,
) {
    let service = CalendarSourceService::new(database.connection());
    let sources = match service.list_all() {
        Ok(list) => list,
        Err(err) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Could not load calendars. {err}"),
            );
            Vec::new()
        }
    };

    for source in &sources {
        let Some(id) = source.id else { continue };
        ui.push_id(id, |ui| {
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                if source.is_outlook() {
                    if !state.outlook.render_account(ui, database, id)
                        || state.outlook_edits(ui, database, source, id)
                    {
                        return;
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&source.name).strong().size(16.0));
                        let access = if source.sync_capability == SYNC_CAPABILITY_READ_WRITE {
                            "Read and write"
                        } else {
                            "Read only"
                        };
                        ui.label("·");
                        ui.label(access);
                        if source.enabled {
                            ui.label(format!("·  Every {} min", source.poll_interval_minutes));
                        } else {
                            ui.strong("·  Paused");
                        }
                    });
                    fields::link_warning(ui, source);
                }

                // History and the summary must refer to the same worker commit.
                let runs = service.list_recent_sync_runs(id, 3).unwrap_or_else(|err| {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        format!("Could not load sync history. {err}"),
                    );
                    Vec::new()
                });
                history::summary(ui, source, runs.first(), clock);
                if state.render_source_actions(ui, database, source, id) {
                    return;
                }
                if !source.is_outlook() && source.sync_capability == SYNC_CAPABILITY_READ_WRITE {
                    write_back::render(ui, database, state, id);
                }
                history::details(ui, &runs, clock);
            });
        });
    }

    ui.push_id("add_google", |ui| state.render_add_source(ui, &service));
}

#[cfg(test)]
mod tests;
