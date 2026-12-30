use super::windowing::WindowBackend;
use super::CalendarApp;
use crate::services::countdown::CountdownCardGeometry;

const MIN_ROOT_WIDTH: f32 = 320.0;
const MIN_ROOT_HEIGHT: f32 = 220.0;

#[derive(Default)]
pub(super) struct RootPlacement {
    display: Option<(f32, Option<egui::Vec2>)>,
    content_limit: Option<[i32; 2]>,
    zoom: Option<f32>,
    temporary: Option<CountdownCardGeometry>,
    x11_normal: Option<CountdownCardGeometry>,
    normal_after_remap: Option<CountdownCardGeometry>,
    settling: u8,
    maximization: Maximization,
}

#[derive(Default)]
enum Maximization {
    #[default]
    Initial,
    Requested(f64),
    Tracking,
}

// Desktop coordinates ignore app zoom. Countdown dimensions follow the UI,
// while the calendar's frame keeps its desktop size as the user zooms.
pub(super) fn scale_origin(mut g: CountdownCardGeometry, factor: f32) -> CountdownCardGeometry {
    g.x *= factor;
    g.y *= factor;
    g
}

pub(super) fn scale_rect(mut g: CountdownCardGeometry, factor: f32) -> CountdownCardGeometry {
    g.width *= factor;
    g.height *= factor;
    scale_origin(g, factor)
}

