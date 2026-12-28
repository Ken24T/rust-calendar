//! Display rectangles in physical pixels. Only X11 and Windows provide
//! desktop coordinates that can be used to validate saved window positions.

#[cfg(target_os = "linux")]
pub mod x11;

/// XWayland windows have an X11 handle but still run on a Wayland desktop.
#[cfg(target_os = "linux")]
pub fn wayland_session() -> bool {
    ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
        .iter()
        .any(|key| std::env::var(key).is_ok_and(|name| !name.is_empty()))
}

/// An active X11 monitor or a Windows working area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl MonitorRect {
    /// Returns true if `other` overlaps this monitor by at least
    /// `min_overlap_x` pixels horizontally **and** `min_overlap_y` pixels
    /// vertically.
    pub fn overlaps(&self, other: &MonitorRect, min_overlap_x: f32, min_overlap_y: f32) -> bool {
        let overlap_left = self.x.max(other.x);
        let overlap_right = (self.x + self.width).min(other.x + other.width);
        let overlap_top = self.y.max(other.y);
        let overlap_bottom = (self.y + self.height).min(other.y + other.height);

        let horizontal = overlap_right - overlap_left;
        let vertical = overlap_bottom - overlap_top;

        horizontal >= min_overlap_x && vertical >= min_overlap_y
    }

    /// Centre point of this rectangle.
    pub fn centre(&self) -> (f32, f32) {
        (self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
}

// ── Windows implementation ──────────────────────────────────────────────────

#[cfg(target_os = "windows")]
mod platform {
    use super::MonitorRect;

    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
    };
    use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;

    /// Enumerate all connected monitors via the Win32 API.
    /// Returns one `MonitorRect` per monitor using the **working area**
    /// (i.e. desktop area excluding the taskbar).
    pub fn enumerate_monitors() -> Vec<MonitorRect> {
        let mut monitors: Vec<MonitorRect> = Vec::new();

        unsafe {
            let monitors_ptr = &mut monitors as *mut Vec<MonitorRect> as isize;
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(monitor_enum_proc),
                LPARAM(monitors_ptr),
            );
        }

        monitors
    }

    /// Callback invoked once per monitor by `EnumDisplayMonitors`.
    unsafe extern "system" fn monitor_enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let monitors = &mut *(lparam.0 as *mut Vec<MonitorRect>);

        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };

        if GetMonitorInfoW(hmonitor, &mut info).as_bool() {
            // Use rcWork (excludes taskbar) rather than rcMonitor (full area)
            let work = info.rcWork;
            let monitor = MonitorRect {
                x: work.left as f32,
                y: work.top as f32,
                width: (work.right - work.left) as f32,
                height: (work.bottom - work.top) as f32,
            };
            if info.dwFlags & MONITORINFOF_PRIMARY != 0 {
                monitors.insert(0, monitor);
            } else {
                monitors.push(monitor);
            }
        }

        BOOL(1) // continue enumeration
    }
}

#[cfg(target_os = "windows")]
pub use platform::enumerate_monitors;

/// A one-off query for callers without a window handle. A Wayland session
/// can expose DISPLAY too, so only use X11 when there's no Wayland display.
/// The desktop app instead uses its window handle and a shared connection.
#[cfg(not(target_os = "windows"))]
pub fn enumerate_monitors() -> Vec<MonitorRect> {
    #[cfg(target_os = "linux")]
    if !wayland_session() && std::env::var_os("DISPLAY").is_some() {
        return x11::X11Monitors::default().read();
    }
    Vec::new()
}

/// Compatibility helper for callers explicitly supplying a single-screen
/// fallback. A missing size is not evidence of a display at the origin.
pub fn get_available_monitors(egui_monitor_size: Option<(f32, f32)>) -> Vec<MonitorRect> {
    let mut monitors = enumerate_monitors();
    if monitors.is_empty() {
        if let Some((width, height)) = egui_monitor_size {
            monitors.push(MonitorRect {
                x: 0.0,
                y: 0.0,
                width,
                height,
            });
        }
    }
    monitors
}

