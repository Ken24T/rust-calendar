//! Actual monitor bounds and temporary recovery when an output is missing.
use super::windowing::WindowBackend;
use crate::services::countdown::CountdownCardGeometry as Geometry;
use crate::utils::monitors::{nearest_monitor, MonitorRect};
use egui::{Context, ViewportId};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Displays {
    monitors: Vec<MonitorRect>,
    checked: Option<Instant>,
    #[cfg(target_os = "linux")]
    x11: crate::utils::monitors::x11::X11Monitors,
}

impl Displays {
    /// Share one layout across windows. Refresh on RandR events and periodically
    /// for Windows and X servers which don't report every layout change.
    pub(super) fn refresh(&mut self, backend: WindowBackend) -> bool {
        if backend == WindowBackend::Wayland {
            return false;
        }
        #[cfg(target_os = "linux")]
        let notified = self.x11.changed();
        #[cfg(not(target_os = "linux"))]
        let notified = false;
        if !notified
            && self
                .checked
                .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            return false;
        }
        #[cfg(target_os = "linux")]
        let next = if backend == WindowBackend::X11 {
            self.x11.read()
        } else {
            Vec::new()
        };
        #[cfg(target_os = "windows")]
        let next = crate::utils::monitors::enumerate_monitors();
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        let next = Vec::new();

        self.update(next)
    }

    fn update(&mut self, next: Vec<MonitorRect>) -> bool {
        let checked_before = self.checked.replace(Instant::now()).is_some();
        if next.is_empty() || next == self.monitors {
            return false;
        }
        log::debug!("Active displays in physical pixels: {next:?}");
        self.monitors = next;
        // First successful query after a startup failure needs to re-place
        // already-open windows too.
        checked_before
    }

    pub(super) fn primary_origin(&self, ctx: &Context) -> (f32, f32) {
        self.monitors.first().map_or((0.0, 0.0), |m| {
            let scale = ctx.pixels_per_point();
            (m.x / scale, m.y / scale)
        })
    }

    /// egui saves positions in the points of each window's own viewport.
    pub(super) fn place(
        &self,
        ctx: &Context,
        id: ViewportId,
        saved: Geometry,
        index: usize,
    ) -> Geometry {
        if self.monitors.is_empty() {
            return saved;
        }
        let zoom = ctx.zoom_factor();
        let scale = ctx.input(|i| {
            i.raw
                .viewports
                .get(&id)
                .and_then(|v| v.native_pixels_per_point)
                .map(|native| native * zoom)
                .unwrap_or(i.pixels_per_point())
        });
        place(&self.monitors, scale, saved, index)
    }
}

/// Keep the original layout in the database. Only the viewport uses this
/// fallback until the monitor returns or the user resets the card positions.
fn place(monitors: &[MonitorRect], scale: f32, saved: Geometry, index: usize) -> Geometry {
    if monitors.is_empty() || !scale.is_finite() || scale <= 0.0 {
        return saved;
    }
    let rect = MonitorRect {
        x: saved.x * scale,
        y: saved.y * scale,
        width: saved.width * scale,
        height: saved.height * scale,
    };
    if saved.is_plausible()
        && monitors.iter().any(|m| {
            m.overlaps(
                &rect,
                rect.width.min(400.0 * scale) / 2.0,
                rect.height.min(200.0 * scale) / 2.0,
            ) && rect.y >= m.y - 2.0 * scale
        })
    {
        return saved;
    }
    let monitor = nearest_monitor(monitors, rect.x, rect.y).unwrap();
    let area = egui::vec2(monitor.width, monitor.height) / scale;
    let dimension = |value: f32, available: f32| {
        if value.is_finite() && value >= 20.0 {
            value.min(available)
        } else {
            160.0_f32.min(available)
        }
    };
    let width = dimension(saved.width, area.x);
    let height = dimension(saved.height, area.y);
    let margin = 40.0 + 28.0 * (index % 12) as f32;
    Geometry {
        x: monitor.x / scale + margin.min((area.x - width).max(0.0) / 2.0),
        y: monitor.y / scale + margin.min((area.y - height).max(0.0) / 2.0),
        width,
        height,
    }
}

#[cfg(test)]
mod tests;
