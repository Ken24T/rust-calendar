//! The last committed rows define what this calendar owns. Do not infer
//! deletions by subtracting the in-memory IDs from a fresh database query.
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use rusqlite::Connection;

use super::super::models::{
    CountdownCardId, CountdownCardState, CountdownCardTemplate, CountdownCardTemplateId,
    CountdownCategory, CountdownCategoryId,
};
use super::super::repository::{CountdownGlobalSettings, CountdownRepository};
use super::CountdownService;

pub(in crate::services::countdown) struct SavedCountdowns {
    settings: CountdownGlobalSettings,
    cards: HashMap<CountdownCardId, CountdownCardState>,
    categories: HashMap<CountdownCategoryId, CountdownCategory>,
    templates: HashMap<CountdownCardTemplateId, CountdownCardTemplate>,
}

impl CountdownService {
    fn global_settings(&self) -> CountdownGlobalSettings {
        CountdownGlobalSettings {
            next_card_id: self.next_id,
            app_window_geometry: self.app_window_geometry,
            app_window_maximized: self.app_window_maximized,
            app_window_minimized: self.app_window_minimized,
            visual_defaults: self.visual_defaults.clone(),
            notification_config: self.notification_config.clone(),
            auto_dismiss_defaults: self.auto_dismiss_defaults.clone(),
            display_mode: self.display_mode,
            category_toolbars_hidden: self.category_toolbars_hidden,
            container_cards_only: self.container_cards_only,
            container_geometry: self.container_geometry,
            card_order: self.card_order.clone(),
        }
    }

    pub(super) fn remember_saved_rows(&mut self) {
        self.saved = Some(Arc::new(SavedCountdowns {
            settings: self.global_settings(),
            cards: self.cards.iter().map(|v| (v.id, v.clone())).collect(),
            categories: self.categories.iter().map(|v| (v.id, v.clone())).collect(),
            templates: self.templates.iter().map(|v| (v.id, v.clone())).collect(),
        }));
    }

    // Start a single-card write from the last committed view, so it cannot
    // accidentally include pending edits or adopt another writer's new rows.
    pub(super) fn committed_copy(&self) -> Result<Self> {
        let saved = self
            .saved
            .as_ref()
            .context("Countdown data has not been loaded")?;
        let mut staged = Self::from_rows(
            self.revision,
            saved.settings.clone(),
            saved.cards.values().cloned().collect(),
            saved.categories.values().cloned().collect(),
            saved.templates.values().cloned().collect(),
        );
        staged.saved = Some(Arc::clone(saved));
        Ok(staged)
    }

    pub(super) fn normalize_ids(&mut self) -> Result<()> {
        let max_id = self.cards.iter().map(|c| c.id.0).max().unwrap_or(0);
        ensure!(
            max_id < i64::MAX as u64 && self.next_id <= i64::MAX as u64,
            "Invalid countdown ID or sequence"
        );
        self.next_id = self.next_id.max(max_id + 1);
        let cards: HashSet<_> = self.cards.iter().map(|c| c.id).collect();
        ensure!(
            cards.len() == self.cards.len(),
            "Duplicate countdown card ID"
        );
        let mut seen = HashSet::new();
        self.card_order
            .retain(|id| cards.contains(id) && seen.insert(*id));
        Ok(())
    }

    pub(super) fn has_saved_countdowns(&self) -> bool {
        self.revision != 0
            || !self.cards.is_empty()
            || self.global_settings() != CountdownGlobalSettings::default()
            || self
                .categories
                .iter()
                .any(|cat| cat != &CountdownCategory::default())
            || self
                .templates
                .iter()
                .any(|t| t != &CountdownCardTemplate::default())
    }

    pub(super) fn attach_to_empty(&mut self, mut initial: Self) -> Result<()> {
        ensure!(
            !initial.has_saved_countdowns(),
            "Load the existing countdowns before saving this calendar"
        );
        // Older JSON files have no category or template collection.
        initial
            .categories
            .retain(|c| !self.categories.iter().any(|item| item.id == c.id));
        initial
            .templates
            .retain(|t| !self.templates.iter().any(|item| item.id == t.id));
        self.categories.extend(initial.categories);
        self.templates.extend(initial.templates);
        self.saved = initial.saved;
        Ok(())
    }

