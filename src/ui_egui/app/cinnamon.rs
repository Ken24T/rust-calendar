//! Native Wayland omits global coordinates. Cinnamon can supply them at
//! layout changes and shutdown, without polling the compositor while idle.
mod desktop;
mod layout;
mod monitors;
#[cfg(test)]
mod tests;

use super::{windowing::WindowBackend, CountdownUiState};
use crate::services::countdown::CountdownService;
pub(super) use desktop::callout_bounds;
use desktop::Desktop;
use layout::Key;
use std::collections::HashMap;
use std::time::{Duration, Instant};

// At login the Wayland windows can appear several seconds before Cinnamon
// answers layout queries. Keep the quick retries for normal launches, then
// back off for about half a minute. Successful layouts stop immediately.
const RETRY_MS: &[u64] = &[90, 90, 90, 250, 500, 1000, 2000, 4000, 8000, 8000, 8000];

#[derive(Clone, Copy)]
struct Binding {
    sequence: u32,
    temporary: Option<[i32; 2]>,
}

impl Binding {
    fn window(self, desktop: &Desktop) -> Option<&desktop::Window> {
        desktop
            .windows
            .iter()
            .find(|w| w.seq == self.sequence && !w.fixed)
    }
}

#[derive(Default)]
pub(super) struct Placement {
    watch: Option<monitors::MonitorWatch>,
    areas: Vec<[i32; 4]>,
    focused: Option<egui::ViewportId>,
    pub(super) root_content_limit: Option<[i32; 2]>,
    active: Vec<Key>,
    scratch: Vec<Key>,
    card_scale: u16,
    bound: HashMap<Key, Binding>,
    next: Option<Instant>,
    layout_frame: u64,
    attempts: usize,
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
            .then(|| Self {
                watch: monitors::MonitorWatch::new(),
                ..Self::default()
            })
    }

    fn schedule_mapping(&mut self, ctx: &egui::Context) {
        self.attempts = 0;
        // A busy compositor can take longer than the timer to map
        // a viewport. Also wait for the client's initial size correction
        // on frame three before applying a global position.
        self.layout_frame = ctx.frame_nr() + 4;
        self.next = Some(Instant::now() + Duration::from_millis(130));
    }

    /// A mapped window already has a stable sequence and decorations.
    /// Recheck its work area in this frame, without the startup delay.
    pub(super) fn schedule_reflow(&mut self) {
        self.attempts = 0;
        self.layout_frame = 0;
        self.next = Some(Instant::now());
    }

    fn focus_returned(&mut self, ctx: &egui::Context) -> bool {
        if self.areas.len() < 2 {
            self.focused = None;
            return false;
        }
        // Muffin returns keyboard focus after a title-bar drag. Remember
        // new positions before either monitor can disappear, including
        // moves between monitors that use identical scales.
        let focused = ctx.input(|i| {
            i.raw
                .viewports
                .iter()
                .find_map(|(&id, v)| (v.focused == Some(true)).then_some(id))
        });
        let previous = std::mem::replace(&mut self.focused, focused);
        focused.is_some() && previous != focused
    }

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        service: &mut CountdownService,
        ui: Option<&CountdownUiState>,
        card_scale: u16,
    ) {
        let notified = self
            .watch
            .as_ref()
            .is_some_and(monitors::MonitorWatch::changed);
        let refocused = self.focus_returned(ctx);
        let mut visible = std::mem::take(&mut self.scratch);
        layout::visible(&mut visible, service, ui);
        let restore_root = self.waiting_for_normal && !service.app_window_maximized();
        let layout_changed = visible != self.active || restore_root;
        if layout_changed {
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
        }
        self.scratch = visible;
        self.card_scale = card_scale;
        if layout_changed {
            self.schedule_mapping(ctx);
        } else if notified && ctx.frame_nr() >= self.layout_frame {
            self.schedule_reflow();
        } else if refocused {
            // The drag has already finished. Waiting for the initial mapping
            // delay here could miss a move made just before disconnection.
            // Never accept positions from a different monitor configuration.
            if let Some(desktop) = desktop::read().filter(|d| d.areas == self.areas) {
                self.capture(service, &desktop, |key| self.bound[key].temporary.is_none());
            }
        }
        let Some(next) = self.next else { return };
        if ctx.frame_nr() < self.layout_frame {
            ctx.request_repaint();
            return;
        }
        if let Some(delay) = next.checked_duration_since(Instant::now()) {
            ctx.request_repaint_after(delay);
            return;
        }
        let previous_limit = self.root_content_limit;
        let desktop = desktop::read();
        if self.watch.is_none() && desktop.is_some() {
            self.watch = monitors::MonitorWatch::new();
        }
        self.next = self
            .try_place(service, desktop.as_ref(), desktop::move_windows)
            .map(|delay| {
                ctx.request_repaint_after(delay);
                Instant::now() + delay
            });
        if self.root_content_limit != previous_limit {
            ctx.request_repaint();
        }
    }

    fn try_place(
        &mut self,
        service: &CountdownService,
        desktop: Option<&Desktop>,
        move_windows: impl FnOnce(&[(u32, i32, i32)]) -> Vec<u32>,
    ) -> Option<Duration> {
        if let Some(desktop) = desktop.filter(|d| !d.areas.is_empty()) {
            let moves = self.bind(service, desktop);
            if !moves.is_empty() {
                let confirmed = move_windows(&moves);
                // A successful bus call need not mean every move took effect.
                // Never save a default position over an unconfirmed window.
                self.bound.retain(|_, b| {
                    !moves.iter().any(|m| m.0 == b.sequence) || confirmed.contains(&b.sequence)
                });
            }
            if self.bound.len() + usize::from(self.waiting_for_normal) >= self.active.len() {
                return None;
            }
        }
        let delay = *RETRY_MS.get(self.attempts)?;
        self.attempts += 1;
        Some(Duration::from_millis(delay))
    }

    fn bind(&mut self, service: &CountdownService, desktop: &Desktop) -> Vec<(u32, i32, i32)> {
        let mut moves = self.reflow(service, desktop);
        let mut pending: HashMap<&str, Vec<Key>> = HashMap::new();
        for &key in &self.active {
            if !self.bound.contains_key(&key) {
                if let Some((title, _)) = key.info(service) {
                    pending.entry(title).or_default().push(key);
                }
            }
        }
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
                let Some(target) = layout::target(w, initial, &desktop.areas, key == Key::Calendar)
                else {
                    continue;
                };
                if key == Key::Calendar {
                    self.root_content_limit = Some(target.content_limit);
                }
                let point = target.point;
                if w.frame[..2] != point {
                    moves.push((w.seq, point[0], point[1]));
                }
                self.bound.insert(
                    key,
                    Binding {
                        sequence: w.seq,
                        temporary: target.temporary.then_some(point),
                    },
                );
            }
        }
        moves
    }

    /// Keep the same sequence bindings when monitors change. A window
    /// already on a connected screen must not jump back to an old save.
    fn reflow(&mut self, service: &CountdownService, desktop: &Desktop) -> Vec<(u32, i32, i32)> {
        let changed = self.areas != desktop.areas;
        self.areas.clone_from(&desktop.areas);
        let mut moves = Vec::new();
        for (&key, binding) in &mut self.bound {
            let calendar = key == Key::Calendar;
            if !changed && !calendar {
                continue;
            }
            let Some(w) = binding.window(desktop) else {
                continue;
            };
            let saved = key.info(service).and_then(|(_, geometry)| geometry);
            let recovery = saved
                .filter(|_| changed)
                .and_then(|g| layout::target(w, Some(g), &desktop.areas, calendar))
                .filter(|t| t.temporary || binding.temporary.is_some());
            let target = if let Some(recovery) = recovery {
                binding.temporary = recovery.temporary.then_some(recovery.point);
                recovery
            } else if calendar {
                // Recalculate the available content size on the actual
                // monitor, even when the user moved the calendar by hand.
                let Some(current) = layout::target(w, None, &desktop.areas, true) else {
                    continue;
                };
                current
            } else {
                continue;
            };
            if calendar {
                self.root_content_limit = Some(target.content_limit);
            }
            if changed && w.frame[..2] != target.point {
                moves.push((w.seq, target.point[0], target.point[1]));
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
            let Some(w) = binding.window(desktop) else {
                continue;
            };
            let point = [w.frame[0], w.frame[1]];
            if binding.temporary == Some(point) {
                continue;
            }
            // Exit or a layout switch can race the desktop notification.
            if self.areas != desktop.areas {
                let saved = key.info(service).and_then(|(_, geometry)| geometry);
                if binding.temporary.is_some()
                    || layout::target(w, saved, &desktop.areas, key == Key::Calendar)
                        .is_none_or(|t| t.temporary)
                {
                    continue;
                }
            }
            key.save(service, w, self.card_scale);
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
