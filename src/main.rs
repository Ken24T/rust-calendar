// Rust Calendar Application
// Main entry point - using egui/eframe

// Hide console window on Windows in release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rust_calendar::ui_egui::CalendarApp;

use eframe::egui;

fn load_icon() -> Option<egui::IconData> {
    let icon_bytes = include_bytes!("../assets/icons/663353.png");

    // Decode PNG manually
    let decoder = png::Decoder::new(&icon_bytes[..]);
    let mut reader = match decoder.read_info() {
        Ok(reader) => reader,
        Err(err) => {
            log::warn!("Failed to read app icon PNG info: {}", err);
            return None;
        }
    };
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = match reader.next_frame(&mut buf) {
        Ok(info) => info,
        Err(err) => {
            log::warn!("Failed to decode app icon PNG: {}", err);
            return None;
        }
    };

    Some(egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}

fn main() -> eframe::Result<()> {
    // Suppress request and desktop diagnostics that may contain sign-in data.
    env_logger::Builder::from_default_env()
        .filter_module("oauth2", log::LevelFilter::Off)
        .filter_module("h2", log::LevelFilter::Warn)
        .filter_module("webbrowser", log::LevelFilter::Off)
        .filter_module("keyring", log::LevelFilter::Off)
        .filter_module("secret_service", log::LevelFilter::Off)
        .filter_module("zbus", log::LevelFilter::Warn)
        .filter_module("reqwest", log::LevelFilter::Warn)
        .filter_module("hyper", log::LevelFilter::Warn)
        .init();

    let result = run_calendar();
    if let Err(eframe::Error::AppCreation(err)) = &result {
        log::error!("Cannot open calendar: {err:#}");
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Cannot open Rust Calendar")
            .set_description(format!("{err:#}"))
            .show();
    }
    result
}

fn run_calendar() -> eframe::Result<()> {
    log::info!("Starting Rust Calendar Application (egui version)");

    let creator = match CalendarApp::prepare() {
        Ok(Some(creator)) => creator,
        Ok(None) => {
            log::info!("This calendar is already open");
            return Ok(());
        }
        Err(err) => return Err(eframe::Error::AppCreation(err.into())),
    };

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1200.0, 800.0])
        .with_min_inner_size([800.0, 600.0])
        .with_title("Rust Calendar")
        .with_active(true)
        .with_drag_and_drop(true);

    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }

    // Follow winit's pre-launch display selection. A covered Wayland card can
    // block the shared GL thread indefinitely while waiting for a frame callback.
    // Let egui schedule repaints instead of waiting inside each surface swap.
    let wayland = cfg!(target_os = "linux")
        && ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .iter()
            .any(|name| std::env::var(name).is_ok_and(|value| !value.is_empty()));
    let options = eframe::NativeOptions {
        viewport,
        vsync: !wayland,
        ..Default::default()
    };

    eframe::run_native("Rust Calendar", options, creator)
}
