use super::confirm::ConfirmDialogState;
use super::context::AppContext;
use super::countdown::CountdownUiState;
use super::state::{AppState, ViewType};
use super::toast::ToastManager;
use super::windowing::WindowBackend;
use super::CalendarApp;
use crate::models::settings::Settings;
use crate::services::countdown::CountdownService;
use crate::services::database::{self, Database};
use crate::services::notification::NotificationService;
use crate::services::settings::SettingsService;
use crate::ui_egui::commands::UndoManager;
use crate::ui_egui::dialogs::backup_manager::BackupManagerState;
use crate::ui_egui::theme::CalendarTheme;
use crate::ui_egui::views::CountdownRequest;
use chrono::{Duration, Local};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The window system must be chosen before eframe creates its first window.
pub struct PreparedCalendar {
    pub creator: eframe::AppCreator,
    pub prefer_xwayland: bool,
}

impl CalendarApp {
    /// Claim the calendar before eframe creates any windows.
    pub fn prepare() -> anyhow::Result<Option<eframe::AppCreator>> {
        Ok(Self::prepare_desktop()?.map(|launch| launch.creator))
    }

    /// Read the display preference only after acquiring the calendar lock.
    pub fn prepare_desktop() -> anyhow::Result<Option<PreparedCalendar>> {
        let Some(db) = Database::open_calendar(&calendar_path())? else {
            return Ok(None);
        };
        if database::is_installed_calendar(std::path::Path::new(db.path())) {
            if let Some(dirs) = directories::ProjectDirs::from("com", "RustCalendar", "CalendarApp")
            {
                CountdownService::migrate_json_to_database(
                    &dirs.data_dir().join("countdowns.json"),
                    db.connection(),
                )?;
            }
        }
        let settings = SettingsService::new(&db).get()?;
        Ok(Some(PreparedCalendar {
            prefer_xwayland: settings.prefer_xwayland,
            creator: Self::creator(db, settings),
        }))
    }

    /// The installer exercises the normal UI without reading a profile,
    /// opening a saved feed or migrating legacy countdowns.
    pub fn prepare_launch_check() -> anyhow::Result<eframe::AppCreator> {
        let db = Database::new(":memory:")?;
        db.initialize_schema()?;
        let settings = SettingsService::new(&db).get()?;
        Ok(Self::creator(db, settings))
    }

    fn creator(db: Database, settings: Settings) -> eframe::AppCreator {
        Box::new(move |cc| {
            let backend = WindowBackend::detect(cc);
            log::info!("Calendar window backend {backend:?}");
            // The app and its services share this connection for the process lifetime.
            let database = Box::leak(Box::new(db));
            let mut app = Self::load_ui_with_settings(&cc.egui_ctx, database, backend, settings)?;
            // Replacing the open database from a backup is not a new launch.
            app.prepare_minimization();
            app.sync_tray_to_settings(&cc.egui_ctx);
            Ok(Box::new(app))
        })
    }

    pub(super) fn load_ui(
        ctx: &egui::Context,
        database: &'static Database,
        window_backend: WindowBackend,
    ) -> anyhow::Result<Self> {
        let settings = SettingsService::new(database).get()?;
        Self::load_ui_with_settings(ctx, database, window_backend, settings)
    }

