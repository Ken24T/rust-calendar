// Rust Calendar Application
// Main entry point - using egui/eframe

// Hide console window on Windows in release builds
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rust_calendar::ui_egui::{calendar_viewport, CalendarApp};

use eframe::egui;

#[cfg(target_os = "linux")]
mod linux_display;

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
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("{}", rust_calendar::build_info::version());
        return Ok(());
    }
    let check = args.iter().any(|arg| arg == "--check-launch");
    #[cfg(target_os = "linux")]
    linux_display::sanitize_display_environment();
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

    let result = run_calendar(check, &args);
    if check {
        return result;
    }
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

fn run_calendar(check: bool, args: &[std::ffi::OsString]) -> eframe::Result<()> {
    log::info!("Starting Rust Calendar Application (egui version)");

    let prepared = if check {
        CalendarApp::prepare_launch_check().map(|creator| Some((creator, false)))
    } else {
        CalendarApp::prepare_desktop().map(|app| app.map(|app| (app.creator, app.prefer_xwayland)))
    };
    let (creator, prefer_xwayland) = match prepared {
        Ok(Some(launch)) => launch,
        Ok(None) => {
            log::info!("This calendar is already open");
            return Ok(());
        }
        Err(err) => return Err(eframe::Error::AppCreation(err.into())),
    };

    let mut viewport = calendar_viewport()
        // Glow chooses one surface format for every viewport at startup.
        // Countdown windows need an alpha channel even if enabled later.
        .with_transparent(true)
        .with_inner_size([1200.0, 800.0])
        // A scaled laptop panel may have less than 600 logical points
        // between the title bar and desktop panel.
        .with_min_inner_size([640.0, 400.0])
        .with_title(if check {
            "Rust Calendar launch check"
        } else {
            "Rust Calendar"
        })
        .with_active(!check)
        .with_drag_and_drop(true);

    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    #[cfg(target_os = "linux")]
    let options = linux_display::configure(options, prefer_xwayland, args)?;
    #[cfg(not(target_os = "linux"))]
    let _ = (prefer_xwayland, args);

    if check {
        return eframe::run_native(
            "Rust Calendar launch check",
            options,
            Box::new(move |cc| {
                Ok(Box::new(LaunchCheck {
                    app: creator(cc)?,
                    frames: 0,
                }))
            }),
        );
    }
    eframe::run_native("Rust Calendar", options, creator)
}

// Only acknowledge startup after the native event loop has run a whole frame.
struct LaunchCheck {
    app: Box<dyn eframe::App>,
    frames: u8,
}

impl eframe::App for LaunchCheck {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        match self.frames {
            0 => {
                self.app.update(ctx, frame);
                ctx.request_repaint();
            }
            1 => {
                println!("Rust Calendar launch OK");
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            _ => return,
        }
        self.frames += 1;
    }
}
