use crate::services::category::CategoryService;
use crate::services::countdown::CountdownService;
use crate::services::database::Database;
use crate::services::event::EventService;
use crate::services::notification::NotificationService;
use crate::services::settings::SettingsService;
use crate::services::theme::ThemeService;

/// Shared access point for services and resources that multiple app modules need.
pub struct AppContext {
    database: &'static Database,
    countdown_service: CountdownService,
    notification_service: NotificationService,
}

impl AppContext {
    pub fn new(
        database: &'static Database,
        countdown_service: CountdownService,
        notification_service: NotificationService,
    ) -> Self {
        Self {
            database,
            countdown_service,
            notification_service,
        }
    }

    pub fn database(&self) -> &'static Database {
        self.database
    }

    pub fn countdown_service(&self) -> &CountdownService {
        &self.countdown_service
    }

    pub fn countdown_service_mut(&mut self) -> &mut CountdownService {
        &mut self.countdown_service
    }

    pub fn notification_service_mut(&mut self) -> &mut NotificationService {
        &mut self.notification_service
    }

    pub fn settings_service(&self) -> SettingsService<'_> {
        SettingsService::new(self.database)
    }

    pub fn theme_service(&self) -> ThemeService<'_> {
        ThemeService::new(self.database)
    }

    pub fn event_service(&self) -> EventService<'_> {
        EventService::new(self.database.connection())
    }

    pub fn category_service(&self) -> CategoryService<'_> {
        CategoryService::new(self.database.connection())
    }
}
