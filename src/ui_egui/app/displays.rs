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

    pub(super) fn monitors(&self) -> &[MonitorRect] {
        &self.monitors
    }

    pub(super) fn primary_origin(&self, ctx: &Context) -> (f32, f32) {
        self.monitors.first().map_or((0.0, 0.0), |m| {
            let scale = ctx.native_pixels_per_point().unwrap_or(1.0);
            (m.x / scale, m.y / scale)
        })
    }

    /// The main window needs its controls and status bar on screen. A saved
    /// origin can be valid even when its previous size no longer fits.
    pub(super) fn root_target(&self, ctx: &Context, saved: Geometry) -> Geometry {
        let zoom = ctx.zoom_factor();
        let (scale, screen, frame) = ctx.input(|i| {
            let v = i.viewport();
            let frame = v
                .outer_rect
                .zip(v.inner_rect)
                .map(|(outer, inner)| outer.size() - inner.size())
                .filter(|size| size.is_finite() && size.x >= 0.0 && size.y > 0.0)
                // Before the first configure, frame extents may be missing.
                .unwrap_or(egui::vec2(16.0, 48.0) / zoom);
            (i.pixels_per_point(), v.monitor_size, frame)
        });
        fit_root(&self.monitors, scale, screen, frame, saved)
    }

    /// egui saves positions in the points of each window's own viewport.
    pub(super) fn place(
        &self,
        ctx: &Context,
        id: ViewportId,
        saved: Geometry,
        index: usize,
        zoom: f32,
    ) -> Geometry {
        if self.monitors.is_empty() {
            return saved;
        }
        let scale = ctx.input(|i| {
            i.raw
                .viewports
                .get(&id)
                .and_then(|v| v.native_pixels_per_point)
                .or(i.viewport().native_pixels_per_point)
                .unwrap_or(1.0)
                * zoom
        });
        place(&self.monitors, scale, saved, index)
    }
}

fn fit_root(
    monitors: &[MonitorRect],
    scale: f32,
    screen: Option<egui::Vec2>,
    frame: egui::Vec2,
    saved: Geometry,
) -> Geometry {
    if !scale.is_finite() || scale <= 0.0 {
        return saved;
    }
    let mut target = place(monitors, scale, saved, 0);
    let window = egui::Rect::from_min_size(
        egui::pos2(target.x, target.y),
        egui::vec2(target.width, target.height) + frame,
    );
    // Choose the output containing most of the window, including for
    // negative origins, monitor gaps and layouts with different resolutions.
    let bounds = monitors
        .iter()
        .map(|m| {
            egui::Rect::from_min_size(
                egui::pos2(m.x, m.y) / scale,
                egui::vec2(m.width, m.height) / scale,
            )
        })
        .max_by(|a, b| {
            let overlap = |r: &egui::Rect| {
                let common = r.intersect(window);
                if common.is_positive() {
                    common.area()
                } else {
                    0.0
                }
            };
            overlap(a).total_cmp(&overlap(b))
        });
    // Native Wayland supplies a logical monitor size but no global position.
    let Some(size) = bounds.map(|r| r.size()).or(screen) else {
        return target;
    };
    let room = size - frame;
    if !room.is_finite() || room.x < 1.0 || room.y < 1.0 {
        return target;
    }
    target.width = target.width.min(room.x);
    target.height = target.height.min(room.y);
    if let Some(rect) = bounds {
        target.x = target
            .x
            .clamp(rect.left(), rect.left() + (room.x - target.width));
        target.y = target
            .y
            .clamp(rect.top(), rect.top() + (room.y - target.height));
    }
    target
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