    fn load_ui_with_settings(
        ctx: &egui::Context,
        database: &'static Database,
        window_backend: WindowBackend,
        settings: Settings,
    ) -> anyhow::Result<Self> {
        // Backup restore can replace the contents of this same connection.
        crate::ui_egui::views::clear_read_only_ids(ctx);
        let mut countdown_service = CountdownService::load_from_database(database.connection())?;
        log::info!(
            "Loaded settings: default_card_width={}, default_card_height={}",
            settings.default_card_width,
            settings.default_card_height
        );

        let current_view = Self::parse_view_type(&settings.current_view);
        ctx.set_embed_viewports(false);

        Self::load_linked_events(&mut countdown_service, database);

        let pending_root_geometry = countdown_service.app_window_geometry();
        let countdown_ui = CountdownUiState::new(&countdown_service, window_backend);
        let notification_service = NotificationService::new();

        let context = AppContext::new(database, countdown_service, notification_service);

        let backup_manager_state = BackupManagerState::new(PathBuf::from(database.path()));
        let show_ribbon = settings.show_ribbon;
        let sync_startup_delay = Duration::try_minutes(settings.sync_startup_delay_minutes.max(0))
            .filter(|delay| Local::now().checked_add_signed(*delay).is_some())
            .ok_or_else(|| anyhow::anyhow!("Invalid calendar sync delay"))?;

        let mut app = Self {
            context,
            settings,
            frame_events: Default::default(),
            current_view,
            current_date: Local::now().date_naive(),
            show_event_dialog: false,
            show_settings_dialog: false,
            show_ribbon,
            active_theme: CalendarTheme::light(),
            event_dialog_state: None,
            event_dialog_date: None,
            event_dialog_time: None,
            event_dialog_recurrence: None,
            event_to_edit: None,
            pending_focus: None,
            countdown_ui,
            #[cfg(target_os = "linux")]
            cinnamon: super::cinnamon::Placement::new(window_backend),
            state: AppState::new(backup_manager_state, pending_root_geometry),
            toast_manager: ToastManager::new(),
            confirm_dialog: ConfirmDialogState::new(),
            active_category_filter: None,
            show_synced_events_only: false,
            selected_synced_source_id: None,
            calendar_sync_status_message: None,
            calendar_sync_status_is_error: false,
            calendar_sync_next_due_in: None,
            calendar_sync_poll_due_at: None,
            calendar_sync_idle: false,
            calendar_sync_result_rx: None,
            calendar_sync_in_progress: false,
            undo_manager: UndoManager::new(),
            calendar_sync_scheduler: Arc::new(Mutex::new(
                crate::services::calendar_sync::scheduler::CalendarSyncScheduler::with_startup_delay(
                    sync_startup_delay,
                ),
            )),
            tray_icon: None,
            window_backend,
            hidden_to_tray: false,
            exit_requested: false,
            tray_action_flag: Default::default(),
            tray_hwnd: 0,
            #[cfg(target_os = "windows")]
            tray_saved_pixel_pos: None,
            #[cfg(target_os = "windows")]
            tray_original_exstyle: 0,
        };

        #[cfg(target_os = "linux")]
        {
            // The Wayland client may have consumed WAYLAND_SOCKET. XWayland
            // also needs the option enabled so users can switch back.
            app.state.settings_dialog_state.wayland_desktop = window_backend
                == WindowBackend::Wayland
                || crate::utils::monitors::wayland_session();
        }
        app.apply_theme_from_db(ctx);
        Self::configure_fonts(ctx);
        crate::ui_egui::interface_scale::initialise(ctx, app.settings.ui_scale_percent);
        app.focus_on_current_time_if_visible();

        Ok(app)
    }