impl CalendarApp {
    /// Cinnamon treats a remapped X11 window like a new window and may
    /// centre it. Reuse the startup correction while the frame reappears,
    /// without resizing it or recording the compositor's temporary position.
    pub(super) fn restore_x11_tray_position(&mut self, ctx: &egui::Context) {
        let placement = &mut self.state.root_placement;
        placement.settling = 3;
        if self.exit_requested {
            return;
        }
        let service = self.context.countdown_service();
        let normal = placement
            .x11_normal
            .or(placement.temporary)
            .or_else(|| service.app_window_geometry());
        if service.app_window_maximized() {
            // Remapping can also discard the window manager's unmaximised
            // bounds. Apply them when the user returns to a normal window.
            placement.normal_after_remap = normal;
            placement.maximization = Maximization::Initial;
        } else if self.state.pending_root_geometry.is_none() {
            // Let a display change queued while hidden take precedence.
            if let Some(saved) = normal {
                let origin = egui::pos2(saved.x, saved.y) / ctx.zoom_factor();
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(origin));
            }
        }
        ctx.request_repaint();
    }

    pub(super) fn apply_pending_root_geometry(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| {
            let v = i.viewport();
            v.maximized == Some(true) || v.minimized == Some(true) || v.fullscreen == Some(true)
        }) {
            return;
        }
        let zoom = ctx.zoom_factor();
        let placement = &mut self.state.root_placement;
        // On a zoom change egui updates screen_rect one frame before the
        // native viewport reports its bounds in the new units.
        if placement.zoom.replace(zoom).is_some_and(|old| old != zoom) {
            placement.settling = placement.settling.max(1);
            ctx.request_repaint();
            return;
        }
        let display = ctx.input(|i| {
            let v = i.viewport();
            (
                v.native_pixels_per_point.unwrap_or(1.0),
                v.monitor_size.map(|s| (s * zoom).round()),
            )
        });
        let previous_display = placement.display.replace(display);
        #[cfg(target_os = "linux")]
        let content_limit = if let Some(cinnamon) = &mut self.cinnamon {
            // The scale event can precede the new work area. Let Cinnamon
            // remeasure this frame before issuing a size for the old display.
            if previous_display.is_some_and(|old| old != display)
                && cinnamon.root_content_limit.is_some()
            {
                cinnamon.schedule_reflow();
                placement.settling = 3;
                ctx.request_repaint();
                return;
            }
            cinnamon.root_content_limit
        } else {
            None
        };
        #[cfg(not(target_os = "linux"))]
        let content_limit = None;
        let pending = self.state.pending_root_geometry.take();
        let remapped = placement.normal_after_remap.take();
        if pending.is_none()
            && previous_display == Some(display)
            && placement.content_limit == content_limit
        {
            if let Some(normal) = remapped {
                self.send_root_geometry(ctx, scale_rect(normal, zoom.recip()));
            }
            return;
        }
        // A change of display supersedes measurements on the old layout.
        placement.x11_normal = None;
        placement.content_limit = content_limit;
        // A new profile has no saved position. A Wayland compositor can
        // also report the monitor for the first time after the initial frame.
        let requested =
            if self.window_backend == WindowBackend::Wayland || placement.temporary.is_some() {
                pending.or_else(|| self.context.countdown_service().app_window_geometry())
            } else {
                // When dragging across monitors keep the user's new location.
                pending
            };
        let saved = requested
            .map(|g| scale_rect(g, zoom.recip()))
            .unwrap_or_else(|| {
                ctx.input(|i| {
                    geometry_from_viewport_info(i.viewport()).unwrap_or_else(|| {
                        let size = i.screen_rect.size();
                        CountdownCardGeometry {
                            width: size.x,
                            height: size.y,
                            ..Default::default()
                        }
                    })
                })
            });
        if !Self::is_plausible_root_geometry(&scale_rect(saved, zoom)) {
            return;
        }
        let target = match content_limit {
            Some([width, height])
                if width >= MIN_ROOT_WIDTH as i32 && height >= MIN_ROOT_HEIGHT as i32 =>
            {
                CountdownCardGeometry {
                    width: saved.width.min(width as f32 / zoom),
                    height: saved.height.min(height as f32 / zoom),
                    ..saved
                }
            }
            _ => self.state.displays.root_target(ctx, saved),
        };
        // Only suppress writes for a recovery we actually requested. A later
        // drag through a monitor edge must not lock out future geometry saves.
        placement.temporary = requested
            .filter(|_| saved != target)
            .map(|_| scale_rect(target, zoom));
        if requested.is_none() && target == saved {
            return;
        }
        self.send_root_geometry(ctx, target);
    }

    fn send_root_geometry(&mut self, ctx: &egui::Context, target: CountdownCardGeometry) {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
            target.width,
            target.height,
        )));
        if self.window_backend != WindowBackend::Wayland {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                target.x, target.y,
            )));
        }
        // The first measurements still describe the window before the commands.
        self.state.root_placement.settling = 3;
    }

    pub(super) fn capture_root_geometry(&mut self, ctx: &egui::Context) {
        if !self.track_window_state(ctx) {
            return;
        }
        let previous = self.context.countdown_service().app_window_geometry();
        let placement = &mut self.state.root_placement;
        let zoom = ctx.zoom_factor();
        let target = placement
            .x11_normal
            .or(placement.temporary)
            .or(previous)
            .map(|g| scale_rect(g, zoom.recip()));
        let Some(geometry) = self.window_backend.measure(ctx, target) else {
            return;
        };
        if placement.settling > 0 {
            // Some window managers choose their own initial position before
            // processing the resize. Correct it once after the frame appears.
            if placement.settling == 2 && self.window_backend == WindowBackend::X11 {
                let expected =
                    target.unwrap_or_else(|| self.state.displays.root_target(ctx, geometry));
                if (expected.x - geometry.x).abs() > 2.0 || (expected.y - geometry.y).abs() > 2.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                        expected.x, expected.y,
                    )));
                }
            }
            placement.settling -= 1;
            ctx.request_repaint();
            return;
        }
        let geometry = scale_rect(geometry, zoom);
        if !Self::is_plausible_root_geometry(&geometry) {
            return;
        }
        // Even when a smaller screen temporarily constrains the window,
        // remember moves for this tray session without replacing the layout
        // saved for the original display.
        if self.window_backend == WindowBackend::X11 {
            placement.x11_normal = Some(geometry);
        }
        if placement.temporary.is_some()
            || previous.is_some_and(|saved| !geometry_changed(saved, geometry))
        {
            return;
        }
        self.context
            .countdown_service_mut()
            .update_app_window_geometry(geometry);
    }

    /// Restore once, after the normal bounds have been sent. Only measure
    /// those bounds when the compositor reports a normal window again.
    fn track_window_state(&mut self, ctx: &egui::Context) -> bool {
        let (maximized, skip, now) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.maximized,
                v.minimized == Some(true) || v.fullscreen == Some(true),
                i.time,
            )
        });
        if skip {
            return false;
        }
        let placement = &mut self.state.root_placement;
        let service = self.context.countdown_service_mut();
        if maximized != Some(true) {
            match placement.maximization {
                Maximization::Initial if service.app_window_maximized() => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                    placement.maximization = Maximization::Requested(now);
                    return false;
                }
                // The request is asynchronous. Ignore stale normal frames
                // without repeatedly forcing a state the desktop may decline.
                Maximization::Requested(start) if now - start < 2.0 => return false,
                _ => {}
            }
        }
        placement.maximization = Maximization::Tracking;
        if let Some(maximized) = maximized {
            service.set_app_window_maximized(maximized);
        }
        // Some backends can omit the state on a frame. Preserve the last
        // known state and never record maximised dimensions as normal bounds.
        !service.app_window_maximized()
    }

    pub(super) fn is_plausible_root_geometry(geometry: &CountdownCardGeometry) -> bool {
        geometry.is_plausible()
            && geometry.width >= MIN_ROOT_WIDTH
            && geometry.height >= MIN_ROOT_HEIGHT
    }
}

pub(super) fn viewport_info(
    ctx: &egui::Context,
    viewport_id: egui::ViewportId,
) -> Option<egui::ViewportInfo> {
    ctx.input(|input| input.raw.viewports.get(&viewport_id).cloned())
}

pub(super) fn geometry_from_viewport_info(
    info: &egui::ViewportInfo,
) -> Option<CountdownCardGeometry> {
    let inner = info.inner_rect?;
    let (outer_left, outer_top) = info
        .outer_rect
        .map(|outer| (outer.left(), outer.top()))
        .unwrap_or((inner.left(), inner.top()));

    Some(CountdownCardGeometry {
        x: outer_left,
        y: outer_top,
        width: inner.width(),
        height: inner.height(),
    })
}

pub(super) fn geometry_changed(a: CountdownCardGeometry, b: CountdownCardGeometry) -> bool {
    (a.x - b.x).abs() > 2.0
        || (a.y - b.y).abs() > 2.0
        || (a.width - b.width).abs() > 1.0
        || (a.height - b.height).abs() > 1.0
}