    pub(super) fn write_changes(&mut self, conn: &Connection) -> Result<()> {
        let saved = self
            .saved
            .clone()
            .context("Countdown data has not been loaded")?;
        let next_revision = self
            .revision
            .checked_add(1)
            .context("Invalid countdown revision")?;
        let changed = conn.execute(
            "UPDATE countdown_settings SET revision = revision + 1 WHERE id = 1 AND revision = ?",
            [self.revision],
        )?;
        ensure!(
            changed == 1,
            "Countdowns changed since they were loaded. Reopen the calendar before saving."
        );
        let repo = CountdownRepository::new(conn);
        self.save_templates(&repo, &saved)?;
        self.save_categories(&repo, &saved)?;
        self.save_cards(&repo, &saved)?;
        // Orphan removal must be reflected in the persisted ordering too.
        self.normalize_ids()?;
        let settings = self.global_settings();
        if settings != saved.settings {
            repo.update_global_settings(&settings)?;
        }
        self.revision = next_revision;
        Ok(())
    }

    fn save_templates(
        &mut self,
        repo: &CountdownRepository<'_>,
        saved: &SavedCountdowns,
    ) -> Result<()> {
        let current: HashSet<_> = self.templates.iter().map(|t| t.id).collect();
        ensure!(
            current.len() == self.templates.len(),
            "Duplicate countdown template ID"
        );
        for id in saved.templates.keys().filter(|id| !current.contains(id)) {
            ensure!(
                repo.delete_template(*id)?,
                "Countdown template no longer exists"
            );
        }
        let mut remap = HashMap::new();
        for template in &mut self.templates {
            match saved.templates.get(&template.id) {
                Some(old) if old == template => {}
                Some(_) => ensure!(
                    repo.update_template(template)?,
                    "Missing countdown template"
                ),
                None => {
                    let new_id = repo.insert_template(template)?;
                    remap.insert(template.id, new_id);
                    template.id = new_id;
                }
            }
        }
        // Map each original ID exactly once. An allocated ID can equal
        // another new template's provisional ID after a deletion.
        for cat in &mut self.categories {
            if let Some(id) = cat.template_id.and_then(|id| remap.get(&id)) {
                cat.template_id = Some(*id);
            }
        }
        Ok(())
    }

    fn save_categories(
        &mut self,
        repo: &CountdownRepository<'_>,
        saved: &SavedCountdowns,
    ) -> Result<()> {
        let current: HashSet<_> = self.categories.iter().map(|c| c.id).collect();
        ensure!(
            current.len() == self.categories.len(),
            "Duplicate countdown category ID"
        );
        for id in saved.categories.keys().filter(|id| !current.contains(id)) {
            ensure!(
                repo.delete_category(*id)?,
                "Countdown category no longer exists"
            );
        }
        let mut remap = HashMap::new();
        for category in &mut self.categories {
            match saved.categories.get(&category.id) {
                Some(old) if old == category => {}
                Some(_) => ensure!(
                    repo.update_category(category)?,
                    "Missing countdown category"
                ),
                None => {
                    let new_id = repo.insert_category(category)?;
                    remap.insert(category.id, new_id);
                    category.id = new_id;
                }
            }
        }
        for card in &mut self.cards {
            if let Some(id) = remap.get(&card.category_id) {
                card.category_id = *id;
            }
        }
        Ok(())
    }

    fn save_cards(
        &mut self,
        repo: &CountdownRepository<'_>,
        saved: &SavedCountdowns,
    ) -> Result<()> {
        let current: HashSet<_> = self.cards.iter().map(|card| card.id).collect();
        for id in saved.cards.keys().filter(|id| !current.contains(id)) {
            // Deleting an event can already have cascaded to its cards.
            if !repo.delete_card(*id)? {
                ensure!(
                    !repo
                        .conn
                        .prepare_cached("SELECT 1 FROM countdown_cards WHERE id = ?")?
                        .exists([i64::try_from(id.0)?])?,
                    "Countdown card was not deleted"
                );
            }
        }

        // Check cascades in one narrow query. Only a new link should need
        // an individual lookup while a window is moving.
        let mut linked = HashSet::<i64>::new();
        if self.cards.iter().any(|card| card.event_id.is_some()) {
            let mut stmt = repo.conn.prepare_cached(
                "SELECT c.event_id FROM countdown_cards c JOIN events e ON e.id = c.event_id",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                linked.insert(row.get(0)?);
            }
        }
        let mut orphaned = HashSet::new();
        let mut event_exists = repo
            .conn
            .prepare_cached("SELECT 1 FROM events WHERE id = ?")?;
        for card in &self.cards {
            if let Some(event) = card.event_id {
                if !linked.contains(&event) && !event_exists.exists([event])? {
                    orphaned.insert(card.id);
                    continue;
                }
            }
            match saved.cards.get(&card.id) {
                Some(old) if old == card => {}
                Some(_) => ensure!(repo.update_card(card)?, "Countdown card no longer exists"),
                None => repo.insert_card(card)?,
            }
        }
        self.cards.retain(|card| !orphaned.contains(&card.id));
        Ok(())
    }
}
