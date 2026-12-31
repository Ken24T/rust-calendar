use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use super::models::{
    ContainerSortMode, CountdownCardGeometry, CountdownCardId, CountdownCardState,
    CountdownCategoryId, CountdownDisplayMode,
};
use super::service::CountdownService;

/// Each layout has its own set of windows. Moving a card between categories
/// does not transfer the frame preference from one window to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CountdownWindow {
    Individual(CountdownCardId),
    Shared,
    Category(CountdownCategoryId),
}

impl CountdownService {
    pub fn queue_geometry_update(
        &mut self,
        id: CountdownCardId,
        geometry: CountdownCardGeometry,
    ) -> bool {
        if let Some(entry) = self
            .pending_geometry
            .iter_mut()
            .find(|(pending_id, _)| *pending_id == id)
        {
            if entry.1 == geometry {
                return false;
            }
            entry.1 = geometry;
            self.last_geometry_update = Some(Instant::now());
            return true;
        }

        self.pending_geometry.push((id, geometry));
        self.last_geometry_update = Some(Instant::now());
        true
    }

    pub fn flush_geometry_updates(&mut self) {
        // Only flush if enough time has passed since last update (debounce)
        const DEBOUNCE_MS: u64 = 180;
        if self.pending_geometry.is_empty() {
            return;
        }
        if let Some(last) = self.last_geometry_update {
            if last.elapsed() < Duration::from_millis(DEBOUNCE_MS) {
                return;
            }
        }
        let updates = std::mem::take(&mut self.pending_geometry);
        for (id, geometry) in updates {
            self.update_geometry(id, geometry);
        }
        self.last_geometry_update = None;
    }

