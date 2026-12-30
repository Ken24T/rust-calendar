//! Queue recovery and conflict decisions for writable subscriptions.
use super::CalendarSyncState;
use crate::models::sync_conflict::{
    SyncConflict, SYNC_CONFLICT_REASON_LOCAL_CREATE_PENDING,
    SYNC_CONFLICT_REASON_LOCAL_DELETE_PENDING, SYNC_CONFLICT_REASON_LOCAL_UPDATE_PENDING,
    SYNC_CONFLICT_RESOLUTION_REMOTE_WINS, SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL,
};
use crate::services::database::Database;
use crate::services::outbound_sync::OutboundSyncService;
use crate::services::sync_conflict::SyncConflictService;

pub(super) fn render(
    ui: &mut egui::Ui,
    database: &Database,
    state: &mut CalendarSyncState,
    source_id: i64,
) {
    let queue = OutboundSyncService::new(database.connection());
    let conflicts = SyncConflictService::new(database.connection());
    render_queue(ui, state, &queue, source_id);
    render_conflicts(ui, state, &conflicts, source_id);
}

fn render_queue(
    ui: &mut egui::Ui,
    state: &mut CalendarSyncState,
    queue: &OutboundSyncService<'_>,
    source_id: i64,
) {
    let stats = match queue.queue_stats_for_source(source_id) {
        Ok(stats) => stats,
        Err(err) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Failed to load outbound queue stats: {err}"),
            );
            return;
        }
    };
    if let Some(counts) = super::history::counts(&[
        (stats.pending, "waiting"),
        (stats.processing, "sending"),
        (stats.failed, "failed"),
        (stats.completed, "sent"),
    ]) {
        ui.label(format!("Edits to Google  ·  {counts}"));
    }
    if stats.failed == 0 {
        return;
    }

    let failed = queue.list_failed_for_source(source_id, 1).ok();
    if ui.button("Retry Failed Pushes").clicked() {
        match queue.reset_failed_for_source(source_id) {
            Ok(count) => {
                state.source_status_message = Some(if count > 0 {
                    format!("Reset {count} failed outbound operation(s) to pending")
                } else {
                    "No pushes to retry. Check for open conflicts or broken mappings.".to_string()
                });
                state.source_error_message = None;
            }
            Err(err) => {
                state.source_error_message = Some(format!("Failed to reset outbound queue: {err}"));
            }
        }
    }

    let Some(operation) = failed.as_ref().and_then(|rows| rows.first()) else {
        return;
    };
    let Some(error) = &operation.last_error else {
        return;
    };
    ui.colored_label(
        ui.visuals().error_fg_color,
        format!("Last outbound error: {error}"),
    );
    let Some(id) = operation.id else {
        return;
    };
    if OutboundSyncService::is_broken_remote_metadata_error(error)
        && ui.button("Disconnect Broken Mapping").clicked()
    {
        match queue.resolve_broken_mapping_failure(id) {
            Ok(()) => {
                state.source_status_message = Some(
                    "Cleared broken sync mapping; the local event remains and is no longer linked to this source".to_string(),
                );
                state.source_error_message = None;
            }
            Err(err) => {
                state.source_error_message =
                    Some(format!("Failed to clear broken sync mapping: {err}"));
            }
        }
    }
}

fn render_conflicts(
    ui: &mut egui::Ui,
    state: &mut CalendarSyncState,
    service: &SyncConflictService<'_>,
    source_id: i64,
) {
    let count = match service.count_open_for_source(source_id) {
        Ok(count) => count,
        Err(err) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Failed to load conflict count: {err}"),
            );
            return;
        }
    };
    if count == 0 {
        return;
    }
    ui.strong(format!("Conflicts to review  ·  {count}"));
    let conflicts = match service.list_open_for_source(source_id, 3) {
        Ok(conflicts) => conflicts,
        Err(err) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                format!("Failed to load open conflicts: {err}"),
            );
            return;
        }
    };
    for conflict in conflicts {
        ui.group(|ui| {
            ui.label(format!(
                "Conflict for {}: {}",
                conflict.external_uid,
                describe_sync_conflict(&conflict.reason, &conflict.remote_change_type)
            ));
            if let Some(resolution) = &conflict.resolution {
                ui.label(format!(
                    "Automatic outcome: {}",
                    describe_conflict_resolution(resolution)
                ));
            }
            render_conflict_actions(ui, state, service, &conflict);
        });
    }
}

fn render_conflict_actions(
    ui: &mut egui::Ui,
    state: &mut CalendarSyncState,
    service: &SyncConflictService<'_>,
    conflict: &SyncConflict,
) {
    let choice = ui
        .horizontal(|ui| {
            let keep = ui.button("Keep Remote").clicked();
            let retry = ui.button("Retry Local").clicked();
            if keep {
                Some((
                    SYNC_CONFLICT_RESOLUTION_REMOTE_WINS,
                    "Kept the remote version",
                ))
            } else if retry {
                Some((
                    SYNC_CONFLICT_RESOLUTION_RETRY_LOCAL,
                    "Queued the local change for retry",
                ))
            } else {
                None
            }
        })
        .inner;
    let Some((resolution, message)) = choice else {
        return;
    };
    match service.resolve_reviewed(conflict, resolution) {
        Ok(()) => {
            state.source_status_message =
                Some(format!("{message} for '{}'", conflict.external_uid));
            state.source_error_message = None;
        }
        Err(error) => {
            state.source_status_message = None;
            state.source_error_message = Some(format!("Failed to resolve conflict: {error}"));
        }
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
