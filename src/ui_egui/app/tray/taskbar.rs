//! X11 and XWayland track each countdown separately from the calendar.
//! egui's taskbar flag only affects Windows. Keep cards mapped and ask the
//! window manager to skip just their taskbar entries during a tray hide.
use super::CalendarTray;
use anyhow::Result;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::OnceCell;
use std::collections::HashSet;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt, EventMask, ExposeEvent,
    GetPropertyReply, Window, EXPOSE_EVENT,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

x11rb::atom_manager! {
    Atoms: Cookies {
        _NET_CLIENT_LIST,
        _NET_WM_PID,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NORMAL,
        _NET_WM_STATE,
        _NET_WM_STATE_HIDDEN,
        _NET_WM_STATE_SKIP_TASKBAR,
    }
}

#[derive(Default)]
pub(super) struct CountdownTaskbar {
    sender: OnceCell<Option<Sender<bool>>>,
    hidden: bool,
}

impl CalendarTray {
    pub(in crate::ui_egui::app) fn sync_taskbar(&mut self, frame: &eframe::Frame, hidden: bool) {
        let taskbar = &mut self.taskbar;
        let sender = taskbar.sender.get_or_init(|| start(frame));
        if taskbar.hidden != hidden {
            taskbar.hidden = hidden;
            if let Some(sender) = sender {
                let _ = sender.send(hidden);
            }
        }
    }
}

fn start(frame: &impl HasWindowHandle) -> Option<Sender<bool>> {
    let calendar = match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Xlib(handle) => handle.window.try_into().ok()?,
        RawWindowHandle::Xcb(handle) => handle.window.get(),
        _ => return None,
    };
    // Own a separate X connection. Never consume winit events, block a close
    // on other clients, or process GTK callbacks outside the UI thread.
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("calendar-taskbar".into())
        .spawn(move || {
            if let Err(error) = Session::new(calendar).and_then(|s| s.run(receiver)) {
                log::warn!("Calendar taskbar integration stopped: {error}");
            }
        })
        .map_err(|error| log::warn!("Unable to start calendar taskbar integration: {error}"))
        .ok()?;
    Some(sender)
}

struct Session {
    connection: RustConnection,
    atoms: Atoms,
    root: Window,
    calendar: Window,
    changed: HashSet<Window>,
}

impl Session {
    fn new(calendar: Window) -> Result<Self> {
        let (connection, screen) = x11rb::connect(None)?;
        let root = connection.setup().roots[screen].root;
        let atoms = Atoms::new(&connection)?.reply()?;
        let session = Self {
            connection,
            atoms,
            root,
            calendar,
            changed: HashSet::new(),
        };
        session.watch_properties(calendar, true)?;
        Ok(session)
    }

    fn watch_properties(&self, window: Window, enabled: bool) -> Result<()> {
        let mask = if enabled {
            EventMask::PROPERTY_CHANGE
        } else {
            EventMask::NO_EVENT
        };
        let options = ChangeWindowAttributesAux::new().event_mask(mask);
        self.connection
            .change_window_attributes(window, &options)?
            .check()?;
        Ok(())
    }

