//! Subscription controls only run against saved settings. Ask separately
//! before detaching local events or rebinding a restored private feed.
use super::{
    CalendarSource, CalendarSourceDraft, CalendarSyncState, SyncJobKind, SyncWorkerMessage,
};
use crate::services::calendar_sync::{engine::CalendarSyncEngine, CalendarSourceService};
use crate::services::database::Database;
use std::{sync::mpsc, thread};
use zeroize::Zeroize;

impl CalendarSyncState {
    pub(super) fn render_add_source(
        &mut self,
        ui: &mut egui::Ui,
        service: &CalendarSourceService<'_>,
    ) {
        let Some(draft) = &mut self.new_source else {
            if ui.button("Add Google calendar").clicked() {
                self.new_source = Some(CalendarSourceDraft::new(&CalendarSource::default()));
                self.source_error_message = None;
                self.source_status_message = None;
            }
            return;
        };
        let (submit, cancel) = ui
            .group(|ui| {
                ui.set_min_width(ui.available_width());
                ui.strong("Add Google calendar");
                ui.label(
                    "In Google Calendar, open the calendar’s settings and copy \
                     the secret address in iCal format.",
                );
                draft.render(ui, None);
                if let Some(error) = &draft.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                } else {
                    ui.label("Adding a calendar starts automatic sync.");
                }
                ui.horizontal_wrapped(|ui| {
                    let submit = ui.button("Add calendar").clicked();
                    let cancel = ui.button("Cancel").clicked();
                    (submit, cancel)
                })
                .inner
            })
            .inner;
        if std::mem::take(&mut draft.reveal) {
            ui.scroll_to_cursor(None);
        }
        if cancel {
            self.new_source = None;
            self.source_error_message = None;
        } else if submit {
            match service.create(draft.values(&CalendarSource::default())) {
                Ok(created) => {
                    self.sources_changed = true;
                    self.new_source = None;
                    self.source_error_message = None;
                    self.source_status_message =
                        Some(format!("Added calendar ‘{}’.", created.name));
                }
                Err(err) => {
                    self.source_status_message = None;
                    draft.show_error(err, true);
                }
            }
        }
    }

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
        if let Some(draft) = self
            .source_drafts
            .get_mut(&id)
            .filter(|draft| draft.confirm_remove)
        {
            ui.strong(format!("Remove '{}' from Rust Calendar?", source.name));
            ui.label("Local events stay on this device. Removing the source discards unsent changes and conflicts. Events on Google stay as they are.");
            let remove = ui
                .horizontal_wrapped(|ui| {
                    if ui.button("Cancel").clicked() {
                        draft.confirm_remove = false;
                        draft.reveal = true;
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
            return true;
        }

        let editing = source.is_outlook() || self.source_drafts.contains_key(&id);
        let modified = self
            .source_drafts
            .get(&id)
            .is_some_and(|draft| draft.changed(source));
        let mut job = None;
        ui.horizontal_wrapped(|ui| {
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
                .on_hover_text("Check incoming changes without applying them or sending edits.")
                .clicked()
            {
                job = Some(SyncJobKind::Preview);
            }
            let label = if self.source_sync_in_progress_id == Some(id) {
                "Running…"
            } else {
                "Sync Now"
            };
            if ui
                .add_enabled(ready, egui::Button::new(label))
                .on_hover_text(
                    "Sync using the saved settings. Writable calendars can send pending edits.",
                )
                .clicked()
            {
                job = Some(SyncJobKind::Apply);
            }
            if !editing && ui.button("Edit calendar").clicked() {
                self.source_drafts
                    .insert(id, CalendarSourceDraft::new(source));
                self.source_error_message = None;
                self.source_status_message = None;
            }
        });
        if let Some(job) = job {
            self.start_manual(database, id, source, job);
        }
        if !editing {
            if !source.enabled {
                ui.label("Choose Edit calendar to resume syncing.");
            }
            return false;
        }

        let draft = self
            .source_drafts
            .entry(id)
            .or_insert_with(|| CalendarSourceDraft::new(source));
        ui.separator();
        draft.render(ui, Some(source));
        if draft.confirm_original {
            ui.colored_label(ui.visuals().warn_fg_color, "Check this link belongs to the original calendar. Any unsent edits will go to this calendar.");
        } else if let Some(error) = &draft.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        } else if draft.changed(source) {
            // The first edit adds a line above Update. Keep the buttons in view.
            if !modified && !source.is_outlook() {
                draft.reveal = true;
            }
            ui.label("Choose Update to apply these changes before syncing.");
        } else if !source.enabled {
            ui.label(if source.is_outlook() {
                "Tick Enabled and choose Update to resume syncing."
            } else {
                "Tick Sync this calendar and choose Update to resume syncing."
            });
        }
        let (save, cancel) = ui
            .horizontal_wrapped(|ui| {
                let label = if draft.confirm_original {
                    "Reconnect same calendar"
                } else {
                    "Update"
                };
                let save = ui.add_enabled(!busy, egui::Button::new(label)).clicked();
                let cancel = !source.is_outlook() && ui.button("Cancel edit").clicked();
                if !source.is_outlook()
                    && ui
                        .add_enabled(!busy, egui::Button::new("Remove…"))
                        .clicked()
                {
                    draft.confirm_remove = true;
                }
                (save, cancel)
            })
            .inner;
        if std::mem::take(&mut draft.reveal) {
            ui.scroll_to_cursor(None);
        }
        if cancel {
            self.source_drafts.remove(&id);
            self.source_error_message = None;
        } else if save {
            let mut updated = draft.values(source);
            let result = if draft.confirm_original {
                service.reconnect_original(&updated)
            } else {
                service.update(&updated)
            };
            updated.ics_url.zeroize();
            match result {
                Ok(()) => {
                    self.sources_changed = true;
                    self.source_error_message = None;
                    self.source_status_message =
                        Some(format!("Updated calendar ‘{}’.", updated.name));
                    self.source_drafts.remove(&id);
                    return true;
                }
                Err(error) => {
                    self.source_status_message = None;
                    draft.show_error(error, false);
                }
            }
        }
        false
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
