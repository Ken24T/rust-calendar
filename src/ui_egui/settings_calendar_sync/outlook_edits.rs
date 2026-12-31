//! Source-specific opt-in. The generic Google write-back tools and queue
//! must never handle a Microsoft calendar.
use super::{CalendarSource, CalendarSyncState, Database};
use crate::services::calendar_sync::microsoft::Outlook;

#[derive(Default)]
pub(super) struct EditControls {
    enable: Option<i64>,
    discard: Option<String>,
}

impl CalendarSyncState {
    pub(super) fn outlook_edits(
        &mut self,
        ui: &mut egui::Ui,
        db: &Database,
        source: &CalendarSource,
        id: i64,
    ) -> bool {
        let outlook = Outlook::new(db.connection());
        let pending = match outlook.pending(id) {
            Ok(changes) => changes,
            Err(_) => {
                ui.label("Cannot load pending Outlook changes.");
                return false;
            }
        };
        let editing = source.outlook_edits();
        let controls = &mut self.edit_controls;
        let mut change = false;
        if !pending.is_empty() {
            ui.strong(format!("Pending Outlook changes ({})", pending.len()));
            for item in &pending {
                ui.push_id(&item.id, |ui| {
                    ui.label(&item.label);
                    if item.review {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            "Check this appointment in Outlook. Sending stopped to avoid overwriting changes.",
                        );
                    }
                    if controls.discard.as_deref() != Some(&item.id) {
                        if ui.button("Discard change…").clicked() {
                            controls.discard = Some(item.id.clone());
                        }
                        return;
                    }
                    ui.label(if item.creating {
                        "Remove the queued local appointment and any linked countdowns?"
                    } else {
                        "Discard the local change and restore the previous appointment?"
                    });
                    ui.small(
                        "This cannot undo a change Microsoft already received. Sync again to check Outlook.",
                    );
                    let confirm = ui.horizontal_wrapped(|ui| {
                        if ui.button("Keep change").clicked() {
                            controls.discard = None;
                        }
                        ui.button("Confirm discard").clicked()
                    }).inner;
                    if confirm {
                        match outlook.discard(id, &item.id) {
                            Ok(()) => {
                                self.refresh_cards = true;
                                controls.discard = None;
                                self.source_error_message = None;
                                self.source_status_message = Some(
                                    "Local change discarded. Select Sync Now to check Outlook.".into(),
                                );
                                change = true;
                            }
                            Err(e) => self.source_error_message = Some(e.to_string()),
                        }
                    }
                });
            }
        }
        let toggle = if editing {
            ui.small("Editing is on for your standalone appointments. Changes go to Outlook on the next sync.");
            ui.button("Turn off Outlook editing").clicked()
        } else if controls.enable == Some(id) && source.enabled {
            ui.label("Allow Rust Calendar to create, change and delete your standalone appointments on this Outlook calendar?");
            ui.small("Automatic sync will send pending changes. Meetings, private appointments and recurring events stay read-only.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Keep read-only").clicked() {
                    controls.enable = None;
                }
                ui.button("Enable Outlook editing").clicked()
            })
            .inner
        } else {
            if ui
                .add_enabled(source.enabled, egui::Button::new("Allow Outlook edits…"))
                .clicked()
            {
                controls.enable = Some(id);
            }
            false
        };
        if toggle {
            controls.enable = None;
            match outlook.set_editing(id, !editing) {
                Ok(()) => {
                    self.sources_changed = true;
                    self.source_drafts.remove(&id);
                    self.source_error_message = None;
                    self.source_status_message = Some(
                        if editing {
                            "Outlook editing is off. Pending changes are paused."
                        } else {
                            "Outlook editing is on. Sync to check which appointments can be edited."
                        }
                        .into(),
                    );
                    return true;
                }
                Err(e) => self.source_error_message = Some(e.to_string()),
            }
        }
        change
    }
}