    pub fn update_geometry(
        &mut self,
        id: CountdownCardId,
        geometry: CountdownCardGeometry,
    ) -> bool {
        if let Some(card) = self.cards.iter_mut().find(|card| card.id == id) {
            // An explicit final measurement supersedes a queued resize.
            self.pending_geometry.retain(|(pending, _)| *pending != id);
            card.geometry = geometry;
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn app_window_geometry(&self) -> Option<CountdownCardGeometry> {
        self.app_window_geometry
    }

    pub fn app_window_maximized(&self) -> bool {
        self.app_window_maximized
    }

    pub fn set_app_window_maximized(&mut self, maximized: bool) {
        if self.app_window_maximized != maximized {
            self.app_window_maximized = maximized;
            self.dirty = true;
        }
    }

    pub fn app_window_minimized(&self) -> bool {
        self.app_window_minimized
    }

    pub fn set_app_window_minimized(&mut self, minimized: bool) {
        if self.app_window_minimized != minimized {
            self.app_window_minimized = minimized;
            self.dirty = true;
        }
    }

    pub fn update_app_window_geometry(&mut self, geometry: CountdownCardGeometry) {
        if self.app_window_geometry != Some(geometry) {
            self.app_window_geometry = Some(geometry);
            self.dirty = true;
        }
    }

    // Display mode and container methods
    pub fn display_mode(&self) -> CountdownDisplayMode {
        self.display_mode
    }

    pub fn set_display_mode(&mut self, mode: CountdownDisplayMode) {
        if self.display_mode != mode {
            self.display_mode = mode;
            self.dirty = true;
        }
    }

    pub fn category_toolbars_visible(&self) -> bool {
        !self.category_toolbars_hidden
    }

    pub fn set_category_toolbars_visible(&mut self, visible: bool) {
        if self.category_toolbars_visible() != visible {
            self.category_toolbars_hidden = !visible;
            self.dirty = true;
        }
    }

    pub fn container_cards_only(&self) -> bool {
        self.container_cards_only
    }

    pub fn set_cards_only(&mut self, window: CountdownWindow, enabled: bool) {
        let preference = match window {
            CountdownWindow::Individual(id) => self
                .cards
                .iter_mut()
                .find(|c| c.id == id)
                .map(|card| &mut card.cards_only),
            CountdownWindow::Shared => Some(&mut self.container_cards_only),
            CountdownWindow::Category(id) => self.category_mut(id).map(|cat| &mut cat.cards_only),
        };
        if let Some(preference) = preference.filter(|value| **value != enabled) {
            *preference = enabled;
            self.dirty = true;
        }
    }

    pub fn container_geometry(&self) -> Option<CountdownCardGeometry> {
        self.container_geometry
    }

    pub fn update_container_geometry(&mut self, geometry: CountdownCardGeometry) {
        if self.container_geometry != Some(geometry) {
            log::debug!(
                "Container geometry updated: {:?} -> {:?}",
                self.container_geometry,
                geometry
            );
            self.container_geometry = Some(geometry);
            self.dirty = true;
        }
    }

    /// Reset all card and container positions to their original defaults.
    pub fn reset_all_positions(&mut self) {
        self.reset_positions_at((0.0, 0.0));
    }

    pub(crate) fn reset_positions_at(&mut self, origin: (f32, f32)) {
        // Wrap the cascade so a large collection stays within reach.
        let geometry = |index: usize, width, height| {
            let offset = 100.0 + (index % 12) as f32 * 20.0;
            CountdownCardGeometry {
                x: origin.0 + offset,
                y: origin.1 + offset,
                width,
                height,
            }
        };
        self.container_geometry = Some(geometry(0, 300.0, 200.0));
        for (index, category) in self.categories.iter_mut().enumerate() {
            category.container_geometry = Some(geometry(index, 300.0, 200.0));
        }
        for (index, card) in self.cards.iter_mut().enumerate() {
            card.geometry = geometry(index, 120.0, 110.0);
        }
        self.pending_geometry.clear();
        self.last_geometry_update = None;
        self.dirty = true;
    }

    pub fn card_order(&self) -> &[CountdownCardId] {
        &self.card_order
    }

    /// Older snapshots can omit new cards or refer to ones since deleted.
    /// Use each live card once, with unlisted cards in their original order.
    pub(crate) fn ordered_cards(&self) -> Vec<&CountdownCardState> {
        let mut remaining: HashMap<_, _> = self.cards.iter().map(|c| (c.id, c)).collect();
        let mut order: Vec<_> = self
            .card_order
            .iter()
            .filter_map(|id| remaining.remove(id))
            .collect();
        order.extend(self.cards.iter().filter(|c| remaining.contains_key(&c.id)));
        order
    }

    /// A category viewport sees a subset of the shared order. Replace only
    /// its slots and reject stale or duplicate IDs instead of losing cards.
    pub(crate) fn reorder_category_cards(
        &mut self,
        category: CountdownCategoryId,
        ids: Vec<CountdownCardId>,
    ) {
        let cards = self.ordered_cards();
        let mut expected: HashSet<_> = cards
            .iter()
            .filter(|card| card.category_id == category)
            .map(|card| card.id)
            .collect();
        if expected.len() != ids.len() || !ids.iter().all(|id| expected.remove(id)) {
            return;
        }
        let mut ids = ids.into_iter();
        let order = cards
            .into_iter()
            .map(|card| {
                if card.category_id == category {
                    ids.next().unwrap_or(card.id)
                } else {
                    card.id
                }
            })
            .collect();
        self.reorder_cards(order);
    }

    pub fn reorder_cards(&mut self, new_order: Vec<CountdownCardId>) {
        if self.card_order != new_order {
            self.card_order = new_order;
            self.dirty = true;
        }
    }

    /// Keep manual categories in place when adding a card or updating a linked event.
    pub fn sort_cards_by_date(&mut self) {
        let manual: HashSet<_> = self
            .categories
            .iter()
            .filter(|c| c.sort_mode == ContainerSortMode::Manual)
            .map(|c| c.id)
            .collect();
        let mut cards = self.ordered_cards();
        let by_date = |card: &CountdownCardState| !manual.contains(&card.category_id);
        let mut sorted: Vec<_> = cards.iter().copied().filter(|card| by_date(card)).collect();
        sorted.sort_by_key(|card| card.start_at);
        for (slot, card) in cards.iter_mut().filter(|card| by_date(card)).zip(sorted) {
            *slot = card;
        }
        self.reorder_cards(cards.into_iter().map(|card| card.id).collect());
    }

    /// Sanitize all card and container geometries to ensure they're visible on available monitors.
    /// Explicitly rewrites the layout. For temporary disconnections the UI
    /// instead places windows without changing the persisted layout.
    ///
    /// The monitors parameter is a list of (x, y, width, height) tuples representing
    /// available monitor bounds. An unknown layout leaves stored positions alone.
    pub fn sanitize_all_geometries(&mut self, monitors: &[(f32, f32, f32, f32)]) {
        let Some(&(x, y, _, _)) = monitors.first() else {
            return;
        };
        let default_offset = 50.0;
        let mut any_changed = false;

        // Sanitize individual card geometries
        for (card_index, card) in self.cards.iter_mut().enumerate() {
            // Stagger default positions for multiple cards
            let default_x = x + 100.0 + ((card_index % 12) as f32 * default_offset);
            let default_y = y + 100.0 + ((card_index % 12) as f32 * default_offset);
            let default_pos = (default_x, default_y);

            let sanitized = card.geometry.sanitize_for_monitors(monitors, default_pos);
            if sanitized != card.geometry {
                log::info!(
                    "Sanitized geometry for card {:?} '{}' from {:?} to {:?}",
                    card.id,
                    card.effective_title(),
                    card.geometry,
                    sanitized
                );
                card.geometry = sanitized;
                any_changed = true;
            }
        }

        // Sanitize container geometry
        if let Some(container_geom) = self.container_geometry {
            let sanitized = container_geom.sanitize_for_monitors(monitors, (x + 100.0, y + 100.0));
            if sanitized != container_geom {
                log::info!(
                    "Sanitized container geometry from {:?} to {:?}",
                    container_geom,
                    sanitized
                );
                self.container_geometry = Some(sanitized);
                any_changed = true;
            }
        }

        // Sanitize app window geometry
        if let Some(app_geom) = self.app_window_geometry {
            let sanitized = app_geom.sanitize_for_monitors(monitors, (x + 100.0, y + 100.0));
            if sanitized != app_geom {
                log::info!(
                    "Sanitized app window geometry from {:?} to {:?}",
                    app_geom,
                    sanitized
                );
                self.app_window_geometry = Some(sanitized);
                any_changed = true;
            }
        }

        if any_changed {
            self.dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(
        service: &mut CountdownService,
        category: CountdownCategoryId,
        days: i64,
    ) -> CountdownCardId {
        let start = chrono::Local::now() + chrono::Duration::days(days);
        service.create_card_in_category(
            None, "Test", start, None, None, None, None, 120., 110., category,
        )
    }

    #[test]
    fn manual_reordering_keeps_other_categories_and_survives_automatic_sorts() {
        let mut service = CountdownService::new();
        let group = service.add_category(Default::default()).id;
        let other = service.add_category(Default::default()).id;
        service.set_category_sort_mode(group, ContainerSortMode::Manual);
        let a = add(&mut service, group, 1);
        let b = add(&mut service, other, 2);
        let c = add(&mut service, group, 3);
        let d = add(&mut service, other, 4);
        service.mark_clean();
        for stale in [vec![a, a], vec![a, b], vec![a]] {
            service.reorder_category_cards(group, stale);
            assert!(!service.is_dirty());
        }
        service.reorder_category_cards(group, vec![c, a]);
        assert!(service.is_dirty());
        assert_eq!(service.card_order(), &[c, b, a, d]);
        let earlier = add(&mut service, other, 1);
        assert_eq!(service.card_order(), &[c, earlier, a, b, d]);
        let extra = add(&mut service, group, 1);
        assert_eq!(service.card_order(), &[c, earlier, a, b, d, extra]);
        service.remove_card(b);
        assert_eq!(service.card_order(), &[c, earlier, a, d, extra]);
    }

    #[test]
    fn incomplete_and_duplicate_saved_ids_are_normalized_without_writing_during_paint() {
        let mut service = CountdownService::new();
        let group = service.add_category(Default::default()).id;
        let a = add(&mut service, group, 1);
        let b = add(&mut service, group, 2);
        let c = add(&mut service, group, 3);
        service.reorder_cards(vec![c, CountdownCardId(999), c]);
        service.mark_clean();
        let live: Vec<_> = service.ordered_cards().iter().map(|card| card.id).collect();
        assert_eq!(live, [c, a, b]);
        assert!(!service.is_dirty());
    }

    #[test]
    fn reset_includes_categories_and_discards_old_pending_positions() {
        let mut service = CountdownService::new();
        service.add_category(Default::default());
        let id = service.create_card(
            None,
            "Countdown",
            chrono::Local::now(),
            None,
            None,
            None,
            None,
            120.0,
            110.0,
        );
        let previous = CountdownCardGeometry {
            x: 2550.0,
            y: 20.0,
            width: 160.0,
            height: 150.0,
        };
        service.queue_geometry_update(id, previous);
        service.update_app_window_geometry(previous);
        service.mark_clean();
        service.reset_positions_at((-1920.0, 80.0));
        assert!(service.is_dirty());
        assert!(service.pending_geometry.is_empty());
        assert_eq!(service.app_window_geometry(), Some(previous));
        assert_eq!(service.cards()[0].geometry.x, -1820.0);
        assert_eq!(service.container_geometry().unwrap().y, 180.0);
        for category in service.categories() {
            let layout = category.container_geometry.unwrap();
            assert!(layout.x < 0.0 && layout.y >= 180.0);
        }
    }

    #[test]
    fn unknown_layout_does_not_rewrite_the_calendar_position() {
        let mut service = CountdownService::new();
        let saved = CountdownCardGeometry {
            x: 2500.0,
            y: 120.0,
            width: 880.0,
            height: 640.0,
        };
        service.update_app_window_geometry(saved);
        service.mark_clean();
        service.sanitize_all_geometries(&[]);
        assert_eq!(service.app_window_geometry(), Some(saved));
        assert!(!service.is_dirty());
    }

    #[test]
    fn test_display_mode_defaults_to_individual_windows() {
        let service = CountdownService::new();
        assert_eq!(
            service.display_mode(),
            CountdownDisplayMode::IndividualWindows
        );
    }

    #[test]
    fn test_set_display_mode_updates_and_marks_dirty() {
        let mut service = CountdownService::new();
        service.mark_clean();
        assert!(!service.is_dirty());

        service.set_display_mode(CountdownDisplayMode::Container);
        assert_eq!(service.display_mode(), CountdownDisplayMode::Container);
        assert!(service.is_dirty());
    }

    #[test]
    fn test_set_same_display_mode_does_not_mark_dirty() {
        let mut service = CountdownService::new();
        service.mark_clean();
        assert!(!service.is_dirty());

        service.set_display_mode(CountdownDisplayMode::IndividualWindows);
        assert!(!service.is_dirty());
    }

    #[test]
    fn test_container_geometry_defaults_to_none() {
        let service = CountdownService::new();
        assert_eq!(service.container_geometry(), None);
    }

    #[test]
    fn test_update_container_geometry() {
        let mut service = CountdownService::new();
        let geom = CountdownCardGeometry {
            x: 100.0,
            y: 200.0,
            width: 800.0,
            height: 600.0,
        };

        service.mark_clean();
        service.update_container_geometry(geom);

        assert_eq!(service.container_geometry(), Some(geom));
        assert!(service.is_dirty());
    }

    #[test]
    fn test_card_order_defaults_to_empty() {
        let service = CountdownService::new();
        assert!(service.card_order().is_empty());
    }

    #[test]
    fn test_reorder_cards() {
        let mut service = CountdownService::new();
        let new_order = vec![CountdownCardId(3), CountdownCardId(1), CountdownCardId(2)];

        service.mark_clean();
        service.reorder_cards(new_order.clone());

        assert_eq!(service.card_order(), &new_order);
        assert!(service.is_dirty());
    }

    #[test]
    fn test_reorder_same_order_does_not_mark_dirty() {
        let mut service = CountdownService::new();
        let order = vec![CountdownCardId(1)];

        service.reorder_cards(order.clone());
        service.mark_clean();

        service.reorder_cards(order);
        assert!(!service.is_dirty());
    }
}
