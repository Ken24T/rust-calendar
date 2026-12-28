//! Query the X server used by X11 and XWayland, never the live Wayland session.
use super::MonitorRect;
use x11rb::connection::Connection;
use x11rb::protocol::randr::{ConnectionExt, NotifyMask};
use x11rb::rust_connection::RustConnection;

/// Keep a separate connection for monitor queries. Do not consume winit's events.
#[derive(Default)]
pub struct X11Monitors {
    connection: Option<(RustConnection, usize)>,
}

impl X11Monitors {
    /// Drain only our own RandR events before the UI samples window positions.
    /// This also covers desktops which automatically move windows on unplug.
    pub fn changed(&self) -> bool {
        let Some((connection, _)) = &self.connection else {
            return false;
        };
        let mut changed = false;
        while let Ok(Some(_)) = connection.poll_for_event() {
            changed = true;
        }
        changed
    }

    pub fn read(&mut self) -> Vec<MonitorRect> {
        match self.query() {
            Ok(monitors) => monitors,
            Err(error) => {
                log::debug!("X11 monitor layout unavailable: {error}");
                self.connection = None;
                Vec::new()
            }
        }
    }

    fn query(&mut self) -> anyhow::Result<Vec<MonitorRect>> {
        if self.connection.is_none() {
            let (connection, screen) = x11rb::connect(None)?;
            let root = connection.setup().roots[screen].root;
            let mask = NotifyMask::SCREEN_CHANGE
                | NotifyMask::OUTPUT_CHANGE
                | NotifyMask::CRTC_CHANGE
                | NotifyMask::RESOURCE_CHANGE;
            // The timed refresh also works on servers without these notifications.
            if let Err(error) = connection.randr_select_input(root, mask)?.check() {
                log::debug!("RandR notifications unavailable: {error}");
            }
            self.connection = Some((connection, screen));
        }
        let (connection, screen) = self.connection.as_ref().unwrap();
        let root = connection.setup().roots[*screen].root;
        let mut monitors = connection.randr_get_monitors(root, true)?.reply()?.monitors;
        // A primary output can have a non-zero origin. Keep it first.
        monitors.sort_by_key(|m| (!m.primary, m.x, m.y));
        Ok(monitors
            .into_iter()
            .filter(|m| m.width > 0 && m.height > 0)
            .map(|m| MonitorRect {
                x: m.x.into(),
                y: m.y.into(),
                width: m.width.into(),
                height: m.height.into(),
            })
            .collect())
    }
}
