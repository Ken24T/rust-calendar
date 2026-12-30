//! Calendar account, subscription and sync history controls in Settings.

mod account;
mod outlook;
mod outlook_edits;
mod source;
mod write_back;

use crate::models::calendar_source::{
    CalendarSource, GOOGLE_ICS_SOURCE_TYPE, SYNC_CAPABILITY_READ_ONLY, SYNC_CAPABILITY_READ_WRITE,
};
use crate::models::settings::Settings;
use crate::services::calendar_sync::engine::SyncRunResult;
use crate::services::calendar_sync::{CalendarSourceService, SyncRunDiagnostics};
use crate::services::database::Database;
use egui::{Color32, RichText};
use source::CalendarSourceDraft;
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
    new_source_name: String,
    new_source_url: String,
    new_source_poll_interval: i64,
    new_source_sync_past_days: i64,
    new_source_sync_future_days: i64,
    new_source_sync_capability: String,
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
        use zeroize::Zeroize;
        self.account.clear_draft();
        self.outlook.cancel();
        self.edit_controls = Default::default();
        self.new_source_url.zeroize();
        self.source_drafts.clear();
    }

    pub(crate) fn has_active_worker(&self) -> bool {
        self.source_sync_result_rx.is_some() || self.account.busy() || self.outlook.busy()
    }

    pub fn new() -> Self {
        Self {
            new_source_poll_interval: 15,
            new_source_sync_past_days: 90,
            new_source_sync_future_days: 365,
            new_source_sync_capability: SYNC_CAPABILITY_READ_ONLY.to_string(),
            ..Self::default()
        }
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
                let action = match kind {
                    SyncJobKind::Preview => "Preview",
                    SyncJobKind::Apply => "Sync",
                };

                state.source_status_message = Some(format!(
                    "{} complete for '{}': +{} ~{} -{} ={} conflicts:{} skipped:{} errors:{} ({} ms)",
                    action,
                    source_name,
                    summary.created,
                    summary.updated,
                    summary.deleted,
                    summary.unchanged,
                    summary.conflicts,
                    summary.skipped_missing_uid
                        + summary.skipped_duplicate_uid
                        + summary.skipped_filtered,
                    summary.error_count,
                    summary.duration_ms,
                ));
            }
            Ok(Err(err)) => {
                // A delete can be confirmed before the next calendar read fails.
                changed |= state.source_sync_may_send_edits;
                state.source_sync_result_rx = None;
                state.source_sync_in_progress_id = None;
                state.source_status_message = None;
                state.source_error_message = Some(format!("Sync failed: {}", err));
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
    label_width: f32,
    settings: &mut Settings,
    database: &Database,
    state: &mut CalendarSyncState,
) {
    let syncing = state.scheduled_active || state.source_sync_result_rx.is_some();
    ui.add_enabled_ui(!syncing && !state.outlook.busy(), |ui| {
        state.account.render(ui, database)
    });
    ui.add_space(8.0);
    ui.add_enabled_ui(!syncing && !state.account.busy(), |ui| {
        state.outlook.render_add(ui, database)
    });
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(8.0);

    ui.heading("Calendar Sync");
    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(label_width, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label("Startup delay:");
            },
        );
        ui.add(
            egui::DragValue::new(&mut settings.sync_startup_delay_minutes)
                .range(0..=1440)
                .speed(1)
                .suffix(" min"),
        );
        ui.label("(applies on app launch)");
    });

    ui.add_space(6.0);

    if let Some(message) = &state.source_status_message {
        ui.colored_label(Color32::LIGHT_GREEN, message);
    }
    if let Some(message) = &state.source_error_message {
        ui.colored_label(Color32::LIGHT_RED, message);
    }

    if state.scheduled_active {
        ui.label("Scheduled sync is running. Source controls will be available when it finishes.");
    }
    ui.add_enabled_ui(
        !state.scheduled_active && !state.has_active_worker(),
        |ui| {
            render_sources(ui, label_width, database, state);
        },
    );
}

fn render_sources(
    ui: &mut egui::Ui,
    label_width: f32,
    database: &Database,
    state: &mut CalendarSyncState,
) {
    let source_service = CalendarSourceService::new(database.connection());
    let sources = match source_service.list_all() {
        Ok(list) => list,
        Err(err) => {
            ui.colored_label(
                Color32::LIGHT_RED,
                format!("Failed to load calendar sources: {}", err),
            );
            Vec::new()
        }
    };

    render_add_source(ui, label_width, &source_service, state);
    ui.add_space(8.0);
    ui.label(RichText::new("Configured Sources").strong());

    for source in &sources {
        let Some(source_id) = source.id else {
            continue;
        };

        ui.push_id(source_id, |ui| {
            ui.group(|ui| {
                if source.is_outlook() && !state.outlook.render_account(ui, database, source_id) {
                    return;
                }
                if source.is_outlook() && state.outlook_edits(ui, database, source, source_id) {
                    return;
                }
                if state.render_source_actions(ui, database, source, source_id) {
                    return;
                }
                if let Some(status) = &source.last_sync_status {
                    ui.label(format!("Last status: {status}"));
                }

                // Newest first. Keep history and summary on the same read even if
                // a worker commits another run while this source is being drawn.
                let runs = source_service
                    .list_recent_sync_runs(source_id, 3)
                    .unwrap_or_else(|err| {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            format!("Failed to load sync history: {err}"),
                        );
                        Vec::new()
                    });
                render_recent_runs(ui, &runs);
                ui.label(format!("Capability: {}", source.sync_capability));
                if !source.is_outlook() && source.sync_capability == SYNC_CAPABILITY_READ_WRITE {
                    write_back::render(ui, database, state, source_id);
                }
                render_last_sync(ui, source, runs.first());
            })
        });

        ui.add_space(6.0);
    }
}

