//! One-time conversion of the former per-user countdown file.
use std::{fs, path::Path};

use anyhow::{ensure, Result};
use rusqlite::Connection;

use super::{load_snapshot, CountdownService};

impl CountdownService {
    pub fn migrate_json_to_database(json_path: &Path, conn: &Connection) -> Result<bool> {
        if !json_path.try_exists()? {
            return Ok(false);
        }
        let existing = Self::load_from_database(conn)?;
        if existing.has_saved_countdowns() {
            // A previous conversion might have committed before the file
            // could be archived. Never replay it over a working calendar.
            log::warn!("Existing countdowns preserved. Legacy JSON was left in place.");
            return Ok(false);
        }

        let snapshot = load_snapshot(json_path)?;
        let mut pending = Self::from_snapshot(snapshot);
        pending.attach_to_empty(existing)?;
        pending.normalize_ids()?;
        for category in &pending.categories {
            if let Some(id) = category.template_id {
                ensure!(
                    pending.template(id).is_some(),
                    "Legacy countdown category references a missing template"
                );
            }
        }
        let tx = conn.unchecked_transaction()?;
        // A deleted event cannot be referenced in SQLite. Keep the countdown
        // as a standalone card with the original title and target date.
        for card in &mut pending.cards {
            if let Some(id) = card.event_id {
                if !tx
                    .prepare_cached("SELECT 1 FROM events WHERE id = ?")?
                    .exists([id])?
                {
                    card.event_id = None;
                }
            }
            ensure!(
                pending
                    .categories
                    .iter()
                    .any(|cat| cat.id == card.category_id),
                "Legacy countdown references a missing category"
            );
        }
        pending.write_changes(&tx)?;
        tx.commit()?;

        // Never overwrite an earlier archive. A failed archive is safe to
        // leave beside the calendar because its revision guards against replay.
        let archive = json_path.with_extension("json.migrated");
        if let Err(error) =
            fs::hard_link(json_path, &archive).and_then(|_| fs::remove_file(json_path))
        {
            log::warn!("Countdowns were saved but the legacy file could not be archived: {error}");
        }
        Ok(true)
    }
}
