//! Relate the existing logical window identities to the current viewport set.
use super::super::CountdownUiState;
use super::desktop::Window;
use crate::services::countdown::{
    CountdownCardGeometry as Geometry, CountdownCardId, CountdownCategoryId, CountdownDisplayMode,
    CountdownService,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Calendar,
    Individual(CountdownCardId),
    Shared,
    Category(CountdownCategoryId),
}

pub(super) fn visible(
    keys: &mut Vec<Key>,
    service: &CountdownService,
    ui: Option<&CountdownUiState>,
) {
    keys.clear();
    keys.push(Key::Calendar);
    let Some(ui) = ui.filter(|_| !service.cards().is_empty()) else {
        return;
    };
    match service.display_mode() {
        CountdownDisplayMode::IndividualWindows => {
            // Same creation order as render_individual_windows, including
            // different cards linked to events with the same title.
            keys.extend(service.cards().iter().map(|card| Key::Individual(card.id)));
        }
        CountdownDisplayMode::Container => keys.push(Key::Shared),
        CountdownDisplayMode::CategoryContainers => {
            for category in service.categories() {
                if ui.category_rendered(category.id) {
                    keys.push(Key::Category(category.id));
                }
            }
        }
    }
}

impl Key {
    pub fn info(self, service: &CountdownService) -> Option<(&str, Option<Geometry>)> {
        match self {
            Self::Calendar => Some(("Rust Calendar", service.app_window_geometry())),
            Self::Shared => Some(("Countdown Cards", service.container_geometry())),
            Self::Category(id) => service
                .categories()
                .iter()
                .find(|c| c.id == id)
                .map(|c| (c.name.as_str(), c.container_geometry)),
            Self::Individual(id) => service
                .cards()
                .iter()
                .find(|c| c.id == id)
                .map(|c| (c.event_title.as_str(), Some(c.geometry))),
        }
    }

    pub fn initial(self, service: &CountdownService, saved: Option<Geometry>) -> Option<Geometry> {
        let mut target = saved?;
        // The service gives every new individual card the same starting
        // point. Offset subsequent defaults so each title bar is reachable.
        if let Self::Individual(id) = self {
            if (target.x, target.y) == (50.0, 50.0) {
                let preceding = service
                    .cards()
                    .iter()
                    .take_while(|card| card.id != id)
                    .filter(|c| (c.geometry.x, c.geometry.y) == (50.0, 50.0))
                    .count();
                let offset = 36.0 * preceding as f32;
                target.x += offset;
                target.y += offset;
            }
        }
        Some(target)
    }

    pub fn save(self, service: &mut CountdownService, window: &Window, card_scale: u16) {
        let Some((_, Some(mut geometry))) = self.info(service) else {
            return;
        };
        let before = geometry;
        geometry.x = window.frame[0] as f32;
        geometry.y = window.frame[1] as f32;
        // Individual resizes are debounced. A tray exit or a switch of
        // layout can precede the last sample. Use the content rectangle,
        // excluding Cinnamon's title bar, in the existing card units.
        if matches!(self, Self::Individual(_)) && card_scale > 0 {
            let [width, height] = window
                .content
                .map(|v| v as f32 * 100.0 / f32::from(card_scale));
            if (width - geometry.width).abs() > 1.0 {
                geometry.width = width;
            }
            if (height - geometry.height).abs() > 1.0 {
                geometry.height = height;
            }
        }
        if geometry == before || !geometry.is_plausible() {
            return;
        }
        match self {
            Self::Calendar => service.update_app_window_geometry(geometry),
            Self::Shared => service.update_container_geometry(geometry),
            Self::Category(id) => service.update_category_container_geometry(id, geometry),
            Self::Individual(id) => {
                service.update_geometry(id, geometry);
            }
        }
    }
}

/// Compare outer frames against the work area in the same logical units.
/// Neither calendar zoom nor countdown zoom scales a desktop coordinate.
pub(super) fn target(
    window: &Window,
    saved: Option<Geometry>,
    areas: &[[i32; 4]],
) -> Option<([i32; 2], bool)> {
    let [left, top, width, height] = window.frame;
    if width < 1 || height < 1 || window.content.iter().any(|&n| n < 1) {
        return None;
    }
    let [x, y] = saved
        .filter(Geometry::is_plausible)
        .map_or([left, top], |g| [g.x.round() as i32, g.y.round() as i32]);
    let (overlap, area) = areas
        .iter()
        .copied()
        .filter(|a| a[2] > 0 && a[3] > 0)
        .map(|area| {
            let [ax, ay, aw, ah] = area.map(i64::from);
            let [x, y, width, height] = [x, y, width, height].map(i64::from);
            let dx = ((x + width).min(ax + aw) - x.max(ax)).max(0);
            let dy = ((y + height).min(ay + ah) - y.max(ay)).max(0);
            (dx * dy, area)
        })
        .max_by_key(|(overlap, _)| *overlap)?;
    if overlap == 0 && saved.is_some() {
        // Preserve the missing monitor's coordinates unless the user moves
        // the compositor's fallback while the display is disconnected.
        let (fallback, _) = target(window, None, areas)?;
        return Some((fallback, true));
    }
    let [ax, ay, aw, ah] = area;
    Some((
        [
            x.clamp(ax, ax.saturating_add((aw - width).max(0))),
            y.clamp(ay, ay.saturating_add((ah - height).max(0))),
        ],
        false,
    ))
}
