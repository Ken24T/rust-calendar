//! The event foreign key deletes its cards immediately. Keep just those cards
//! and their positions in the undo entry, without reverting unrelated edits.
use super::{CountdownCardState, CountdownService};
use crate::services::countdown::{CountdownCategoryId, DEFAULT_CATEGORY_ID};
use anyhow::{ensure, Result};
use rusqlite::Connection;

#[derive(Debug, Default)]
pub(crate) struct LinkedCards(Vec<(usize, CountdownCardState)>);

impl CountdownService {
    pub(crate) fn linked_cards(&self, event_id: i64) -> LinkedCards {
        let mut links: Vec<_> = self
            .cards
            .iter()
            .filter(|card| card.event_id == Some(event_id))
            .map(|card| {
                let position = self
                    .card_order
                    .iter()
                    .position(|id| *id == card.id)
                    .unwrap_or(self.card_order.len());
                (position, card.clone())
            })
            .collect();
        links.sort_by_key(|(position, _)| *position);
        LinkedCards(links)
    }

    /// Stage the revision and inserts inside the event transaction. Publish
    /// the returned in-memory state only once that transaction commits.
    pub(crate) fn stage_restored_links(
        &self,
        conn: &Connection,
        event_id: i64,
        links: &LinkedCards,
    ) -> Result<Option<Self>> {
        if links.0.is_empty() {
            return Ok(None);
        }
        let mut live = self.clone();
        let mut stored = self.committed_copy()?;
        // Undo may arrive before the debounced save notices the cascade.
        stored.remove_cards_for_event(event_id);
        stored.remember_saved_rows();

        for (position, card) in &links.0 {
            ensure!(card.event_id == Some(event_id), "Invalid countdown link");
            let mut card = card.clone();
            if !live
                .categories
                .iter()
                .any(|category| category.id == card.category_id)
            {
                card.category_id = CountdownCategoryId(DEFAULT_CATEGORY_ID);
            }
            for state in [&mut live, &mut stored] {
                ensure!(
                    !state.cards.iter().any(|c| c.id == card.id),
                    "Countdown ID is already in use"
                );
                state.card_order.retain(|id| *id != card.id);
                state
                    .card_order
                    .insert((*position).min(state.card_order.len()), card.id);
                state.cards.push(card.clone());
            }
        }
        stored.write_changes(conn)?;
        stored.remember_saved_rows();
        live.saved = stored.saved;
        live.revision = stored.revision;
        live.dirty = true;
        Ok(Some(live))
    }
}
