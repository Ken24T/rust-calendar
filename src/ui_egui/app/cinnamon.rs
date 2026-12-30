//! Native Wayland omits global coordinates. Cinnamon can supply them at
//! layout changes and shutdown, without polling the compositor while idle.
mod desktop;
mod layout;
#[cfg(test)]
mod tests;

use super::{windowing::WindowBackend, CountdownUiState};
use crate::services::countdown::CountdownService;
use desktop::Desktop;
use layout::Key;
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct Binding {
    sequence: u32,
    temporary: Option<[i32; 2]>,
}

#[derive(Default)]
pub(super) struct Placement {
    active: Vec<Key>,
    scratch: Vec<Key>,
    card_scale: u16,
    bound: HashMap<Key, Binding>,
    next: Option<Instant>,
    layout_frame: u64,
    attempts: u8,
    waiting_for_normal: bool,
}

impl Placement {
    pub fn new(backend: WindowBackend) -> Option<Self> {
        if backend != WindowBackend::Wayland {
            return None;
        }
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok()?;
        std::env::var_os("DBUS_SESSION_BUS_ADDRESS")?;
        desktop
            .split(':')
            .any(|name| matches!(name, "X-Cinnamon" | "Cinnamon"))
            .then(Self::default)
    }

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        service: &mut CountdownService,
        ui: Option<&CountdownUiState>,
        card_scale: u16,
    ) {
        let mut visible = std::mem::take(&mut self.scratch);
        layout::visible(&mut visible, service, ui);
        let restore_root = self.waiting_for_normal && !service.app_window_maximized();
        if visible != self.active || restore_root {
            // A switch of display mode can retire several live windows in
            // the same frame. Capture their locations before egui drops them.
            if self.bound.keys().any(|key| !visible.contains(key)) {
                if let Some(desktop) = desktop::read() {
                    self.capture(service, &desktop, |key| !visible.contains(key));
                }
                self.bound.retain(|key, _| visible.contains(key));
            }
            std::mem::swap(&mut self.active, &mut visible);
            self.waiting_for_normal = false;
            self.attempts = 0;
            // A busy compositor can take longer than the timer to map
            // a viewport. Also wait for the client's initial size correction
            // on frame three before applying a global position.
            self.layout_frame = ctx.frame_nr() + 4;
            self.next = Some(Instant::now() + Duration::from_millis(130));
        }
        self.scratch = visible;
        self.card_scale = card_scale;
        let Some(next) = self.next else { return };
        if ctx.frame_nr() < self.layout_frame {
            ctx.request_repaint();
            return;
        }
        if let Some(delay) = next.checked_duration_since(Instant::now()) {
            ctx.request_repaint_after(delay);
            return;
        }
        self.next = None;
        if let Some(desktop) = desktop::read() {
            let moves = self.bind(service, &desktop);
            if !desktop::move_windows(&moves) {
                // Do not replace saved positions with the compositor's
                // defaults if it declined or timed out during placement.
                self.bound
                    .retain(|_, b| !moves.iter().any(|m| m.0 == b.sequence));
            }
        }
        self.attempts += 1;
        if self.bound.len() + usize::from(self.waiting_for_normal) < self.active.len()
            && self.attempts < 4
        {
            let delay = Duration::from_millis(90);
            self.next = Some(Instant::now() + delay);
            ctx.request_repaint_after(delay);
        }
    }

    fn bind(&mut self, service: &CountdownService, desktop: &Desktop) -> Vec<(u32, i32, i32)> {
        let mut pending: HashMap<&str, Vec<Key>> = HashMap::new();
        for &key in &self.active {
            if !self.bound.contains_key(&key) {
                if let Some((title, _)) = key.info(service) {
                    pending.entry(title).or_default().push(key);
                }
            }
        }
        let mut moves = Vec::new();
        for (title, keys) in pending {
            // Use creation order only within equal titles. Never guess if
            // a viewport is missing or an extra dialog has the same title.
            let windows: Vec<_> = desktop
                .windows
                .iter()
                .filter(|w| w.title == title && !self.bound.values().any(|b| b.sequence == w.seq))
                .collect();
            if windows.len() != keys.len() {
                continue;
            }
            for (key, w) in keys.into_iter().zip(windows) {
                // Maximising at startup is asynchronous. The first snapshot
                // can still be the undecorated normal window.
                if key == Key::Calendar && service.app_window_maximized() {
                    self.waiting_for_normal = true;
                    continue;
                }
                if w.fixed {
                    continue;
                }
                let Some((_, saved)) = key.info(service) else {
                    continue;
                };
                let initial = key.initial(service, saved);
                let Some((point, temporary)) = layout::target(w, initial, &desktop.areas) else {
                    continue;
                };
                if w.frame[..2] != point {
                    moves.push((w.seq, point[0], point[1]));
                }
                self.bound.insert(
                    key,
                    Binding {
                        sequence: w.seq,
                        temporary: temporary.then_some(point),
                    },
                );
            }
        }
        moves
    }

    fn capture(
        &self,
        service: &mut CountdownService,
        desktop: &Desktop,
        include: impl Fn(&Key) -> bool,
    ) {
        for (&key, binding) in &self.bound {
            if !include(&key) {
                continue;
            }
            let Some(w) = desktop
                .windows
                .iter()
                .find(|w| w.seq == binding.sequence && !w.fixed)
            else {
                continue;
            };
            let point = [w.frame[0], w.frame[1]];
            if binding.temporary != Some(point) {
                key.save(service, w, self.card_scale);
            }
        }
    }

    /// Reuse the shutdown snapshot to observe the native minimise button,
    /// which winit cannot reliably read on Wayland.
    pub fn save(&self, service: &mut CountdownService) -> Option<bool> {
        let desktop = desktop::read()?;
        self.capture(service, &desktop, |_| true);
        desktop
            .windows
            .iter()
            .find(|w| w.title == "Rust Calendar")
            .map(|w| w.minimized)
    }
}