/// Check whether a rectangle (x, y, w, h) is sufficiently visible on at
/// least one of the supplied monitors.
///
/// "Sufficiently visible" means the overlap with some monitor is at least
/// `min_visible` pixels in both dimensions.
pub fn is_visible_on_any_monitor(
    monitors: &[MonitorRect],
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_visible: (f32, f32),
) -> bool {
    let rect = MonitorRect {
        x,
        y,
        width,
        height,
    };
    monitors
        .iter()
        .any(|m| m.overlaps(&rect, min_visible.0, min_visible.1))
}

/// Find the monitor whose centre is closest to the given point.
/// Returns the primary (first) monitor if the list has only one entry.
pub fn nearest_monitor(monitors: &[MonitorRect], x: f32, y: f32) -> Option<&MonitorRect> {
    monitors.iter().min_by(|a, b| {
        let (ax, ay) = a.centre();
        let (bx, by) = b.centre();
        let da = (ax - x).powi(2) + (ay - y).powi(2);
        let db = (bx - x).powi(2) + (by - y).powi(2);
        da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(x: f32, y: f32, w: f32, h: f32) -> MonitorRect {
        MonitorRect {
            x,
            y,
            width: w,
            height: h,
        }
    }

    #[test]
    fn overlap_fully_inside() {
        let m = monitor(0.0, 0.0, 1920.0, 1080.0);
        let w = monitor(100.0, 100.0, 800.0, 600.0);
        assert!(m.overlaps(&w, 200.0, 100.0));
    }

    #[test]
    fn overlap_partial_right() {
        // Window straddles right edge: 200px visible on monitor
        let m = monitor(0.0, 0.0, 1920.0, 1080.0);
        let w = monitor(1720.0, 100.0, 800.0, 600.0);
        assert!(m.overlaps(&w, 200.0, 100.0));
    }

    #[test]
    fn no_overlap_off_right() {
        let m = monitor(0.0, 0.0, 1920.0, 1080.0);
        let w = monitor(2000.0, 100.0, 800.0, 600.0);
        assert!(!m.overlaps(&w, 200.0, 100.0));
    }

    #[test]
    fn no_overlap_off_left() {
        let m = monitor(0.0, 0.0, 1920.0, 1080.0);
        let w = monitor(-900.0, 100.0, 800.0, 600.0);
        assert!(!m.overlaps(&w, 200.0, 100.0));
    }

    #[test]
    fn visible_on_second_monitor() {
        let monitors = vec![
            monitor(0.0, 0.0, 1920.0, 1080.0),
            monitor(1920.0, 0.0, 2560.0, 1440.0),
        ];
        assert!(is_visible_on_any_monitor(
            &monitors,
            2000.0,
            200.0,
            800.0,
            600.0,
            (200.0, 100.0)
        ));
    }

    #[test]
    fn not_visible_between_monitors() {
        // Gap scenario (unlikely but tests the logic)
        let monitors = vec![
            monitor(0.0, 0.0, 1920.0, 1080.0),
            monitor(2000.0, 0.0, 1920.0, 1080.0),
        ];
        // Window placed in the 80px gap
        assert!(!is_visible_on_any_monitor(
            &monitors,
            1920.0,
            0.0,
            80.0,
            80.0,
            (200.0, 100.0)
        ));
    }

    #[test]
    fn nearest_monitor_selects_closest() {
        let monitors = vec![
            monitor(0.0, 0.0, 1920.0, 1080.0),
            monitor(1920.0, 0.0, 2560.0, 1440.0),
        ];
        let m = nearest_monitor(&monitors, 3000.0, 500.0).unwrap();
        assert_eq!(m.x, 1920.0);
    }

    #[test]
    fn nearest_monitor_returns_none_for_empty_input() {
        let monitors = Vec::<MonitorRect>::new();
        assert!(nearest_monitor(&monitors, 10.0, 10.0).is_none());
    }

    #[test]
    fn empty_layout_does_not_imply_a_screen_at_the_origin() {
        assert!(!is_visible_on_any_monitor(
            &[],
            0.0,
            0.0,
            800.0,
            600.0,
            (100.0, 80.0)
        ));
    }
}