fn render_add_source(
    ui: &mut egui::Ui,
    label_width: f32,
    source_service: &CalendarSourceService<'_>,
    state: &mut CalendarSyncState,
) {
    ui.label(RichText::new("Add Google Calendar source").strong());
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(label_width, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label("Name:");
            },
        );
        ui.add_sized(
            [180.0, 20.0],
            egui::TextEdit::singleline(&mut state.new_source_name),
        );
    });

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(label_width, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label("Write-back:");
            },
        );

        let mut write_back_enabled = state.new_source_sync_capability == SYNC_CAPABILITY_READ_WRITE;
        if ui
            .checkbox(&mut write_back_enabled, "Read/write (send edits to Google)")
            .changed()
        {
            state.new_source_sync_capability = if write_back_enabled {
                SYNC_CAPABILITY_READ_WRITE.to_string()
            } else {
                SYNC_CAPABILITY_READ_ONLY.to_string()
            };
        }
    });

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(label_width, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label("Private ICS URL:");
            },
        );
        ui.add_sized(
            [360.0, 20.0],
            egui::TextEdit::singleline(&mut state.new_source_url).password(true),
        );
    });

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(label_width, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label("Poll interval:");
            },
        );
        ui.add(
            egui::DragValue::new(&mut state.new_source_poll_interval)
                .range(1..=1440)
                .speed(1)
                .suffix(" min"),
        );
    });

    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::Vec2::new(label_width, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.label("Sync window:");
            },
        );
        ui.label("Past");
        ui.add(
            egui::DragValue::new(&mut state.new_source_sync_past_days)
                .range(0..=3650)
                .speed(1)
                .suffix(" d"),
        );
        ui.label("Future");
        ui.add(
            egui::DragValue::new(&mut state.new_source_sync_future_days)
                .range(1..=3650)
                .speed(1)
                .suffix(" d"),
        );

        if ui.button("Add Source").clicked() {
            state.source_status_message = None;
            state.source_error_message = None;

            let new_source = CalendarSource {
                id: None,
                name: state.new_source_name.trim().to_string(),
                source_type: GOOGLE_ICS_SOURCE_TYPE.to_string(),
                ics_url: state.new_source_url.trim().to_string(),
                enabled: true,
                poll_interval_minutes: state.new_source_poll_interval,
                sync_past_days: state.new_source_sync_past_days,
                sync_future_days: state.new_source_sync_future_days,
                sync_capability: state.new_source_sync_capability.clone(),
                api_sync_token: None,
                last_push_at: None,
                last_sync_at: None,
                last_sync_status: None,
                last_error: None,
            };

            match source_service.create(new_source) {
                Ok(created) => {
                    state.sources_changed = true;
                    state.new_source_name.clear();
                    zeroize::Zeroize::zeroize(&mut state.new_source_url);
                    state.new_source_poll_interval = 15;
                    state.new_source_sync_past_days = 90;
                    state.new_source_sync_future_days = 365;
                    state.new_source_sync_capability = SYNC_CAPABILITY_READ_ONLY.to_string();
                    state.source_status_message = Some(format!("Added source '{}'", created.name));
                }
                Err(err) => {
                    state.source_error_message = Some(format!("Failed to add source: {}", err));
                }
            }
        }
    });
}

fn render_recent_runs(ui: &mut egui::Ui, runs: &[SyncRunDiagnostics]) {
    if runs.is_empty() {
        return;
    }
    ui.label("Recent sync runs:");
    for run in runs {
        let mut summary = format!(
            "{} | {} ms | +{} ~{} -{} ={} skip {} err {}",
            run.status,
            run.duration_ms,
            run.created_count,
            run.updated_count,
            run.deleted_count,
            run.unchanged_count,
            run.skipped_count,
            run.error_count,
        );
        if let Some(error_message) = run.error_message.as_deref() {
            summary.push_str(" | ");
            summary.push_str(error_message);
        }
        ui.small(summary);
    }
}

fn render_last_sync(
    ui: &mut egui::Ui,
    source: &CalendarSource,
    latest: Option<&SyncRunDiagnostics>,
) {
    if let Some(last_sync_at) = &source.last_sync_at {
        ui.label(format!("Last sync: {last_sync_at}"));
    }
    if let Some(last_push_at) = &source.last_push_at {
        ui.label(format!("Last push: {last_push_at}"));
    }
    if let Some(last_error) = &source.last_error {
        ui.colored_label(Color32::LIGHT_RED, format!("Last error: {last_error}"));
    }

    if let Some(run) = latest {
        ui.label(format!("Last duration: {} ms", run.duration_ms));
        ui.label(format!(
            "Last run summary: +{} ~{} -{} ={} skipped:{} errors:{}",
            run.created_count,
            run.updated_count,
            run.deleted_count,
            run.unchanged_count,
            run.skipped_count,
            run.error_count,
        ));
    }
}

#[cfg(test)]
mod tests;
