use super::windowing::WindowBackend;
use super::CalendarApp;
use crate::services::countdown::CountdownCardGeometry;

const MIN_ROOT_WIDTH: f32 = 320.0;
const MIN_ROOT_HEIGHT: f32 = 220.0;

#[derive(Default)]
pub(super) struct RootPlacement {
    display: Option<(f32, Option<egui::Vec2>)>,
    temporary: Option<CountdownCardGeometry>,
    settling: u8,
}

impl CalendarApp {
    pub(super) fn apply_pending_root_geometry(&mut self, ctx: &egui::Context) {
        let display = ctx.input(|i| (i.pixels_per_point(), i.viewport().monitor_size));
        let placement = &mut self.state.root_placement;
        let previous_display = placement.display.replace(display);
        let pending = self.state.pending_root_geometry.take();
        if pending.is_none() && previous_display == Some(display) {
            return;
        }
        // A new profile has no saved position. A Wayland compositor can
        // also report the monitor for the first time after the initial frame.
        let requested =
            if self.window_backend == WindowBackend::Wayland || placement.temporary.is_some() {
                pending.or_else(|| self.context.countdown_service().app_window_geometry())
            } else {
                // When dragging across monitors keep the user's new location.
                pending
            };
        let saved = requested.unwrap_or_else(|| {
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
        if !Self::is_plausible_root_geometry(&saved) {
            return;
        }
        let target = self.state.displays.root_target(ctx, saved);
        // Only suppress writes for a recovery we actually requested. A later
        // drag through a monitor edge must not lock out future geometry saves.
        placement.temporary = requested.filter(|&g| g != target).map(|_| target);
        if requested.is_none() && target == saved {
            return;
        }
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
        placement.settling = 3;
    }

    pub(super) fn capture_root_geometry(&mut self, ctx: &egui::Context) {
        let previous = self.context.countdown_service().app_window_geometry();
        let placement = &mut self.state.root_placement;
        let target = placement.temporary.or(previous);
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
        if let Some(saved) = previous {
            if target != previous || !geometry_changed(saved, geometry) {
                return;
            }
        }
        if Self::is_plausible_root_geometry(&geometry) {
            self.context
                .countdown_service_mut()
                .update_app_window_geometry(geometry);
        }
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
