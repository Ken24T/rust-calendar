//! Taskbar visibility is independent of the restored size and maximisation.
use super::{windowing::WindowBackend, CalendarApp};

#[derive(Default, PartialEq, Eq)]
pub(super) enum Minimization {
    #[default]
    Visible,
    OnStartup,
    Requested,
    Minimized,
}

impl CalendarApp {
    pub(super) fn prepare_minimization(&mut self) {
        if self.context.countdown_service().app_window_minimized() {
            self.state.minimization = Minimization::OnStartup;
        }
    }

    pub(super) fn observe_minimization(&mut self, ctx: &egui::Context) {
        use Minimization::*;
        let state = &mut self.state.minimization;
        if *state == OnStartup || self.hidden_to_tray {
            return;
        }
        let (minimized, focused) = ctx.input(|i| (i.viewport().minimized, i.viewport().focused));
        if self.window_backend == WindowBackend::Wayland {
            // winit cannot read minimisation on Wayland. Remember our own
            // requests until focus returns. Focusing a card alone must never
            // cause the next session to start minimised.
            match (&*state, focused) {
                (Requested, Some(false)) => *state = Minimized,
                (Minimized, Some(true)) => *state = Visible,
                _ => {}
            }
        } else if let Some(minimized) = minimized {
            *state = if minimized { Minimized } else { Visible };
        }
    }

    pub(super) fn minimize_calendar(&mut self, ctx: &egui::Context) {
        self.state.minimization = Minimization::Requested;
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }

    /// Queue this once, after the normal bounds, maximisation request and
    /// independent countdown viewports have been prepared for the first frame.
    pub(super) fn restore_minimization(&mut self, ctx: &egui::Context) {
        if self.state.minimization == Minimization::OnStartup {
            self.minimize_calendar(ctx);
        }
    }

    pub(super) fn save_minimization(&mut self) {
        let minimized = self.state.minimization != Minimization::Visible;
        #[cfg(target_os = "linux")]
        let minimized = self
            .cinnamon
            .as_ref()
            .and_then(|placement| placement.save(self.context.countdown_service_mut()))
            .unwrap_or(minimized);
        self.context
            .countdown_service_mut()
            .set_app_window_minimized(minimized);
    }
}
