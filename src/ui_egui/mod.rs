mod app;
pub mod commands;
pub mod dialogs;
pub mod drag;
mod event_dialog;
mod inline_date_picker;
mod interface_scale;
pub mod resize;
mod resize_drawing;
mod settings_calendar_sync;
mod settings_dialog;
pub mod theme;
mod theme_presets;
mod views;

pub use app::CalendarApp;

/// Give each native window the same identity as the Linux desktop launcher.
pub fn calendar_viewport() -> egui::ViewportBuilder {
    let builder = egui::ViewportBuilder::default();
    // Wayland groups windows by the .desktop filename without its extension.
    // Child viewports inherit the icon from eframe, but need their own app ID.
    #[cfg(target_os = "linux")]
    let builder = builder.with_app_id(env!("CARGO_PKG_NAME"));
    builder
}
