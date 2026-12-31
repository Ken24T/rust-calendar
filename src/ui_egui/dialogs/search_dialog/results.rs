//! A single open search. The query text survives closing the dialog.
use super::SearchDialogState;
use crate::services::{
    calendar_sync::mapping::EventSyncMapService, database::Database, event::EventService,
};
use egui::{Ui, Vec2};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct SearchCache {
    query: String,
    stamp: Option<crate::services::database::ChangeStamp>,
    pub(super) read_only: HashSet<i64>,
    pub(super) names: HashMap<i64, String>,
    pub(super) rows: RowSizes,
}

impl SearchDialogState {
    pub(crate) fn release_results(&mut self) {
        self.results = Vec::new();
        self.cache = SearchCache::default();
    }

    pub(super) fn refresh(&mut self, database: &Database) -> anyhow::Result<()> {
        if self.query.trim().is_empty() {
            self.release_results();
            self.selected_event = None;
            return Ok(());
        }
        // Sample before reading. A sync that commits during the search must
        // invalidate this snapshot on the next frame.
        let stamp = database.change_stamp();
        if stamp.is_some() && stamp == self.cache.stamp && self.query == self.cache.query {
            return Ok(());
        }

        self.release_results();
        let conn = database.connection();
        let results = EventService::new(conn).search_summaries(&self.query)?;
        let mappings = EventSyncMapService::new(conn);
        let mut read_only = HashSet::new();
        if !results.is_empty() {
            let blocked = mappings.list_non_editable_event_ids()?;
            read_only.extend(
                results
                    .iter()
                    .map(|event| event.id)
                    .filter(|id| blocked.contains(id)),
            );
        }
        let names = mappings.source_names_for_events(&read_only)?;
        if !results
            .iter()
            .any(|event| Some(event.id) == self.selected_event)
        {
            self.selected_event = None;
        }
        self.cache = SearchCache {
            query: self.query.clone(),
            stamp,
            read_only,
            names,
            rows: RowSizes::default(),
        };
        self.results = results;
        Ok(())
    }
}

/// Locations and wrapped titles give different results different heights.
/// Reuse measured sizes only while the results and layout are unchanged.
#[derive(Default)]
pub(super) struct RowSizes {
    layout: Option<(f32, f32, f32, Vec2)>,
    sizes: Vec<Vec2>,
}

impl RowSizes {
    pub(super) fn prepare(&mut self, ui: &Ui, count: usize) {
        let layout = (
            ui.available_width(),
            ui.ctx().pixels_per_point(),
            ui.text_style_height(&egui::TextStyle::Body),
            ui.spacing().item_spacing,
        );
        if self.layout != Some(layout) {
            self.layout = Some(layout);
            self.sizes.clear();
        }
        self.sizes.resize(count, Vec2::ZERO);
    }

    pub(super) fn reserve_offscreen(&self, ui: &mut Ui, index: usize) -> bool {
        let size = self.sizes[index];
        let y = ui.next_widget_position().y;
        let clip = ui.clip_rect().expand(4.0);
        if size == Vec2::ZERO || (y + size.y >= clip.top() && y <= clip.bottom()) {
            return false;
        }
        // A Frame creates a child UI and allocates its outer rectangle.
        // Preserve both IDs and the row spacing so later actions stay put.
        ui.skip_ahead_auto_ids(1);
        ui.allocate_space(size);
        ui.add_space(4.0);
        true
    }

    pub(super) fn record(&mut self, index: usize, size: Vec2) {
        self.sizes[index] = size;
    }
}
