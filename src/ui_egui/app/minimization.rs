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
        let minimized = if self.window_backend == WindowBackend::Wayland {
            cinnamon_minimized().unwrap_or(minimized)
        } else {
            minimized
        };
        self.context
            .countdown_service_mut()
            .set_app_window_minimized(minimized);
    }
}

/// Cinnamon knows about the native title-bar minus button too. Ask only at
/// shutdown, while the window still exists. The only substitution in the
/// read-only query is our numeric process ID. Never interpolate user data.
#[cfg(target_os = "linux")]
fn cinnamon_minimized() -> Option<bool> {
    use gtk::{gio, glib::variant::ToVariant};
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok()?;
    if !desktop
        .split(':')
        .any(|name| matches!(name, "X-Cinnamon" | "Cinnamon"))
    {
        return None;
    }
    std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let query = format!(
        "global.get_window_actors().map(a=>a.get_meta_window()).filter(\
         w=>w.get_pid()==={} && w.get_title()==='Rust Calendar').sort(\
         (a,b)=>a.get_stable_sequence()-b.get_stable_sequence())[0]?.minimized",
        std::process::id()
    );
    let (ok, result) = bus
        .call_sync(
            Some("org.Cinnamon"),
            "/org/Cinnamon",
            "org.Cinnamon",
            "Eval",
            Some(&(query,).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            150,
            gio::Cancellable::NONE,
        )
        .ok()?
        .get::<(bool, String)>()?;
    ok.then(|| result.parse().ok()).flatten()
}
