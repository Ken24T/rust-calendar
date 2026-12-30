//! Persistence (disk and database) for countdown cards and settings.
//!
//! Handles JSON snapshot load/save (legacy), SQLite database CRUD,
//! and one-time JSON→database migration.

mod changes;
mod legacy;
mod undo;

pub(super) use changes::SavedCountdowns;
use std::path::Path;
pub(crate) use undo::LinkedCards;

use anyhow::Result;
use rusqlite::Connection;

use super::models::{
    CountdownCardId, CountdownCardState, CountdownCardTemplate, CountdownCategory,
    CountdownPersistedState, MAX_DAYS_FONT_SIZE, MIN_DAYS_FONT_SIZE,
};
use super::persistence::{load_snapshot, save_snapshot};
use super::repository::{CountdownGlobalSettings, CountdownRepository};
use super::service::CountdownService;

impl CountdownService {
    /// Returns a snapshot of the current state for JSON serialization.
    /// Note: This is the legacy method. New code should use save_to_database.
    #[allow(dead_code)]
    pub fn snapshot(&self) -> CountdownPersistedState {
        CountdownPersistedState {
            next_id: self.next_id,
            cards: self.cards.clone(),
            visual_defaults: self.visual_defaults.clone(),
            app_window_geometry: self.app_window_geometry,
            app_window_maximized: self.app_window_maximized,
            app_window_minimized: self.app_window_minimized,
            notification_config: self.notification_config.clone(),
            auto_dismiss_defaults: self.auto_dismiss_defaults.clone(),
            display_mode: self.display_mode,
            category_toolbars_hidden: self.category_toolbars_hidden,
            container_cards_only: self.container_cards_only,
            container_geometry: self.container_geometry,
            card_order: self.card_order.clone(),
            categories: self.categories.clone(),
            templates: self.templates.clone(),
        }
    }

    #[allow(dead_code)]
    pub fn load_from_disk(path: &Path) -> Result<Self> {
        let snapshot = load_snapshot(path)?;
        Ok(Self::from_snapshot(snapshot))
    }

    /// Saves countdown state to a JSON file.
    /// Note: This is the legacy method. New code should use save_to_database.
    #[allow(dead_code)]
    pub fn save_to_disk(&self, path: &Path) -> Result<()> {
        let snapshot = self.snapshot();
        save_snapshot(path, &snapshot)
    }

    /// Load countdown cards and settings from the database.
    /// This is the preferred method for loading data.
    pub fn load_from_database(conn: &Connection) -> Result<Self> {
        let transaction = conn.unchecked_transaction()?;
        let revision = transaction.query_row(
            "SELECT revision FROM countdown_settings WHERE id = 1",
            [],
            |row| row.get(0),
        )?;
        let repo = CountdownRepository::new(&transaction);

        let settings = repo.get_global_settings()?;
        let cards = repo.get_all_cards()?;
        let categories = repo.get_all_categories()?;
        let templates = repo.get_all_templates()?;
        transaction.commit()?;

        let mut loaded = Self::from_rows(revision, settings, cards, categories, templates);
        loaded.remember_saved_rows();
        loaded.normalize_ids()?;
        Ok(loaded)
    }

