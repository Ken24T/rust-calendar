//! Subscription controls only run against saved settings. Ask separately
//! before detaching local events or rebinding a restored private feed.
use super::{CalendarSyncState, SyncJobKind, SyncWorkerMessage};
use crate::models::calendar_source::{
    CalendarSource, SYNC_CAPABILITY_READ_ONLY, SYNC_CAPABILITY_READ_WRITE,
};
use crate::services::calendar_sync::{
    engine::CalendarSyncEngine, CalendarSourceService, ConfirmOriginalCalendar,
};
use crate::services::database::Database;
use std::{sync::mpsc, thread};
use zeroize::Zeroize;

/// Draft state for editing an existing calendar source inline.
#[derive(Default)]
pub(super) struct CalendarSourceDraft {
    name: String,
    ics_url: String,
    poll_interval_minutes: i64,
    sync_past_days: i64,
    sync_future_days: i64,
    sync_capability: String,
    enabled: bool,
    confirm_remove: bool,
    confirm_original: bool,
}

impl Drop for CalendarSourceDraft {
    fn drop(&mut self) {
        self.ics_url.zeroize();
    }
}

impl CalendarSourceDraft {
    fn new(source: &CalendarSource) -> Self {
        Self {
            name: source.name.clone(),
            ics_url: String::new(),
            poll_interval_minutes: source.poll_interval_minutes,
            sync_past_days: source.sync_past_days,
            sync_future_days: source.sync_future_days,
            sync_capability: source.sync_capability.clone(),
            enabled: source.enabled,
            confirm_remove: false,
            confirm_original: false,
        }
    }

    fn changed(&self, source: &CalendarSource) -> bool {
        !self.ics_url.trim().is_empty()
            || self.name.trim() != source.name
            || self.poll_interval_minutes != source.poll_interval_minutes
            || self.sync_past_days != source.sync_past_days
            || self.sync_future_days != source.sync_future_days
            || self.sync_capability != source.sync_capability
            || self.enabled != source.enabled
    }

    fn save(
        &self,
        service: &CalendarSourceService<'_>,
        source: &CalendarSource,
    ) -> anyhow::Result<()> {
        let mut updated = CalendarSource {
            id: source.id,
            source_type: source.source_type.clone(),
            name: self.name.trim().to_owned(),
            ics_url: if self.ics_url.trim().is_empty() {
                source.ics_url.clone()
            } else {
                self.ics_url.trim().to_owned()
            },
            enabled: self.enabled,
            poll_interval_minutes: self.poll_interval_minutes,
            sync_past_days: self.sync_past_days,
            sync_future_days: self.sync_future_days,
            sync_capability: self.sync_capability.clone(),
            ..Default::default()
        };
        let result = if self.confirm_original {
            service.reconnect_original(&updated)
        } else {
            service.update(&updated)
        };
        updated.ics_url.zeroize();
        result
    }

    fn render_fields(&mut self, ui: &mut egui::Ui, source: &CalendarSource) {
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.enabled, "Enabled");
            ui.label("Name:");
            ui.add_sized([140.0, 20.0], egui::TextEdit::singleline(&mut self.name));
        });

        if !source.is_outlook() {
            if crate::services::calendar_sync::links::needs_protection(&source.ics_url) {
                ui.colored_label(ui.visuals().warn_fg_color, "Private link awaiting protection. Unlock the desktop credential store and select Update.");
            } else if source.ics_url == crate::services::calendar_sync::links::MISSING_FEED {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Re-enter this calendar's private link to resume sync.",
                );
            }

            ui.horizontal(|ui| {
                ui.label("ICS URL:");
                if ui
                    .add_sized(
                        [ui.available_width().clamp(80.0, 390.0), 20.0],
                        egui::TextEdit::singleline(&mut self.ics_url)
                            .password(true)
                            .hint_text("Leave blank to keep the saved link"),
                    )
                    .changed()
                {
                    self.confirm_original = false;
                }
            });
        }

        ui.horizontal_wrapped(|ui| {
            ui.label("Poll:");
            ui.add(
                egui::DragValue::new(&mut self.poll_interval_minutes)
                    .range(1..=1440)
                    .speed(1)
                    .suffix(" min"),
            );

            ui.label("Past:");
            ui.add(
                egui::DragValue::new(&mut self.sync_past_days)
                    .range(0..=3650)
                    .speed(1)
                    .suffix(" d"),
            );

            ui.label("Future:");
            ui.add(
                egui::DragValue::new(&mut self.sync_future_days)
                    .range(1..=3650)
                    .speed(1)
                    .suffix(" d"),
            );

            if source.is_outlook() {
                return;
            }
            let mut write_back_enabled = self.sync_capability == SYNC_CAPABILITY_READ_WRITE;
            if ui.checkbox(&mut write_back_enabled, "Read/write").changed() {
                self.sync_capability = if write_back_enabled {
                    SYNC_CAPABILITY_READ_WRITE.to_string()
                } else {
                    SYNC_CAPABILITY_READ_ONLY.to_string()
                };
            }
        });
    }
}

