//! Query the X server used by X11 and XWayland, never the live Wayland session.
use super::MonitorRect;
use x11rb::connection::Connection;
use x11rb::protocol::randr::{ConnectionExt, NotifyMask};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, Window};
use x11rb::rust_connection::RustConnection;

x11rb::atom_manager! {
    WorkAreaAtoms: WorkAreaCookies {
        _NET_CURRENT_DESKTOP,
        _NET_WORKAREA,
    }
}

/// Keep a separate connection for monitor queries. Do not consume winit's events.
#[derive(Default)]
pub struct X11Monitors {
    connection: Option<(RustConnection, usize)>,
    work_area: Option<WorkAreaAtoms>,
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
            self.work_area = WorkAreaAtoms::new(&connection)
                .ok()
                .and_then(|cookies| cookies.reply().ok());
            self.connection = Some((connection, screen));
        }
        let (connection, screen) = self.connection.as_ref().unwrap();
        let root = connection.setup().roots[*screen].root;
        let mut monitors = connection.randr_get_monitors(root, true)?.reply()?.monitors;
        let area = self
            .work_area
            .as_ref()
            .and_then(|atoms| atoms.read(connection, root));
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
            .map(|monitor| area.map_or(monitor, |area| usable_bounds(monitor, area)))
            .collect())
    }
}

impl WorkAreaAtoms {
    /// EWMH gives one desktop-wide rectangle per workspace. Read the current
    /// one. Bare X servers can omit either property.
    fn read(&self, connection: &RustConnection, root: Window) -> Option<MonitorRect> {
        let read = |atom, offset, count| {
            connection
                .get_property(false, root, atom, AtomEnum::CARDINAL, offset, count)
                .ok()?
                .reply()
                .ok()
        };
        let desktop = read(self._NET_CURRENT_DESKTOP, 0, 1)
            .and_then(|p| p.value32()?.next())
            .unwrap_or_default();
        let reply = read(self._NET_WORKAREA, desktop.checked_mul(4)?, 4)?;
        let mut values = reply.value32()?;
        Some(MonitorRect {
            x: values.next()? as i32 as f32,
            y: values.next()? as i32 as f32,
            width: values.next()? as f32,
            height: values.next()? as f32,
        })
    }
}

fn usable_bounds(monitor: MonitorRect, area: MonitorRect) -> MonitorRect {
    let x = monitor.x.max(area.x);
    let y = monitor.y.max(area.y);
    let width = (monitor.x + monitor.width).min(area.x + area.width) - x;
    let height = (monitor.y + monitor.height).min(area.y + area.height) - y;
    // The panel can still be publishing the old layout during hotplug.
    if width <= 0.0 || height <= 0.0 {
        return monitor;
    }
    MonitorRect {
        x,
        y,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn work_area_clips_only_outputs_under_the_panel() {
        let bounds = |x, y, width, height| MonitorRect {
            x,
            y,
            width,
            height,
        };
        let area = bounds(0., 48., 2800., 1000.);
        assert_eq!(
            usable_bounds(bounds(0., 0., 1440., 1080.), area),
            bounds(0., 48., 1440., 1000.)
        );
        let secondary = bounds(1440., 100., 1360., 900.);
        assert_eq!(usable_bounds(secondary, area), secondary);
        assert_eq!(
            usable_bounds(secondary, bounds(0., 0., 1440., 900.)),
            secondary
        );
    }
}
