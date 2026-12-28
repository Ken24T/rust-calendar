use super::windowing::WindowBackend;
use super::CalendarApp;
use crate::services::countdown::CountdownCardGeometry;

const MIN_ROOT_WIDTH: f32 = 320.0;
const MIN_ROOT_HEIGHT: f32 = 220.0;

impl CalendarApp {
    pub(super) fn apply_pending_root_geometry(&mut self, ctx: &egui::Context) {
        let Some(saved) = self.state.pending_root_geometry.take() else {
            return;
        };
        if !Self::is_plausible_root_geometry(&saved) {
            return;
        }
        let target = self
            .state
            .displays
            .place(ctx, egui::ViewportId::ROOT, saved, 0);
        if self.window_backend != WindowBackend::Wayland {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                target.x, target.y,
            )));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
            target.width,
            target.height,
        )));
        // The first measurements still describe the window before the commands.
        self.state.root_settling = 3;
    }

    pub(super) fn capture_root_geometry(&mut self, ctx: &egui::Context) {
        let previous = self.context.countdown_service().app_window_geometry();
        let Some(geometry) = self.window_backend.measure(ctx, previous) else {
            return;
        };
        if self.state.root_settling > 0 {
            self.state.root_settling -= 1;
            return;
        }
        if let Some(saved) = previous {
            let target = self
                .state
                .displays
                .place(ctx, egui::ViewportId::ROOT, saved, 0);
            if target != saved || !geometry_changed(saved, geometry) {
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
