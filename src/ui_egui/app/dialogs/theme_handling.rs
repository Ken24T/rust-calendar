use super::super::CalendarApp;
use crate::ui_egui::dialogs::theme_creator::{render_theme_creator, ThemeCreatorAction};
use crate::ui_egui::dialogs::theme_dialog::{render_theme_dialog, ThemeDialogAction};
use crate::ui_egui::theme::CalendarTheme;

impl CalendarApp {
    /// An explicit choice takes precedence over automatic brightness.
    /// Hover previews must never write settings.
    pub(in crate::ui_egui) fn select_theme(&mut self, ctx: &egui::Context, name: String) {
        let Ok(theme) = self.context.theme_service().get_theme(&name) else {
            self.toast_manager
                .error(format!("Could not load theme {name}"));
            return;
        };
        let mut settings = self.settings.clone();
        settings.theme.clone_from(&name);
        settings.use_system_theme = false;
        if let Err(error) = self.context.settings_service().update(&settings) {
            self.toast_manager
                .error(format!("Could not save theme. {error}"));
            return;
        }
        self.settings = settings;
        self.state.theme_dialog_state.preview_theme = None;
        self.state.theme_dialog_state.original_theme = Some(name);
        theme.apply_to_context(ctx);
        self.active_theme = theme;
    }

    pub(in crate::ui_egui) fn render_theme_dialog(&mut self, ctx: &egui::Context) {
        if !self.state.theme_dialog_state.is_open {
            return;
        }
        let theme_service = self.context.theme_service();
        let available_themes = theme_service.list_custom_themes().unwrap_or_default();

        // Cache custom theme colors for preview swatches
        for theme_name in &available_themes {
            if !self
                .state
                .theme_dialog_state
                .custom_theme_colors
                .contains_key(theme_name)
            {
                if let Ok(theme) = theme_service.get_theme(theme_name) {
                    self.state
                        .theme_dialog_state
                        .cache_theme_colors(theme_name, theme.preview_colors());
                }
            }
        }

        let action = render_theme_dialog(
            ctx,
            &mut self.state.theme_dialog_state,
            &available_themes,
            &self.settings.theme,
        );

        match action {
            ThemeDialogAction::None => {}
            ThemeDialogAction::CreateTheme => {
                let base_theme = theme_service
                    .get_theme(&self.settings.theme)
                    .unwrap_or_else(|_| CalendarTheme::light());
                self.state.theme_creator_state.open_create(base_theme);
            }
            ThemeDialogAction::EditTheme(name) => {
                if let Ok(theme) = theme_service.get_theme(&name) {
                    self.state.theme_creator_state.open_edit(name, theme);
                }
            }
            ThemeDialogAction::DeleteTheme(name) => {
                if let Err(e) = theme_service.delete_theme(&name) {
                    log::error!("Failed to delete theme: {}", e);
                    self.toast_manager
                        .error(format!("Failed to delete theme: {}", e));
                } else {
                    log::info!("Successfully deleted theme: {}", name);
                    self.toast_manager
                        .success(format!("Deleted theme \"{}\"", name));
                    // Clear cached colors
                    self.state
                        .theme_dialog_state
                        .custom_theme_colors
                        .remove(&name);
                    // If we deleted the current theme, switch to Light
                    if self.settings.theme.eq_ignore_ascii_case(&name) {
                        self.select_theme(ctx, "Light".to_owned());
                    }
                }
            }
            ThemeDialogAction::ApplyTheme(name) => self.select_theme(ctx, name),
            ThemeDialogAction::PreviewTheme(name) => {
                // Temporarily apply theme for preview (don't save to settings)
                if let Ok(theme) = theme_service.get_theme(&name) {
                    theme.apply_to_context(ctx);
                    // Also update active_theme so all UI components use preview colors
                    self.active_theme = theme;
                    self.state.theme_dialog_state.preview_theme = Some(name);
                }
            }
            ThemeDialogAction::RevertPreview => self.apply_theme_from_db(ctx),
            ThemeDialogAction::DuplicateTheme { source, new_name } => {
                if let Err(e) = theme_service.duplicate_theme(&source, &new_name) {
                    log::error!("Failed to duplicate theme: {}", e);
                    self.toast_manager
                        .error(format!("Failed to duplicate: {}", e));
                } else {
                    log::info!(
                        "Successfully duplicated theme '{}' to '{}'",
                        source,
                        new_name
                    );
                    self.toast_manager
                        .success(format!("Created \"{}\"", new_name));
                    // Cache colors for the new theme
                    if let Ok(theme) = theme_service.get_theme(&new_name) {
                        self.state
                            .theme_dialog_state
                            .cache_theme_colors(&new_name, theme.preview_colors());
                    }
                }
            }
            ThemeDialogAction::ExportTheme(name) => {
                // Use native file dialog to save
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Export Theme")
                    .set_file_name(format!("{}.toml", name))
                    .add_filter("TOML files", &["toml"])
                    .save_file()
                {
                    if let Err(e) = theme_service.export_theme(&name, &path) {
                        log::error!("Failed to export theme: {}", e);
                        self.toast_manager.error(format!("Export failed: {}", e));
                    } else {
                        log::info!("Successfully exported theme to {:?}", path);
                        self.toast_manager.success("Theme exported");
                    }
                }
            }
            ThemeDialogAction::ImportTheme => {
                // Use native file dialog to open
                if let Some(path) = rfd::FileDialog::new()
                    .set_title("Import Theme")
                    .add_filter("TOML files", &["toml"])
                    .pick_file()
                {
                    match theme_service.import_theme(&path) {
                        Ok(name) => {
                            log::info!("Successfully imported theme: {}", name);
                            self.toast_manager.success(format!("Imported \"{}\"", name));
                            // Cache colors for the imported theme
                            if let Ok(theme) = theme_service.get_theme(&name) {
                                self.state
                                    .theme_dialog_state
                                    .cache_theme_colors(&name, theme.preview_colors());
                            }
                        }
                        Err(e) => {
                            log::error!("Failed to import theme: {}", e);
                            self.toast_manager.error(format!("Import failed: {}", e));
                        }
                    }
                }
            }
            ThemeDialogAction::Close => {
                self.state.theme_dialog_state.close();
            }
        }
    }

    pub(in crate::ui_egui) fn render_theme_creator(&mut self, ctx: &egui::Context) {
        let action = render_theme_creator(ctx, &mut self.state.theme_creator_state);

        match action {
            ThemeCreatorAction::None => {}
            ThemeCreatorAction::Save(name, theme) => {
                let theme_service = self.context.theme_service();
                if let Err(e) = theme_service.save_theme(&theme, &name) {
                    log::error!("Failed to save theme: {}", e);
                    self.state.theme_creator_state.validation_error =
                        Some(format!("Failed to save: {}", e));
                    self.state.theme_creator_state.is_open = true;
                } else {
                    log::info!("Successfully saved theme: {}", name);

                    self.state
                        .theme_dialog_state
                        .cache_theme_colors(&name, theme.preview_colors());
                    self.select_theme(ctx, name);
                    self.state.theme_creator_state.close();
                }
            }
            ThemeCreatorAction::Cancel => {
                self.state.theme_creator_state.close();
            }
        }
    }
}
