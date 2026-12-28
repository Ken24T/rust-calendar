//! Calendar sync settings section for the settings dialog.
//!
//! Handles Google Calendar ICS source management: adding, editing,
//! deleting sources and triggering manual sync operations.

use crate::models::calendar_source::{CalendarSource, GOOGLE_ICS_SOURCE_TYPE};
use crate::models::calendar_source::{SYNC_CAPABILITY_READ_ONLY, SYNC_CAPABILITY_READ_WRITE};
mod account;
use crate::models::settings::Settings;
use crate::models::sync_conflict::{
    SYNC_CONFLICT_REASON_LOCAL_CREATE_PENDING, SYNC_CONFLICT_REASON_LOCAL_DELETE_PENDING,
    SYNC_CONFLICT_REASON_LOCAL_UPDATE_PENDING, SYNC_CONFLICT_RESOLUTION_REMOTE_WINS,
    SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL,
};
use crate::services::calendar_sync::engine::{CalendarSyncEngine, SyncRunResult};
use crate::services::calendar_sync::CalendarSourceService;
use crate::services::database::Database;
use crate::services::outbound_sync::OutboundSyncService;
use crate::services::sync_conflict::SyncConflictService;
use egui::{Color32, RichText};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

/// Draft state for editing an existing calendar source inline.
#[derive(Default)]
struct CalendarSourceDraft {
    name: String,
    ics_url: String,
    poll_interval_minutes: i64,
    sync_past_days: i64,
    sync_future_days: i64,
    sync_capability: String,
    enabled: bool,
}

#[derive(Clone, Copy)]
enum SyncJobKind {
    Preview,
    Apply,
}

type SyncWorkerMessage = Result<(String, SyncJobKind, SyncRunResult), String>;

/// Mutable state for the calendar sync section of the settings dialog.
#[derive(Default)]
pub struct CalendarSyncState {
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
    source_sync_result_rx: Option<Receiver<SyncWorkerMessage>>,
    account: account::AccountState,
}

impl CalendarSyncState {
    pub(super) fn clear_private_drafts(&mut self) {
        use zeroize::Zeroize;
        self.account.clear_draft();
        self.new_source_url.zeroize();
        for draft in self.source_drafts.values_mut() {
            draft.ics_url.zeroize();
        }
    }