    /// Configure fonts to ensure UI glyphs (arrows, triangles) render correctly.
    fn configure_fonts(ctx: &egui::Context) {
        let mut fonts = egui::FontDefinitions::default();

        // Add NotoSansSymbols2 (bundled subset) as a fallback for UI glyphs
        // that may be missing from the default proportional font on some systems.
        // This covers ⏵ ⏷ (used by CollapsingHeader / ComboBox) and similar.
        fonts.font_data.insert(
            "noto_symbols2".to_owned(),
            egui::FontData::from_static(include_bytes!(
                "../../../assets/fonts/NotoSansSymbols2-Regular-Subset.ttf"
            )),
        );

        // Append as last-resort fallback for proportional text
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            family.push("noto_symbols2".to_owned());
        }
        // Also for monospace
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            family.push("noto_symbols2".to_owned());
        }

        ctx.set_fonts(fonts);
    }

    fn parse_view_type(view_str: &str) -> ViewType {
        match view_str {
            "Day" => ViewType::Day,
            "Week" => ViewType::Week,
            "WorkWeek" => ViewType::WorkWeek,
            "Month" => ViewType::Month,
            "Quarter" => ViewType::Month,
            _ => ViewType::Month,
        }
    }

    pub(super) fn fallback_theme_for_settings(settings: &Settings) -> CalendarTheme {
        if settings.theme.to_lowercase().contains("dark") {
            CalendarTheme::dark()
        } else {
            CalendarTheme::light()
        }
    }

    pub(super) fn apply_theme_from_db(&mut self, ctx: &egui::Context) {
        let theme_service = self.context.theme_service();

        // If use_system_theme is enabled, detect and use system preference
        let theme_name = if self.settings.use_system_theme {
            match dark_light::detect() {
                dark_light::Mode::Dark => "Dark".to_string(),
                dark_light::Mode::Light => "Light".to_string(),
                dark_light::Mode::Default => self.settings.theme.clone(),
            }
        } else {
            self.settings.theme.clone()
        };

        if let Ok(theme) = theme_service.get_theme(&theme_name) {
            theme.apply_to_context(ctx);
            self.active_theme = theme;
        } else {
            log::warn!("Theme '{}' not found, using fallback.", theme_name);
            let fallback = Self::fallback_theme_for_settings(&self.settings);
            fallback.apply_to_context(ctx);
            self.active_theme = fallback;
        }
    }

    pub(super) fn handle_update(&mut self, ctx: &egui::Context) {
        // Never resume workers or persist a stale UI after a failed rollback.
        if let Some(error) = &self.state.recovery_error {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.heading("Calendar recovery needs attention");
                ui.label(error);
                ui.label("Saving and sync have stopped to protect the calendar.");
                if ui.button("Exit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            return;
        }
        self.observe_minimization(ctx);
        if self.context.database().activation_requested() {
            self.request_main_window(ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(1));

        // System tray: poll events and intercept close-to-tray
        self.poll_tray_events(ctx);
        self.handle_close_to_tray(ctx);

        // Linux tray callbacks are delivered by GTK during frame updates.
        if self.tray_icon.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // Track outputs even with only countdowns on screen. The next visible
        // frame will restore the root if the calendar is currently in the tray.
        if self.state.displays.refresh(self.window_backend) {
            let service = self.context.countdown_service();
            self.state.pending_root_geometry = service.app_window_geometry();
            self.countdown_ui.prepare_viewports_for_show(service);
        }

        // Keep one path for cards, sync and notifications whether the root
        // window is visible, minimised by Wayland or hidden on another desktop.
        if !self.hidden_to_tray {
            self.render_calendar_window(ctx);
        }
        let countdown_scale = self
            .state
            .settings_dialog_state
            .countdown_scale(&self.settings);
        self.render_countdown_windows(ctx, countdown_scale);
        #[cfg(target_os = "linux")]
        if let Some(placement) = &mut self.cinnamon {
            placement.update(
                ctx,
                self.context.countdown_service_mut(),
                self.settings
                    .show_countdown_cards
                    .then_some(&self.countdown_ui),
                countdown_scale,
            );
        }
        self.flush_pending_event_bodies();
        if !self.hidden_to_tray {
            self.handle_dialogs(ctx);
            if self.state.recovery_error.is_some() {
                return;
            }
            self.render_date_picker_popup(ctx);
        }

        self.restore_minimization(ctx);

        // A completed sync may have moved or cancelled a linked event while
        // the desktop was asleep. Collect it before evaluating old deadlines.
        self.poll_manual_sync(ctx);
        if !self.exit_requested {
            self.run_calendar_sync_scheduler(ctx);
        }
        self.refresh_countdowns(ctx);
        self.check_and_show_countdown_notifications(ctx);
        self.persist_countdowns_if_needed();
        self.handle_confirm_dialog(ctx);
        if !self.hidden_to_tray {
            self.toast_manager.render(ctx, self.active_theme.is_dark);
        }
    }

    pub(super) fn render_calendar_window(&mut self, ctx: &egui::Context) {
        self.handle_file_drops(ctx);

        // Handle keyboard shortcuts
        self.handle_keyboard_shortcuts(ctx);

        // Apply pending theme change (from menu selection)
        if self.state.pending_theme_apply {
            self.apply_theme_from_db(ctx);
            self.state.pending_theme_apply = false;
        }

        self.apply_pending_root_geometry(ctx);

        self.render_menu_bar(ctx);
        self.frame_events = self.load_frame_events();

        // Render status bar (before sidebar and CentralPanel so it takes bottom space)
        self.render_status_bar(ctx);

        // Render sidebar (before CentralPanel so it takes left space)
        self.render_sidebar(ctx);

        let mut countdown_requests: Vec<CountdownRequest> = Vec::new();
        self.render_main_panel(ctx, &mut countdown_requests);
        self.frame_events = Default::default();

        if !countdown_requests.is_empty() {
            self.consume_countdown_requests(countdown_requests);
        }
    }

    fn render_countdown_windows(&mut self, ctx: &egui::Context, countdown_scale: u16) {
        if !self.settings.show_countdown_cards {
            return;
        }
        let render_result = self.countdown_ui.render_cards(
            ctx,
            &self.state.displays,
            self.context.countdown_service_mut(),
            self.settings.default_card_width,
            self.settings.default_card_height,
            countdown_scale,
        );

        // Handle requests to open event dialog from countdown cards
        for request in render_result.event_dialog_requests {
            self.request_main_window(ctx);
            self.open_event_dialog_for_card(request);
        }

        // Handle requests to navigate to a date
        for request in render_result.go_to_date_requests {
            self.request_main_window(ctx);
            self.current_date = request.date;
        }

        // Handle delete confirmation requests for countdown cards
        for request in render_result.delete_card_requests {
            self.request_main_window(ctx);
            self.confirm_dialog
                .request(super::confirm::ConfirmAction::DeleteCountdownCard {
                    card_id: request.card_id,
                    card_title: request.card_title,
                });
        }

        self.countdown_ui.render_settings_dialogs(
            ctx,
            &self.state.displays,
            self.context.countdown_service_mut(),
        );

        for request in self.countdown_ui.drain_delete_requests() {
            self.request_main_window(ctx);
            self.confirm_dialog
                .request(super::confirm::ConfirmAction::DeleteCountdownCard {
                    card_id: request.card_id,
                    card_title: request.card_title,
                });
        }
    }

    pub(super) fn handle_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.state.recovery_error.is_none() {
            self.save_minimization();
            self.persist_countdowns_if_needed();
        }
    }
}

fn calendar_path() -> PathBuf {
    #[cfg(debug_assertions)]
    {
        PathBuf::from("calendar.db")
    }

    #[cfg(not(debug_assertions))]
    {
        database::installed_calendar_path().unwrap_or_else(|| PathBuf::from("calendar_prod.db"))
    }
}
