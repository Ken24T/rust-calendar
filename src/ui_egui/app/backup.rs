use std::path::Path;

use anyhow::{ensure, Result};

use super::CalendarApp;
use crate::services::backup::{BackupService, RecoveryFailure};
use crate::ui_egui::{dialogs::backup_manager::BackupAction, settings_calendar_sync};

impl CalendarApp {
    pub(super) fn handle_backup_action(&mut self, ctx: &egui::Context, action: BackupAction) {
        match action {
            BackupAction::Create => self.create_calendar_backup(),
            BackupAction::Restore(path) => {
                if let Err(err) = self.restore_calendar(ctx, &path) {
                    log::error!("Restore failed: {err:#}");
                    if err.is::<RecoveryFailure>() {
                        self.state.recovery_error = Some(format!("{err:#}"));
                        ctx.request_repaint();
                        return;
                    }
                    self.state.backup_manager_state.refresh_backups();
                    self.state
                        .backup_manager_state
                        .report_error(format!("Restore failed: {err:#}"));
                }
            }
        }
    }

    pub(super) fn create_calendar_backup(&mut self) {
        let result = self
            .flush_countdowns()
            .and_then(|()| self.state.backup_manager_state.create_backup());
        match result {
            Ok(()) => self
                .toast_manager
                .success("Calendar backup saved and verified."),
            Err(err) => {
                let message = format!("Backup failed: {err:#}");
                log::error!("{message}");
                self.state
                    .backup_manager_state
                    .report_error(message.clone());
                self.toast_manager.error(message);
            }
        }
    }

    fn restore_calendar(&mut self, ctx: &egui::Context, path: &Path) -> Result<()> {
        // Settings may have been closed while a manual sync or sign-in ran.
        // The scheduler cannot start another worker during this UI callback.
        settings_calendar_sync::poll_sync_result(ctx, &mut self.state.settings_dialog_state.sync);
        ensure!(
            !self.calendar_sync_in_progress
                && self.calendar_sync_result_rx.is_none()
                && !self.state.settings_dialog_state.sync.has_active_worker(),
            "Wait for calendar sync or sign-in to finish, then try again."
        );
        let database = self.context.database();
        ensure!(
            database.connection().is_autocommit(),
            "Finish the current calendar operation before restoring."
        );
        self.flush_countdowns()?;
        let mut restored =
            BackupService::restore_and_reload(path, Path::new(database.path()), || {
                Self::load_ui(ctx, database, self.window_backend)
            })?;

        // Discard pre-restore edits, undo history and cached countdowns. Keep
        // the existing native tray handlers tied to this window.
        restored.tray_icon = self.tray_icon.take();
        restored.tray_action_flag = self.tray_action_flag.clone();
        restored.tray_hwnd = self.tray_hwnd;
        restored.sync_tray_to_settings(ctx);
        *self = restored;
        self.toast_manager
            .success("Calendar restored. A safety copy is available in Manage Backups.");
        ctx.request_repaint();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::countdown::CountdownService;
    use crate::services::database::Database;

    #[test]
    fn restore_blocks_workers_and_reloads_the_live_window() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("calendar.db");
        let db = Box::leak(Box::new(Database::open_calendar(&path).unwrap().unwrap()));
        db.connection()
            .execute("UPDATE settings SET show_ribbon = 1", [])
            .unwrap();
        let mut initial = CountdownService::load_from_database(db.connection()).unwrap();
        let id = initial.create_card(
            None,
            "Restored",
            chrono::Local::now(),
            None,
            None,
            None,
            None,
            120.0,
            110.0,
        );
        initial.save_to_database(db.connection()).unwrap();
        let backup = BackupService::create_backup(&path, None).unwrap();
        db.connection()
            .execute("UPDATE settings SET show_ribbon = 0", [])
            .unwrap();

        let ctx = egui::Context::default();
        let mut app =
            CalendarApp::load_ui(&ctx, db, super::super::windowing::WindowBackend::Wayland)
                .unwrap();
        app.context.countdown_service_mut().remove_card(id);
        app.show_event_dialog = true;
        app.calendar_sync_in_progress = true;
        assert!(app.restore_calendar(&ctx, &backup).is_err());
        assert!(!app.show_ribbon);
        assert!(app.show_event_dialog);
        assert!(app.context.countdown_service().is_dirty());
        app.calendar_sync_in_progress = false;
        app.restore_calendar(&ctx, &backup).unwrap();
        assert_eq!(
            app.window_backend,
            super::super::windowing::WindowBackend::Wayland
        );
        assert!(app.show_ribbon && app.settings.show_ribbon);
        assert!(!app.show_event_dialog);
        assert_eq!(app.context.countdown_service().cards()[0].id, id);
        app.handle_exit(None);
        assert_eq!(
            CountdownService::load_from_database(db.connection())
                .unwrap()
                .cards()
                .len(),
            1
        );
        assert!(Database::open_calendar(&path).unwrap().is_none());

        // The safety backup must include the pending deletion flushed before restore.
        let files = BackupService::list_backups(backup.parent()).unwrap();
        let safety = files
            .iter()
            .find(|b| b.filename.starts_with("calendar_before_restore_"))
            .unwrap();
        let saved = rusqlite::Connection::open(&safety.path).unwrap();
        assert!(CountdownService::load_from_database(&saved)
            .unwrap()
            .cards()
            .is_empty());
    }
}
