//! Keep network and keyring prompts off the render thread.
use crate::services::{database::Database, google_account::GoogleAccountService};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
    Arc,
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Copy)]
enum Action {
    Connect,
    Refresh,
    Disconnect,
}

#[derive(Default)]
pub(super) struct AccountState {
    id: Option<String>,
    secret: Zeroizing<String>,
    message: Option<Result<String, String>>,
    receiver: Option<Receiver<Result<String, String>>>,
    cancel: Option<Arc<AtomicBool>>,
}

impl Drop for AccountState {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

impl AccountState {
    pub fn clear_draft(&mut self) {
        self.secret.zeroize();
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn busy(&self) -> bool {
        self.receiver.is_some()
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.receiver else {
            return;
        };
        self.message = Some(match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Err(TryRecvError::Disconnected) => Err("Google account worker stopped".into()),
        });
        self.cancel = None;
        self.receiver = None;
    }

    fn start(&mut self, db: &Database, action: Action) {
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        self.message = None;
        let cancelled = Arc::new(AtomicBool::new(false));
        if matches!(action, Action::Connect) {
            self.cancel = Some(cancelled.clone());
        }
        let id = self.id.clone().unwrap_or_default();
        let secret = std::mem::take(&mut self.secret);
        let path = db.path().to_owned();
        std::thread::spawn(move || {
            let result = (|| -> anyhow::Result<String> {
                let db = Database::new(&path)?;
                let service = GoogleAccountService::new(db.connection())?;
                match action {
                    Action::Connect => {
                        service.connect(&id, &secret, &cancelled)?;
                        Ok("Google account connected.".into())
                    }
                    Action::Refresh => {
                        service.refresh_access_token()?;
                        Ok("Google access refreshed.".into())
                    }
                    Action::Disconnect => {
                        service.disconnect()?;
                        Ok("Google credentials removed from this calendar.".into())
                    }
                }
            })();
            let _ = tx.send(result.map_err(|e| e.to_string()));
        });
    }

    pub fn render(&mut self, ui: &mut egui::Ui, db: &Database, clock: super::history::Clock) {
        ui.heading("Google account");
        let Ok(account) = GoogleAccountService::status(db.connection()) else {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "Unable to load Google account status.",
            );
            return;
        };
        if account.legacy_pending {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Existing credentials still need protection. Unlock the desktop credential store and retry or restart.",
            );
        } else if account.is_connected() {
            ui.label(format!(
                "Connected as {}",
                account.account_email.as_deref().unwrap_or_default()
            ));
        } else {
            ui.label("You can view calendars without signing in. Connect to send edits to Google.");
        }
        let busy = self.busy();
        let linked = account.has_credential || account.legacy_pending;
        let heading = if linked {
            "Manage Google account"
        } else {
            "Set up Google sign-in"
        };
        ui.add_enabled_ui(!busy, |ui| {
            super::fields::disclosure(ui, heading, |ui| {
                if let Some(expiry) = &account.expires_at {
                    ui.label(format!("Access token expires {}", clock.local(expiry)));
                }
                ui.label(
                    "Use the details from your Google Cloud desktop app. \
                     Never enter your Google password.",
                );
                let id = self
                    .id
                    .get_or_insert_with(|| account.oauth_client_id.clone().unwrap_or_default());
                super::fields::text(
                    ui,
                    "Desktop client ID",
                    id,
                    "Ends in .apps.googleusercontent.com",
                    false,
                );
                super::fields::text(
                    ui,
                    "Client secret",
                    &mut self.secret,
                    "Only if Google provided one",
                    true,
                );
                ui.horizontal_wrapped(|ui| {
                    let configured = self.id.as_ref().is_some_and(|id| !id.trim().is_empty());
                    let action = if linked { "Reconnect" } else { "Connect" };
                    if ui
                        .add_enabled(configured, egui::Button::new(action))
                        .on_disabled_hover_text("Enter the desktop client ID to continue.")
                        .clicked()
                    {
                        self.start(db, Action::Connect);
                    }
                    if linked {
                        if ui.button("Refresh Token").clicked() {
                            self.start(db, Action::Refresh);
                        }
                        if ui.button("Disconnect").clicked() {
                            self.start(db, Action::Disconnect);
                        }
                    }
                });
            });
        });
        if let Some(cancel) = &self.cancel {
            ui.horizontal_wrapped(|ui| {
                ui.spinner();
                ui.label("Finish sign-in in your browser within five minutes.");
                if ui.button("Cancel sign-in").clicked() {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
        } else if busy {
            ui.spinner();
        }
        match &self.message {
            Some(Ok(message)) => {
                ui.label(message);
            }
            Some(Err(message)) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_settings_clears_secret_and_cancels_in_flight_login() {
        let cancel = Arc::new(AtomicBool::new(false));
        let mut state = AccountState::default();
        state.secret.push_str("temporary-secret");
        state.cancel = Some(cancel.clone());
        state.clear_draft();
        assert!(state.secret.is_empty());
        assert!(cancel.load(Ordering::Relaxed));
    }
}
