//! Browser sign-in and keyring access run on a worker. Rendering a calendar
//! reads local status only, even if the desktop credential store is locked.
use super::CalendarSyncState;
use crate::services::{calendar_sync::microsoft::Outlook, database::Database};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};

enum Action {
    Add,
    Reconnect(i64),
    Disconnect(i64),
}

#[derive(Default)]
pub(super) struct OutlookState {
    tenant: String,
    client: String,
    receiver: Option<Receiver<Result<String, String>>>,
    cancel: Option<Arc<AtomicBool>>,
    target: Option<i64>,
    confirm: Option<i64>,
}

impl Drop for OutlookState {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl OutlookState {
    pub fn cancel(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.confirm = None;
    }

    pub fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    fn start(&mut self, db: &Database, action: Action) {
        let path = db.path().to_owned();
        let tenant = self.tenant.clone();
        let client = self.client.clone();
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.target = match action {
            Action::Add => None,
            Action::Reconnect(id) | Action::Disconnect(id) => Some(id),
        };
        if !matches!(action, Action::Disconnect(_)) {
            self.cancel = Some(cancelled.clone());
        }
        self.receiver = Some(rx);
        self.confirm = None;
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<String> {
                let db = Database::new(&path)?;
                let service = Outlook::new(db.connection());
                match action {
                    Action::Add => service.connect(&tenant, &client, &cancelled),
                    Action::Reconnect(id) => service.reconnect(id, &cancelled),
                    Action::Disconnect(id) => service.disconnect(id),
                }
            })();
            let _ = tx.send(result.map_err(|err| err.to_string()));
        });
    }

    pub fn render_add(&mut self, ui: &mut egui::Ui, db: &Database) {
        ui.collapsing("Add Microsoft 365 account", |ui| {
            ui.label("Use the IDs from your organisation’s Microsoft Entra app registration.");
            ui.small("Calendars.ReadWrite allows editing. Each primary Outlook calendar starts paused and read-only.");
            ui.add_enabled_ui(!self.busy(), |ui| {
                ui.label("Directory (tenant) ID");
                ui.text_edit_singleline(&mut self.tenant);
                ui.label("Application (client) ID");
                ui.text_edit_singleline(&mut self.client);
                if ui.button("Sign in with Microsoft").clicked() {
                    self.start(db, Action::Add);
                }
            });
        });
        if self.cancel.is_some() {
            ui.label("Finish Microsoft sign-in in your browser within five minutes.");
            if ui.button("Cancel Microsoft sign-in").clicked() {
                self.cancel();
            }
        } else if self.busy() {
            ui.label("Disconnecting Outlook…");
        }
    }

    pub fn render_account(&mut self, ui: &mut egui::Ui, db: &Database, id: i64) -> bool {
        let Ok(status) = Outlook::new(db.connection()).status(id) else {
            ui.colored_label(ui.visuals().error_fg_color, "Outlook account unavailable.");
            return false;
        };
        ui.strong(format!("Outlook · {} · Primary calendar", status.address));
        ui.small("Enabling sync stores appointments on this device and in local backups.");
        if self.confirm == Some(id) {
            ui.label("Disconnect Outlook? Editing will turn off. Cached appointments, pending changes and backups will stay on this device.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = None;
                }
                if ui.button("Disconnect Outlook").clicked() {
                    self.start(db, Action::Disconnect(id));
                }
            });
            return false;
        }
        ui.horizontal_wrapped(|ui| {
            if !status.connected {
                ui.label("Disconnected");
            }
            if ui.button("Reconnect Outlook").clicked() {
                self.start(db, Action::Reconnect(id));
            }
            if status.connected && ui.button("Disconnect…").clicked() {
                self.confirm = Some(id);
            }
        });
        status.connected && !self.busy()
    }
}

impl CalendarSyncState {
    pub(super) fn poll_outlook(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.outlook.receiver else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("Outlook account worker stopped.".into()),
        };
        self.edit_controls = Default::default();
        self.outlook.cancel = None;
        self.outlook.receiver = None;
        if let Some(id) = self.outlook.target.take() {
            self.source_drafts.remove(&id);
        }
        match result {
            Ok(message) => {
                self.sources_changed = true;
                self.source_status_message = Some(message);
                self.source_error_message = None;
            }
            Err(message) => {
                self.source_status_message = None;
                self.source_error_message = Some(message);
            }
        }
    }
}
