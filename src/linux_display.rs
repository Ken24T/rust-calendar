//! Select the calendar's window system before the first native window.
use rust_calendar::utils::monitors::wayland_session;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use winit::platform::x11::EventLoopBuilderExtX11;
use x11rb::connection::Connection;

#[derive(Debug, Eq, PartialEq)]
enum Display {
    Default,
    Wayland,
    XWayland,
}

/// Discard unusable display hints in this process before starting threads.
pub(super) fn sanitize_display_environment() {
    if !wayland_session() {
        return;
    }
    let Some(display) = std::env::var("DISPLAY").ok() else {
        return;
    };
    // egui initializes the X clipboard even on Wayland. The X client adds
    // 6000 to the display number in a u16, which can abort native startup.
    if invalid_display_number(&display) {
        std::env::remove_var("DISPLAY");
        return;
    }
    // An X11 login can inherit a dead Wayland socket after switching sessions.
    // Preserve live nested compositors and explicitly passed Wayland FDs.
    if !display.is_empty()
        && std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("x11")
        && !std::env::var("WAYLAND_SOCKET").is_ok_and(|fd| !fd.is_empty())
        && stale_wayland_socket()
    {
        std::env::remove_var("WAYLAND_DISPLAY");
    }
}

fn stale_wayland_socket() -> bool {
    let Some(name) = std::env::var_os("WAYLAND_DISPLAY") else {
        return false;
    };
    let path = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default()).join(name);
    path.is_absolute()
        && UnixStream::connect(path).is_err_and(|error| {
            matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::ConnectionRefused
            )
        })
}

fn invalid_display_number(value: &str) -> bool {
    value
        .rsplit_once(':')
        .and_then(|(_, tail)| tail.split('.').next())
        .and_then(|number| number.parse::<u16>().ok())
        .is_some_and(|number| number.checked_add(6000).is_none())
}

// XWayland is local. Use only its Unix socket so a stale DISPLAY never
// triggers a TCP fallback or diverts the app to a forwarded X server.
fn local_display(display: &str) -> Option<String> {
    let local = display.strip_prefix("unix/").unwrap_or(display);
    let number = local
        .strip_prefix(':')
        .or_else(|| local.strip_prefix("unix:"))?;
    let (display, screen) = number.split_once('.').unwrap_or((number, "0"));
    let display = display.parse::<u16>().ok()?;
    let screen = screen.parse::<u16>().ok()?;
    Some(format!("unix/:{display}.{screen}"))
}

fn xwayland_available() -> bool {
    let Some(display) = std::env::var("DISPLAY")
        .ok()
        .as_deref()
        .and_then(local_display)
    else {
        return false;
    };
    if !has_x11_keyboard() {
        return false;
    }
    // An existing socket may accept connections without completing setup.
    let (sender, receiver) = mpsc::channel();
    let probe = std::thread::Builder::new().spawn(move || {
        let usable = x11rb::connect(Some(&display))
            .is_ok_and(|(conn, index)| index < conn.setup().roots.len());
        let _ = sender.send(usable);
    });
    probe.is_ok()
        && receiver
            .recv_timeout(Duration::from_secs(2))
            .unwrap_or(false)
}

// winit loads the keyboard extension dynamically and panics if it is missing.
// Check with the same loader before making a choice we cannot undo.
fn has_x11_keyboard() -> bool {
    xkbcommon_dl::x11::xkbcommon_x11_option().is_some()
}

fn select(
    wayland: bool,
    prefer_xwayland: bool,
    args: &[OsString],
    x_available: impl FnOnce() -> bool,
) -> Display {
    if !wayland {
        return Display::Default;
    }
    let requested = args.iter().rev().find_map(|arg| match arg.to_str()? {
        "--x11" => Some(true),
        "--native-wayland" => Some(false),
        _ => None,
    });
    if requested.unwrap_or(prefer_xwayland) {
        if x_available() {
            return Display::XWayland;
        }
        log::warn!("XWayland unavailable. Using native Wayland for this launch.");
    }
    Display::Wayland
}

pub(super) fn configure(
    options: eframe::NativeOptions,
    prefer_xwayland: bool,
    args: &[OsString],
) -> eframe::Result<eframe::NativeOptions> {
    let display = select(wayland_session(), prefer_xwayland, args, xwayland_available);
    configure_display(options, display)
}

fn configure_display(
    mut options: eframe::NativeOptions,
    display: Display,
) -> eframe::Result<eframe::NativeOptions> {
    match display {
        Display::Wayland | Display::XWayland => {
            // All windows share one rendering thread. Cinnamon can throttle
            // a covered countdown to one swap per second on either backend,
            // stalling input in the calendar. Let egui schedule repaints.
            options.vsync = false;
            if display == Display::XWayland {
                options.event_loop_builder = Some(Box::new(|builder| {
                    builder.with_x11();
                }));
            }
        }
        Display::Default => {
            if std::env::var_os("DISPLAY").is_some() && !has_x11_keyboard() {
                return Err(eframe::Error::AppCreation(
                    "X11 keyboard support is missing. Install libxkbcommon-x11-0 on Mint, Ubuntu or Debian and reopen Rust Calendar.".into(),
                ));
            }
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covered_countdowns_must_not_block_the_shared_renderer_on_wayland() {
        for display in [Display::XWayland, Display::Wayland] {
            let xwayland = display == Display::XWayland;
            let options = configure_display(eframe::NativeOptions::default(), display).unwrap();
            assert!(!options.vsync, "blocking buffer swap, XWayland={xwayland}");
            assert_eq!(options.event_loop_builder.is_some(), xwayland);
        }
    }

    #[test]
    fn automatic_selection_never_probes_x11() {
        let no_probe = || panic!("unexpected X11 connection");
        assert_eq!(select(false, true, &[], no_probe), Display::Default);
        assert_eq!(select(true, false, &[], no_probe), Display::Wayland);
    }

    #[test]
    fn xwayland_requires_a_reachable_display() {
        assert_eq!(select(true, true, &[], || true), Display::XWayland);
        assert_eq!(select(true, true, &[], || false), Display::Wayland);
    }

    #[test]
    fn temporary_overrides_take_precedence() {
        let native = [OsString::from("--native-wayland")];
        assert_eq!(select(true, true, &native, || panic!()), Display::Wayland);
        let x11 = [OsString::from("--x11"), OsString::from("--check-launch")];
        assert_eq!(select(true, false, &x11, || true), Display::XWayland);
        assert_eq!(select(true, false, &x11, || false), Display::Wayland);
    }

    #[test]
    fn local_sockets_only() {
        for input in [":1", ":1.0", "unix/:1", "unix:1.0"] {
            assert_eq!(local_display(input).as_deref(), Some("unix/:1.0"));
        }
        for input in ["", ":", ":65536", ":0.bad", "host:1", "localhost:10.0"] {
            assert_eq!(local_display(input), None);
        }
    }

    #[test]
    fn ignores_impossible_x11_port_numbers() {
        assert!(!invalid_display_number(":0"));
        assert!(!invalid_display_number(":59535.0"));
        assert!(invalid_display_number(":59536"));
        assert!(invalid_display_number("unix/:65533.0"));
    }
}