    fn from_rows(
        revision: i64,
        settings: CountdownGlobalSettings,
        mut cards: Vec<CountdownCardState>,
        categories: Vec<CountdownCategory>,
        templates: Vec<CountdownCardTemplate>,
    ) -> Self {
        // Clamp font sizes
        for card in &mut cards {
            card.visuals.days_font_size = card
                .visuals
                .days_font_size
                .clamp(MIN_DAYS_FONT_SIZE, MAX_DAYS_FONT_SIZE);
        }

        let mut visual_defaults = settings.visual_defaults;
        visual_defaults.days_font_size = visual_defaults
            .days_font_size
            .clamp(MIN_DAYS_FONT_SIZE, MAX_DAYS_FONT_SIZE);

        Self {
            revision,
            saved: None,
            cards,
            next_id: settings.next_card_id.max(1),
            dirty: false,
            pending_geometry: Vec::new(),
            last_geometry_update: None,
            visual_defaults,
            app_window_geometry: settings.app_window_geometry,
            app_window_maximized: settings.app_window_maximized,
            app_window_minimized: settings.app_window_minimized,
            notification_config: settings.notification_config,
            auto_dismiss_defaults: settings.auto_dismiss_defaults,
            display_mode: settings.display_mode,
            category_toolbars_hidden: settings.category_toolbars_hidden,
            container_cards_only: settings.container_cards_only,
            container_geometry: settings.container_geometry,
            card_order: settings.card_order,
            categories,
            templates,
        }
    }

    /// Save only changes since the last successful load or commit.
    pub fn save_to_database(&mut self, conn: &Connection) -> Result<()> {
        let mut pending = self.clone();
        // A detached service has never seen any rows and cannot safely replace
        // a populated calendar. New databases contain only the seeded defaults.
        if pending.saved.is_none() {
            let initial = Self::load_from_database(conn)?;
            pending.attach_to_empty(initial)?;
        }
        pending.commit_changes(conn)?;
        pending.dirty = false;
        *self = pending;
        Ok(())
    }

    fn commit_changes(&mut self, conn: &Connection) -> Result<()> {
        let tx = conn.unchecked_transaction()?;
        self.write_changes(&tx)?;
        tx.commit()?;
        self.remember_saved_rows();
        Ok(())
    }

    /// Persist just this card and its place in the order. Other edits stay pending.
    pub fn save_card_to_database(
        &mut self,
        conn: &Connection,
        id: CountdownCardId,
    ) -> Result<bool> {
        let Some(card) = self.cards.iter().find(|c| c.id == id).cloned() else {
            return Ok(false);
        };
        if self.saved.is_none() {
            self.attach_to_empty(Self::load_from_database(conn)?)?;
        }
        let mut pending = self.committed_copy()?;
        anyhow::ensure!(
            pending.categories.iter().any(|c| c.id == card.category_id),
            "Save the new category before saving an individual card"
        );
        if let Some(stored) = pending.cards.iter_mut().find(|c| c.id == id) {
            *stored = card;
        } else {
            pending.cards.push(card);
            pending.card_order.push(id);
        }
        pending.commit_changes(conn)?;
        let persisted = pending.cards.iter().any(|c| c.id == id);
        self.saved = pending.saved;
        self.revision = pending.revision;
        Ok(persisted)
    }

    /// Delete only a card owned by this snapshot. A failed write leaves the
    /// on-screen card and the stored order intact.
    pub fn delete_card_from_database(
        &mut self,
        conn: &Connection,
        id: CountdownCardId,
    ) -> Result<bool> {
        if self.saved.is_none() {
            return Ok(false);
        }
        let mut pending = self.committed_copy()?;
        if !pending.remove_card(id) {
            return Ok(false);
        }
        pending.commit_changes(conn)?;
        self.saved = pending.saved;
        self.revision = pending.revision;
        self.cards.retain(|c| c.id != id);
        self.card_order.retain(|other| *other != id);
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Duration, Local};
    use tempfile::tempdir;

    use super::super::service::CountdownService;

    #[test]
    fn persist_and_reload_cards() {
        let dir = tempdir().unwrap();
        let file_path = dir.path().join("countdowns.json");
        let mut service = CountdownService::new();
        let target_start = Local::now() + Duration::days(10);
        service.create_card(
            None,
            "Persist",
            target_start,
            None,
            None,
            None,
            None,
            120.0,
            110.0,
        );
        service.save_to_disk(&file_path).unwrap();

        let loaded = CountdownService::load_from_disk(&file_path).unwrap();
        assert_eq!(loaded.cards().len(), 1);
        assert_eq!(loaded.cards()[0].event_title, "Persist");
    }
}