    fn run(mut self, receiver: Receiver<bool>) -> Result<()> {
        let mut hidden = false;
        let mut minimized = self.has_state(self.calendar, self.atoms._NET_WM_STATE_HIDDEN)?;
        loop {
            let mut refresh = false;
            match receiver.recv_timeout(Duration::from_millis(200)) {
                Ok(hide) => {
                    hidden = hide;
                    self.watch_properties(self.root, hide)?;
                    if hide {
                        refresh = true;
                    } else {
                        self.restore();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => {}
            }
            // Regrouping or adding cards can map windows while hidden.
            while let Some(event) = self.connection.poll_for_event()? {
                if let Event::PropertyNotify(event) = event {
                    if event.window == self.root && event.atom == self.atoms._NET_CLIENT_LIST {
                        refresh = true;
                    } else if event.window == self.calendar
                        && event.atom == self.atoms._NET_WM_STATE
                    {
                        minimized =
                            self.has_state(self.calendar, self.atoms._NET_WM_STATE_HIDDEN)?;
                    }
                }
            }
            if hidden && refresh {
                self.refresh()?;
            } else if !hidden && minimized {
                self.wake_minimized_calendar()?;
            }
        }
    }

    // eframe discards scheduled repaints for a minimised X11 window. A
    // native expose keeps the GTK menu, card clocks and sync active without
    // changing focus, mapping the calendar or overriding normal minimisation.
    fn wake_minimized_calendar(&self) -> Result<()> {
        let event = ExposeEvent {
            response_type: EXPOSE_EVENT,
            window: self.calendar,
            width: 1,
            height: 1,
            ..Default::default()
        };
        self.connection
            .send_event(false, self.calendar, EventMask::EXPOSURE, event)?;
        self.connection.flush()?;
        Ok(())
    }

    fn property(&self, id: Window, name: u32, kind: AtomEnum) -> Result<GetPropertyReply> {
        Ok(self
            .connection
            .get_property(false, id, name, kind, 0, u32::MAX)?
            .reply()?)
    }

    fn has_state(&self, id: Window, atom: u32) -> Result<bool> {
        let state = self.property(id, self.atoms._NET_WM_STATE, AtomEnum::ATOM)?;
        Ok(state
            .value32()
            .is_some_and(|mut values| values.any(|v| v == atom)))
    }

    fn refresh(&mut self) -> Result<()> {
        let clients = self.property(self.root, self.atoms._NET_CLIENT_LIST, AtomEnum::WINDOW)?;
        let Some(windows) = clients.value32() else {
            return Ok(());
        };
        let windows: HashSet<_> = windows.collect();
        self.changed.retain(|id| windows.contains(id));
        // Batch ownership checks into one round trip, even on busy desktops.
        let mut pending = Vec::new();
        for &id in windows
            .difference(&self.changed)
            .filter(|&&id| id != self.calendar)
        {
            let pid = self.connection.get_property(
                false,
                id,
                self.atoms._NET_WM_PID,
                AtomEnum::CARDINAL,
                0,
                1,
            )?;
            pending.push((id, pid));
        }
        for (id, pid) in pending {
            // Other clients may have closed between the list and the reply.
            let Ok(pid) = pid.reply() else { continue };
            if pid.value32().and_then(|mut values| values.next()) == Some(std::process::id()) {
                match self.hide_card(id) {
                    Ok(true) => {
                        self.changed.insert(id);
                    }
                    Ok(false) => {}
                    Err(error) => log::debug!("Unable to update countdown window {id}: {error}"),
                }
            }
        }
        Ok(())
    }

    fn hide_card(&self, id: Window) -> Result<bool> {
        let atoms = &self.atoms;
        // The other calendar viewports are settings dialogs and tooltips.
        // Never use a card's title for identity or override a pre-existing hint.
        let class = self.property(id, AtomEnum::WM_CLASS.into(), AtomEnum::STRING)?;
        if class.value.split(|&byte| byte == 0).nth(1) != Some(env!("CARGO_PKG_NAME").as_bytes()) {
            return Ok(false);
        }
        let kind = self.property(id, atoms._NET_WM_WINDOW_TYPE, AtomEnum::ATOM)?;
        if kind.value32().and_then(|mut values| values.next())
            != Some(atoms._NET_WM_WINDOW_TYPE_NORMAL)
        {
            return Ok(false);
        }
        if self.has_state(id, atoms._NET_WM_STATE_SKIP_TASKBAR)? {
            return Ok(false);
        }
        self.skip_taskbar(id, true)?;
        Ok(true)
    }

    fn skip_taskbar(&self, id: Window, skip: bool) -> Result<()> {
        let event = ClientMessageEvent::new(
            32,
            id,
            self.atoms._NET_WM_STATE,
            [
                u32::from(skip),
                self.atoms._NET_WM_STATE_SKIP_TASKBAR,
                0,
                1,
                0,
            ],
        );
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )?
            .check()?;
        Ok(())
    }

    fn restore(&mut self) {
        for id in std::mem::take(&mut self.changed) {
            // A card may have been deleted and its XID reused by another client.
            let pid = self
                .property(id, self.atoms._NET_WM_PID, AtomEnum::CARDINAL)
                .ok();
            if pid.and_then(|p| p.value32()?.next()) == Some(std::process::id()) {
                if let Err(error) = self.skip_taskbar(id, false) {
                    log::warn!("Unable to restore countdown taskbar entry: {error}");
                }
            }
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.restore();
    }
}
