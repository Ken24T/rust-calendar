use super::{
    is_valid_card_dimension, is_valid_time_format, settings_calendar_sync::CalendarSyncState,
    Database, Settings, MAX_CARD_DIMENSION, MIN_CARD_DIMENSION,
};
use crate::services::settings::SettingsService;

/// A draft is local to one opening of the dialog. Sync and sign-in jobs can
/// outlive the dialog, so discarding a draft must leave their receivers alive.
pub struct SettingsDialogState {
    pub(in crate::ui_egui) sync: CalendarSyncState,
    #[cfg(target_os = "linux")]
    pub(in crate::ui_egui) wayland_desktop: bool,
    pub(super) draft: Option<Draft>,
    pub(super) error: Option<String>,
}

pub(super) struct Draft {
    pub(super) values: Settings,
    pub(super) reveal_scale: bool,
    last_committed: Settings,
}

impl Draft {
    pub(super) fn new(settings: &Settings) -> Self {
        Self {
            values: settings.clone(),
            reveal_scale: false,
            last_committed: settings.clone(),
        }
    }

    // Settings is a non-modal window. Changes made in the menu or sidebar
    // while it is open should survive Save, including after a reset preview.
    pub(super) fn refresh(&mut self, current: &Settings) {
        let last = &mut self.last_committed;
        if last == current {
            return;
        }
        if last.theme != current.theme {
            self.values.theme.clone_from(&current.theme);
        }
        if last.sidebar_width != current.sidebar_width {
            self.values.sidebar_width = current.sidebar_width;
        }
        if last.show_sidebar != current.show_sidebar {
            self.values.show_sidebar = current.show_sidebar;
        }
        if last.show_ribbon != current.show_ribbon {
            self.values.show_ribbon = current.show_ribbon;
        }
        if last.show_countdown_cards != current.show_countdown_cards {
            self.values.show_countdown_cards = current.show_countdown_cards;
        }
        last.clone_from(current);
    }
}

impl SettingsDialogState {
    pub(in crate::ui_egui) fn countdown_scale(&self, committed: &Settings) -> u16 {
        self.draft
            .as_ref()
            .map_or(committed, |draft| &draft.values)
            .countdown_scale_percent
    }

    pub fn new() -> Self {
        Self {
            sync: CalendarSyncState::new(),
            #[cfg(target_os = "linux")]
            wayland_desktop: false,
            draft: None,
            error: None,
        }
    }

    pub fn discard(&mut self) {
        self.sync.clear_private_drafts();
        self.draft = None;
        self.error = None;
    }

    pub(super) fn save(&mut self, committed: &mut Settings, database: &Database) -> bool {
        let Some(draft) = self.draft.as_ref() else {
            return false;
        };
        match save_settings(&draft.values, database) {
            Ok(()) => {
                committed.clone_from(&draft.values);
                self.error = None;
                true
            }
            Err(message) => {
                self.error = Some(message);
                false
            }
        }
    }
}

fn save_settings(settings: &Settings, database: &Database) -> Result<(), String> {
    if settings.first_day_of_work_week > settings.last_day_of_work_week {
        return Err("First day of work week must be before last day".to_owned());
    }
    if !is_valid_time_format(&settings.default_event_start_time) {
        return Err("Invalid default start time format (use HH:MM)".to_owned());
    }
    for (dimension, value) in [
        ("width", settings.default_card_width),
        ("height", settings.default_card_height),
    ] {
        if !is_valid_card_dimension(value) {
            return Err(format!(
                "Default card {dimension} must be between {MIN_CARD_DIMENSION:.0} and {MAX_CARD_DIMENSION:.0} px"
            ));
        }
    }
    SettingsService::new(database)
        .update(settings)
        .map_err(|e| format!("Failed to save settings: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_or_cancelled_changes_never_reach_the_calendar() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let service = SettingsService::new(&db);
        let mut saved = service.get().unwrap();
        let mut dialog = SettingsDialogState::new();
        let mut draft = Draft::new(&saved);
        draft.values.prefer_xwayland = true;
        draft.values.default_card_width = 0.0;
        dialog.draft = Some(draft);
        assert!(!dialog.save(&mut saved, &db));
        assert!(dialog.error.is_some());
        dialog.discard();
        assert!(dialog.draft.is_none() && dialog.error.is_none());
        assert!(!saved.prefer_xwayland);
        // An unrelated write must not publish an abandoned draft.
        saved.show_sidebar = !saved.show_sidebar;
        service.update(&saved).unwrap();
        assert!(!service.get().unwrap().prefer_xwayland);
    }

    #[test]
    fn failed_write_keeps_the_draft_without_changing_live_settings() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let service = SettingsService::new(&db);
        let mut saved = service.get().unwrap();
        let mut dialog = SettingsDialogState::new();
        let mut draft = Draft::new(&saved);
        draft.values.prefer_xwayland = true;
        dialog.draft = Some(draft);
        db.connection()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        assert!(!dialog.save(&mut saved, &db));
        assert!(dialog.error.is_some() && !saved.prefer_xwayland);
        assert_eq!(saved, service.get().unwrap());
        db.connection()
            .execute_batch("PRAGMA query_only=OFF")
            .unwrap();
        assert!(dialog.save(&mut saved, &db));
        assert!(saved.prefer_xwayland && dialog.error.is_none());
    }

    #[test]
    fn saving_preserves_menu_and_sidebar_changes_during_editing() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let service = SettingsService::new(&db);
        let mut saved = service.get().unwrap();
        let mut dialog = SettingsDialogState::new();
        let mut draft = Draft::new(&saved);
        draft.values.prefer_xwayland = true;
        saved.sidebar_width = 250.0;
        saved.show_countdown_cards = false;
        saved.theme = "dark".into();
        service.update(&saved).unwrap();
        draft.refresh(&saved);
        dialog.draft = Some(draft);
        assert!(dialog.save(&mut saved, &db));
        dialog.discard();
        assert!(saved.prefer_xwayland);
        assert_eq!(saved.sidebar_width, 250.0);
        assert!(!saved.show_countdown_cards);
        assert_eq!(saved.theme, "dark");
        assert_eq!(saved, service.get().unwrap());
    }
}