    pub(crate) fn has_active_worker(&self) -> bool {
        self.source_sync_result_rx.is_some() || self.account.busy()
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
/// Returns true when an applied sync changed events linked to open cards.
pub fn poll_sync_result(ctx: &egui::Context, state: &mut CalendarSyncState) -> bool {
    let mut changed = false;
    if let Some(rx) = &state.source_sync_result_rx {
        match rx.try_recv() {
            Ok(Ok((source_name, kind, summary))) => {
                state.source_sync_result_rx = None;
                state.source_sync_in_progress_id = None;
                state.source_error_message = None;

                changed = matches!(kind, SyncJobKind::Apply) && summary.affects_linked_events();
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
                state.source_sync_result_rx = None;
                state.source_sync_in_progress_id = None;
                state.source_status_message = None;
                state.source_error_message = Some(format!("Sync failed: {}", err));
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
            Err(TryRecvError::Disconnected) => {
                state.source_sync_result_rx = None;
                state.source_sync_in_progress_id = None;
                state.source_status_message = None;
                state.source_error_message =
                    Some("Sync worker disconnected unexpectedly".to_string());
            }
        }
    }

    state.account.poll(ctx);
    changed
}

/// Render the Google Calendar Sync section of the settings dialog.
pub fn render_calendar_sync_section(
    ui: &mut egui::Ui,
    label_width: f32,
    settings: &mut Settings,
    database: &Database,
    state: &mut CalendarSyncState,
) {
    state.account.render(ui, database);
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(8.0);

    ui.heading("Google Calendar Sync");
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

    let source_service = CalendarSourceService::new(database.connection());
    let outbound_service = OutboundSyncService::new(database.connection());
    let conflict_service = SyncConflictService::new(database.connection());
    let mut sources = match source_service.list_all() {
        Ok(list) => list,
        Err(err) => {
            ui.colored_label(
                Color32::LIGHT_RED,
                format!("Failed to load calendar sources: {}", err),
            );
            Vec::new()
        }
    };

    // Add new source form
    ui.label(RichText::new("Add Source").strong());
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
            .checkbox(&mut write_back_enabled, "Enable read/write sync preview")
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

    ui.add_space(8.0);
    ui.label(RichText::new("Configured Sources").strong());

    // Render each configured source
    let mut deleted_source_ids: Vec<i64> = Vec::new();

    for source in &mut sources {
        let Some(source_id) = source.id else {
            continue;
        };

        let draft = state
            .source_drafts
            .entry(source_id)
            .or_insert_with(|| CalendarSourceDraft {
                name: source.name.clone(),
                ics_url: String::new(),
                poll_interval_minutes: source.poll_interval_minutes,
                sync_past_days: source.sync_past_days,
                sync_future_days: source.sync_future_days,
                sync_capability: source.sync_capability.clone(),
                enabled: source.enabled,
            });

        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut draft.enabled, "Enabled");
                ui.label("Name:");
                ui.add_sized([140.0, 20.0], egui::TextEdit::singleline(&mut draft.name));
            });

            if crate::services::calendar_sync::links::needs_protection(&source.ics_url) {
                ui.colored_label(ui.visuals().warn_fg_color, "Private link awaiting protection. Unlock the desktop credential store and select Update.");
            } else if source.ics_url == crate::services::calendar_sync::links::MISSING_FEED {
                ui.colored_label(ui.visuals().warn_fg_color, "Re-enter this calendar's private link to resume sync.");
            }

            ui.horizontal(|ui| {
                ui.label("ICS URL:");
                ui.add_sized(
                    [390.0, 20.0],
                    egui::TextEdit::singleline(&mut draft.ics_url).password(true).hint_text("Leave blank to keep the saved link"),
                );
            });

            ui.horizontal(|ui| {
                ui.label("Poll:");
                ui.add(
                    egui::DragValue::new(&mut draft.poll_interval_minutes)
                        .range(1..=1440)
                        .speed(1)
                        .suffix(" min"),
                );

                ui.label("Past:");
                ui.add(
                    egui::DragValue::new(&mut draft.sync_past_days)
                        .range(0..=3650)
                        .speed(1)
                        .suffix(" d"),
                );

                ui.label("Future:");
                ui.add(
                    egui::DragValue::new(&mut draft.sync_future_days)
                        .range(1..=3650)
                        .speed(1)
                        .suffix(" d"),
                );

                let mut write_back_enabled = draft.sync_capability == SYNC_CAPABILITY_READ_WRITE;
                if ui.checkbox(&mut write_back_enabled, "Read/write").changed() {
                    draft.sync_capability = if write_back_enabled {
                        SYNC_CAPABILITY_READ_WRITE.to_string()
                    } else {
                        SYNC_CAPABILITY_READ_ONLY.to_string()
                    };
                }

                if ui.button("Update").clicked() {
                    state.source_status_message = None;
                    state.source_error_message = None;

                    let updated = CalendarSource {
                        id: Some(source_id),
                        name: draft.name.trim().to_string(),
                        source_type: GOOGLE_ICS_SOURCE_TYPE.to_string(),
                        ics_url: if draft.ics_url.trim().is_empty() {
                            source.ics_url.clone()
                        } else { draft.ics_url.trim().to_owned() },
                        enabled: draft.enabled,
                        poll_interval_minutes: draft.poll_interval_minutes,
                        sync_past_days: draft.sync_past_days,
                        sync_future_days: draft.sync_future_days,
                        sync_capability: draft.sync_capability.clone(),
                        api_sync_token: source.api_sync_token.clone(),
                        last_push_at: source.last_push_at.clone(),
                        last_sync_at: source.last_sync_at.clone(),
                        last_sync_status: source.last_sync_status.clone(),
                        last_error: source.last_error.clone(),
                    };

                    match source_service.update(&updated) {
                        Ok(_) => {
                            zeroize::Zeroize::zeroize(&mut draft.ics_url);
                            state.source_status_message =
                                Some(format!("Updated source '{}'", updated.name));
                        }
                        Err(err) => {
                            state.source_error_message =
                                Some(format!("Failed to update source: {}", err));
                        }
                    }
                }

                let sync_in_progress = state.source_sync_in_progress_id == Some(source_id);
                let any_sync_in_progress = state.source_sync_in_progress_id.is_some();
                let sync_button_text = if sync_in_progress {
                    "Running..."
                } else {
                    "Sync Now"
                };

                if ui
                    .add_enabled(!any_sync_in_progress, egui::Button::new("Preview Sync"))
                    .clicked()
                {
                    state.source_error_message = None;
                    state.source_sync_in_progress_id = Some(source_id);

                    let source_name = draft.name.clone();
                    state.source_status_message = Some(format!("Previewing '{}'...", source_name));

                    let db_path = database.path().to_string();
                    let (tx, rx) = mpsc::channel();
                    state.source_sync_result_rx = Some(rx);

                    thread::spawn(move || {
                        let result = (|| -> SyncWorkerMessage {
                            let db = Database::new(&db_path).map_err(|err| err.to_string())?;
                            let engine = CalendarSyncEngine::new(db.connection())
                                .map_err(|err| err.to_string())?;
                            let summary = engine
                                .preview_source(source_id)
                                .map_err(|err| err.to_string())?;
                            Ok((source_name, SyncJobKind::Preview, summary))
                        })();

                        let _ = tx.send(result);
                    });
                }

                if ui
                    .add_enabled(!any_sync_in_progress, egui::Button::new(sync_button_text))
                    .clicked()
                {
                    state.source_error_message = None;
                    state.source_sync_in_progress_id = Some(source_id);

                    let source_name = draft.name.clone();
                    state.source_status_message = Some(format!("Syncing '{}'...", source_name));

                    let db_path = database.path().to_string();
                    let (tx, rx) = mpsc::channel();
                    state.source_sync_result_rx = Some(rx);

                    thread::spawn(move || {
                        let result = (|| -> SyncWorkerMessage {
                            let db = Database::new(&db_path).map_err(|err| err.to_string())?;
                            let engine = CalendarSyncEngine::new(db.connection())
                                .map_err(|err| err.to_string())?;
                            let summary = engine
                                .sync_source(source_id)
                                .map_err(|err| err.to_string())?;
                            Ok((source_name, SyncJobKind::Apply, summary))
                        })();

                        let _ = tx.send(result);
                    });
                }

                if ui.button("Delete").clicked() {
                    state.source_status_message = None;
                    state.source_error_message = None;

                    match source_service.delete(source_id) {
                        Ok(_) => {
                            deleted_source_ids.push(source_id);
                            state.source_status_message = Some("Source deleted".to_string());
                        }
                        Err(err) => {
                            state.source_error_message =
                                Some(format!("Failed to delete source: {}", err));
                        }
                    }
                }
            });

            if let Some(status) = &source.last_sync_status {
                ui.label(format!("Last status: {}", status));
            }
            match source_service.list_recent_sync_runs(source_id, 3) {
                Ok(sync_runs) if !sync_runs.is_empty() => {
                    ui.label("Recent sync runs:");
                    for run in sync_runs {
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
                            summary.push_str(&format!(" | {}", error_message));
                        }

                        ui.small(summary);
                    }
                }
                Ok(_) => {}
                Err(err) => {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        format!("Failed to load sync history: {}", err),
                    );
                }
            }
            ui.label(format!("Capability: {}", source.sync_capability));
            if source.sync_capability == SYNC_CAPABILITY_READ_WRITE {
                match outbound_service.queue_stats_for_source(source_id) {
                    Ok(stats) => {
                        ui.label(format!(
                            "Outbound queue: pending {} processing {} failed {} completed {}",
                            stats.pending, stats.processing, stats.failed, stats.completed
                        ));

                        if stats.failed > 0 {
                            let failed_ops = outbound_service
                                .list_failed_for_source(source_id, 1)
                                .ok();

                            if ui.button("Retry Failed Pushes").clicked() {
                                match outbound_service.reset_failed_for_source(source_id) {
                                    Ok(reset_count) => {
                                        state.source_status_message = Some(if reset_count > 0 {
                                            format!(
                                                "Reset {} failed outbound operation(s) to pending",
                                                reset_count
                                            )
                                        } else {
                                            "No pushes to retry. Check for open conflicts or broken mappings."
                                                .to_string()
                                        });
                                        state.source_error_message = None;
                                    }
                                    Err(err) => {
                                        state.source_error_message = Some(format!(
                                            "Failed to reset outbound queue: {}",
                                            err
                                        ));
                                    }
                                }
                            }

                            if let Some(failed_ops) = failed_ops.as_ref() {
                                if let Some(last_failed) = failed_ops.first() {
                                    if let Some(error) = &last_failed.last_error {
                                        ui.colored_label(
                                            Color32::LIGHT_RED,
                                            format!("Last outbound error: {}", error),
                                        );

                                        if OutboundSyncService::is_broken_remote_metadata_error(error)
                                        {
                                            if let Some(operation_id) = last_failed.id {
                                                if ui.button("Disconnect Broken Mapping").clicked() {
                                                    match outbound_service
                                                        .resolve_broken_mapping_failure(operation_id)
                                                    {
                                                        Ok(()) => {
                                                            state.source_status_message = Some(
                                                                "Cleared broken sync mapping; the local event remains and is no longer linked to this source"
                                                                    .to_string(),
                                                            );
                                                            state.source_error_message = None;
                                                        }
                                                        Err(err) => {
                                                            state.source_error_message = Some(format!(
                                                                "Failed to clear broken sync mapping: {}",
                                                                err
                                                            ));
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Err(err) => {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            format!("Failed to load outbound queue stats: {}", err),
                        );
                    }
                }

                match conflict_service.count_open_for_source(source_id) {
                    Ok(open_conflicts) => {
                        ui.label(format!("Open conflicts: {}", open_conflicts));

                        if open_conflicts > 0 {
                            match conflict_service.list_open_for_source(source_id, 3) {
                                Ok(conflicts) => {
                                    for conflict in conflicts {
                                        ui.group(|ui| {
                                            ui.label(format!(
                                                "Conflict for {}: {}",
                                                conflict.external_uid,
                                                describe_sync_conflict(
                                                    &conflict.reason,
                                                    &conflict.remote_change_type,
                                                )
                                            ));

                                            if let Some(resolution) = &conflict.resolution {
                                                ui.label(format!(
                                                    "Automatic outcome: {}",
                                                    describe_conflict_resolution(resolution)
                                                ));
                                            }

                                            ui.horizontal(|ui| {
                                                if ui.button("Keep Remote").clicked() {
                                                    match conflict.id {
                                                        Some(conflict_id) => {
                                                            match conflict_service.mark_resolved(
                                                                conflict_id,
                                                                SYNC_CONFLICT_RESOLUTION_REMOTE_WINS,
                                                            ) {
                                                                Ok(()) => {
                                                                    state.source_status_message = Some(
                                                                        format!(
                                                                            "Resolved conflict for '{}' by keeping the remote version",
                                                                            conflict.external_uid
                                                                        ),
                                                                    );
                                                                    state.source_error_message = None;
                                                                }
                                                                Err(err) => {
                                                                    state.source_error_message = Some(format!(
                                                                        "Failed to resolve conflict: {}",
                                                                        err
                                                                    ));
                                                                }
                                                            }
                                                        }
                                                        None => {
                                                            state.source_error_message = Some(
                                                                "Conflict is missing an ID".to_string(),
                                                            );
                                                        }
                                                    }
                                                }

                                                if ui.button("Retry Local").clicked() {
                                                    match (conflict.id, conflict.outbound_operation_id) {
                                                        (Some(conflict_id), Some(operation_id)) => {
                                                            match outbound_service.reset_operation_to_pending(operation_id) {
                                                                Ok(()) => match conflict_service.mark_resolved(
                                                                    conflict_id,
                                                                    SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL,
                                                                ) {
                                                                    Ok(()) => {
                                                                        state.source_status_message = Some(
                                                                            format!(
                                                                                "Conflict for '{}' marked for local retry",
                                                                                conflict.external_uid
                                                                            ),
                                                                        );
                                                                        state.source_error_message = None;
                                                                    }
                                                                    Err(err) => {
                                                                        state.source_error_message = Some(format!(
                                                                            "Failed to resolve conflict after resetting queue entry: {}",
                                                                            err
                                                                        ));
                                                                    }
                                                                },
                                                                Err(err) => {
                                                                    state.source_error_message = Some(format!(
                                                                        "Failed to requeue local change: {}",
                                                                        err
                                                                    ));
                                                                }
                                                            }
                                                        }
                                                        (_, None) => {
                                                            state.source_error_message = Some(
                                                                "Conflict has no outbound operation to retry".to_string(),
                                                            );
                                                        }
                                                        (None, _) => {
                                                            state.source_error_message = Some(
                                                                "Conflict is missing an ID".to_string(),
                                                            );
                                                        }
                                                    }
                                                }
                                            });
                                        });
                                    }
                                }
                                Err(err) => {
                                    ui.colored_label(
                                        Color32::LIGHT_RED,
                                        format!("Failed to load open conflicts: {}", err),
                                    );
                                }
                            }
                        }
                    }
                    Err(err) => {
                        ui.colored_label(
                            Color32::LIGHT_RED,
                            format!("Failed to load conflict count: {}", err),
                        );
                    }
                }
            }
            if let Some(last_sync_at) = &source.last_sync_at {
                ui.label(format!("Last sync: {}", last_sync_at));
            }
            if let Some(last_push_at) = &source.last_push_at {
                ui.label(format!("Last push: {}", last_push_at));
            }
            if let Some(last_error) = &source.last_error {
                ui.colored_label(Color32::LIGHT_RED, format!("Last error: {}", last_error));
            }

            if let Ok(Some(run)) = source_service.latest_sync_run(source_id) {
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
        });

        ui.add_space(6.0);
    }

    // Clean up drafts for deleted sources
    for source_id in deleted_source_ids {
        state.source_drafts.remove(&source_id);
    }
}

fn describe_sync_conflict(reason: &str, remote_change_type: &str) -> String {
    let local_change = match reason {
        SYNC_CONFLICT_REASON_LOCAL_CREATE_PENDING => "a pending local create",
        SYNC_CONFLICT_REASON_LOCAL_DELETE_PENDING => "a pending local delete",
        SYNC_CONFLICT_REASON_LOCAL_UPDATE_PENDING => "a pending local update",
        _ => "a pending local change",
    };

    let remote_change = match remote_change_type {
        "delete" => "a remote deletion",
        _ => "a remote update",
    };

    format!("{} conflicted with {}", local_change, remote_change)
}

fn describe_conflict_resolution(resolution: &str) -> &'static str {
    match resolution {
        SYNC_CONFLICT_RESOLUTION_REMOTE_WINS => "remote version applied",
        SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL => "local retry requested",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_applied_event_changes_request_a_card_refresh() {
        let ctx = egui::Context::default();
        let mut state = CalendarSyncState::default();
        for (job, updated, deleted, refresh) in [
            (SyncJobKind::Preview, 2, 1, false),
            (SyncJobKind::Apply, 0, 0, false),
            (SyncJobKind::Apply, 1, 0, true),
            (SyncJobKind::Apply, 0, 1, true),
        ] {
            let (tx, rx) = mpsc::channel();
            state.source_sync_result_rx = Some(rx);
            tx.send(Ok((
                "Fixture".into(),
                job,
                SyncRunResult {
                    updated,
                    deleted,
                    ..Default::default()
                },
            )))
            .unwrap();
            assert_eq!(poll_sync_result(&ctx, &mut state), refresh);
            assert!(!state.has_active_worker());
            assert!(!poll_sync_result(&ctx, &mut state));
        }
    }
}