impl CalendarSyncState {
    /// Return true to skip diagnostics that no longer describe this source.
    pub(super) fn render_source_actions(
        &mut self,
        ui: &mut egui::Ui,
        database: &Database,
        source: &CalendarSource,
        id: i64,
    ) -> bool {
        let service = CalendarSourceService::new(database.connection());
        let busy = self.has_active_worker() || self.scheduled_active;
        let draft = self
            .source_drafts
            .entry(id)
            .or_insert_with(|| CalendarSourceDraft::new(source));
        if draft.confirm_remove {
            ui.strong(format!("Remove '{}' from Rust Calendar?", source.name));
            ui.label("Local events stay on this device. Removing the source discards unsent changes and conflicts. Events on Google stay as they are.");
            let remove = ui
                .horizontal_wrapped(|ui| {
                    if ui.button("Cancel").clicked() {
                        draft.confirm_remove = false;
                    }
                    ui.add_enabled(!busy, egui::Button::new("Remove source"))
                        .clicked()
                })
                .inner;
            if remove {
                match service.remove_confirmed(source) {
                    Ok(()) => {
                        self.sources_changed = true;
                        self.source_drafts.remove(&id);
                        self.source_error_message = None;
                        self.source_status_message = Some(format!(
                            "Removed source '{}'. Local events were kept.",
                            source.name
                        ));
                        return true;
                    }
                    Err(err) => {
                        self.source_status_message = None;
                        self.source_error_message = Some(err.to_string());
                    }
                }
            }
            return false;
        }

        draft.render_fields(ui, source);
        let modified = draft.changed(source);
        if draft.confirm_original {
            ui.colored_label(ui.visuals().warn_fg_color, "Check this link belongs to the original calendar. Any unsent edits will go to this calendar.");
        } else if modified {
            ui.small("Select Update to apply these changes before syncing.");
        } else if !source.enabled {
            ui.small("Paused. Select Enabled and Update to resume syncing.");
        }
        let mut job = None;
        let saved = ui
            .horizontal_wrapped(|ui| {
                let label = if draft.confirm_original {
                    "Reconnect same calendar"
                } else {
                    "Update"
                };
                if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
                    match draft.save(&service, source) {
                        Ok(()) => {
                            self.sources_changed = true;
                            self.source_error_message = None;
                            self.source_status_message =
                                Some(format!("Updated source '{}'", draft.name.trim()));
                            return true;
                        }
                        Err(error) => {
                            draft.confirm_original = error.is::<ConfirmOriginalCalendar>();
                            self.source_status_message = None;
                            self.source_error_message = Some(error.to_string());
                        }
                    }
                }

                let ready = !busy && source.enabled && !modified;
                let paused_outlook = source.is_outlook() && !source.enabled;
                let label = if paused_outlook {
                    "Preview next 7 days"
                } else {
                    "Preview Sync"
                };
                if ui
                    .add_enabled(
                        ready || (paused_outlook && !busy && !modified),
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    job = Some(SyncJobKind::Preview);
                }
                let label = if self.source_sync_in_progress_id == Some(id) {
                    "Running…"
                } else {
                    "Sync Now"
                };
                if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                    job = Some(SyncJobKind::Apply);
                }
                if !source.is_outlook()
                    && ui
                        .add_enabled(!busy, egui::Button::new("Remove…"))
                        .clicked()
                {
                    draft.confirm_remove = true;
                }
                false
            })
            .inner;
        if saved {
            self.source_drafts.remove(&id);
        } else if let Some(job) = job {
            self.start_manual(database, id, source, job);
        }
        saved
    }

    fn start_manual(
        &mut self,
        database: &Database,
        id: i64,
        source: &CalendarSource,
        job: SyncJobKind,
    ) {
        let name = source.name.clone();
        self.source_sync_may_send_edits =
            matches!(job, SyncJobKind::Apply) && source.outlook_edits();
        let action = match job {
            SyncJobKind::Preview => "Previewing",
            SyncJobKind::Apply => "Syncing",
        };
        self.source_error_message = None;
        self.source_sync_in_progress_id = Some(id);
        self.source_status_message = Some(format!("{action} '{name}'…"));

        let db_path = database.path().to_owned();
        let (tx, rx) = mpsc::channel();
        self.source_sync_result_rx = Some(rx);
        thread::spawn(move || {
            let result = (|| -> SyncWorkerMessage {
                let db = Database::new(&db_path).map_err(|err| err.to_string())?;
                let engine =
                    CalendarSyncEngine::new(db.connection()).map_err(|err| err.to_string())?;
                let summary = match job {
                    SyncJobKind::Preview => engine.preview_source(id),
                    SyncJobKind::Apply => engine.sync_source(id),
                }
                .map_err(|err| err.to_string())?;
                Ok((name, job, summary))
            })();
            let _ = tx.send(result);
        });
    }
}
