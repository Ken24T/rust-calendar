use crate::services::countdown::CountdownCardGeometry;
use crate::ui_egui::dialogs::backup_manager::BackupManagerState;
use crate::ui_egui::dialogs::category_manager::CategoryManagerState;
use crate::ui_egui::dialogs::countdown_category_manager::CountdownCategoryManagerState;
use crate::ui_egui::dialogs::countdown_template_manager::CountdownTemplateManagerState;
use crate::ui_egui::dialogs::export_dialog::ExportDialogState;
use crate::ui_egui::dialogs::search_dialog::SearchDialogState;
use crate::ui_egui::dialogs::template_manager::TemplateManagerState;
use crate::ui_egui::dialogs::theme_creator::ThemeCreatorState;
use crate::ui_egui::dialogs::theme_dialog::ThemeDialogState;
use crate::ui_egui::settings_dialog::SettingsDialogState;
use chrono::NaiveDate;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewType {
    Day,
    Week,
    WorkWeek,
    Month,
}

/// State for the date picker popup used in navigation
#[derive(Default)]
pub struct DatePickerState {
    pub is_open: bool,
    /// The month currently being viewed in the picker (may differ from selected date)
    pub viewing_date: Option<NaiveDate>,
}

impl DatePickerState {
    pub fn open(&mut self, current_date: NaiveDate) {
        self.is_open = true;
        self.viewing_date = Some(current_date);
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.viewing_date = None;
    }
}

pub struct AppState {
    pub backup_manager_state: BackupManagerState,
    pub recovery_error: Option<String>,
    pub countdown_save_failed: bool,
    pub category_manager_state: CategoryManagerState,
    pub countdown_category_manager_state: CountdownCategoryManagerState,
    pub countdown_template_manager_state: CountdownTemplateManagerState,
    pub theme_dialog_state: ThemeDialogState,
    pub theme_creator_state: ThemeCreatorState,
    pub search_dialog_state: SearchDialogState,
    pub settings_dialog_state: SettingsDialogState,
    pub template_manager_state: TemplateManagerState,
    pub show_search_dialog: bool,
    pub show_about_dialog: bool,
    pub show_export_range_dialog: bool,
    pub export_dialog_state: ExportDialogState,
    pub pending_root_geometry: Option<CountdownCardGeometry>,
    pub date_picker_state: DatePickerState,
    pub(super) displays: super::displays::Displays,
    pub(super) root_placement: super::geometry::RootPlacement,
    pub(super) minimization: super::minimization::Minimization,
    /// Flag to apply theme on next frame (set when theme changed from menu)
    pub pending_theme_apply: bool,
}

impl AppState {
    pub fn new(
        backup_manager_state: BackupManagerState,
        pending_root_geometry: Option<CountdownCardGeometry>,
    ) -> Self {
        Self {
            backup_manager_state,
            recovery_error: None,
            countdown_save_failed: false,
            category_manager_state: CategoryManagerState::new(),
            countdown_category_manager_state: CountdownCategoryManagerState::new(),
            countdown_template_manager_state: CountdownTemplateManagerState::new(),
            theme_dialog_state: ThemeDialogState::new(),
            theme_creator_state: ThemeCreatorState::new(),
            search_dialog_state: SearchDialogState::default(),
            settings_dialog_state: SettingsDialogState::new(),
            template_manager_state: TemplateManagerState::default(),
            show_search_dialog: false,
            show_about_dialog: false,
            show_export_range_dialog: false,
            export_dialog_state: ExportDialogState::default(),
            pending_root_geometry,
            date_picker_state: DatePickerState::default(),
            displays: Default::default(),
            root_placement: Default::default(),
            minimization: Default::default(),
            pending_theme_apply: false,
        }
    }
}
