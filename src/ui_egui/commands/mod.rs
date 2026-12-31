//! Undo and redo for committed event changes.

use crate::models::event::Event;
use crate::services::countdown::{CountdownService, LinkedCards};
use crate::services::event::EventService;
use anyhow::{Context, Result};
use std::sync::Mutex;

pub type EventCommand = Box<dyn Command + Send + Sync>;

pub trait Command: std::fmt::Debug {
    fn execute(&self, events: &EventService) -> Result<()>;
    fn undo(&self, events: &EventService) -> Result<()>;

    /// Existing commands that have no linked cards can use the basic methods.
    fn apply(
        &self,
        events: &EventService,
        _cards: Option<&mut CountdownService>,
        undo: bool,
    ) -> Result<()> {
        if undo {
            self.undo(events)
        } else {
            self.execute(events)
        }
    }

    /// Exclude history that now points at a removed remote identity.
    fn affects(&self, _id: i64) -> bool {
        false
    }

    fn description(&self) -> String;
}

/// A local creation and deletion have inverse effects. Each removal captures
/// the current linked cards, including any edits made since the last undo.
#[derive(Debug)]
struct LocalEvent {
    event: Event,
    parent: Option<(Event, Event)>,
    links: Mutex<LinkedCards>,
}

impl LocalEvent {
    fn new(event: Event) -> Self {
        Self {
            event,
            parent: None,
            links: Mutex::default(),
        }
    }

    fn replay(
        &self,
        events: &EventService,
        cards: Option<&mut CountdownService>,
        restore: bool,
    ) -> Result<()> {
        let id = self.event.id.context("Missing event ID")?;
        let master = self.parent.as_ref().map(|(before, after)| {
            if restore {
                (before, after)
            } else {
                (after, before)
            }
        });
        let mut links = self
            .links
            .lock()
            .map_err(|_| anyhow::anyhow!("Countdown history unavailable"))?;
        if restore {
            let staged =
                events.replay_local(&self.event, true, master, |conn| match cards.as_ref() {
                    Some(cards) => cards.stage_restored_links(conn, id, &links),
                    None => Ok(None),
                })?;
            if let (Some(live), Some(restored)) = (cards, staged) {
                *live = restored;
            }
        } else {
            events.replay_local(&self.event, false, master, |_| Ok(()))?;
            if let Some(cards) = cards {
                *links = cards.linked_cards(id);
                cards.remove_cards_for_event(id);
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct CreateEventCommand(LocalEvent);

impl CreateEventCommand {
    pub fn new(event: Event) -> Self {
        Self(LocalEvent::new(event))
    }

    pub(crate) fn detached(event: Event, before: Event, after: Event) -> Self {
        let mut command = Self::new(event);
        command.0.parent = Some((before, after));
        command
    }
}

impl Command for CreateEventCommand {
    fn execute(&self, events: &EventService) -> Result<()> {
        self.0.replay(events, None, true)
    }

    fn undo(&self, events: &EventService) -> Result<()> {
        self.0.replay(events, None, false)
    }

    fn apply(
        &self,
        events: &EventService,
        cards: Option<&mut CountdownService>,
        undo: bool,
    ) -> Result<()> {
        self.0.replay(events, cards, !undo)
    }

    fn affects(&self, id: i64) -> bool {
        self.0.event.id == Some(id)
            || self
                .0
                .parent
                .as_ref()
                .is_some_and(|(series, _)| series.id == Some(id))
    }

    fn description(&self) -> String {
        let action = if self.0.parent.is_some() {
            "Edit occurrence"
        } else {
            "Create event"
        };
        format!("{action} \"{}\"", self.0.event.title)
    }
}

#[derive(Debug, Clone)]
pub struct UpdateEventCommand {
    pub old_event: Event,
    pub new_event: Event,
}

impl UpdateEventCommand {
    pub fn new(old_event: Event, new_event: Event) -> Self {
        Self {
            old_event,
            new_event,
        }
    }
}

impl Command for UpdateEventCommand {
    fn execute(&self, events: &EventService) -> Result<()> {
        events.update_if_current(&self.old_event, &self.new_event)
    }

    fn undo(&self, events: &EventService) -> Result<()> {
        events.update_if_current(&self.new_event, &self.old_event)
    }

    fn apply(
        &self,
        events: &EventService,
        cards: Option<&mut CountdownService>,
        undo: bool,
    ) -> Result<()> {
        let (expected, target) = if undo {
            self.undo(events)?;
            (&self.new_event, &self.old_event)
        } else {
            self.execute(events)?;
            (&self.old_event, &self.new_event)
        };
        if let Some(cards) = cards {
            cards.sync_from_event(target);
            if expected.description != target.description {
                if let Some(id) = target.id {
                    cards.sync_comment_for_event(id, target.description.clone());
                }
            }
        }
        Ok(())
    }

    fn affects(&self, id: i64) -> bool {
        self.new_event.id == Some(id)
    }

    fn description(&self) -> String {
        format!("Update event \"{}\"", self.new_event.title)
    }
}

#[derive(Debug)]
pub struct DeleteEventCommand(LocalEvent);

impl DeleteEventCommand {
    pub fn new(event: Event) -> Self {
        Self(LocalEvent::new(event))
    }

    pub(crate) fn with_cards(event: Event, cards: &CountdownService) -> Self {
        let mut entry = LocalEvent::new(event);
        if let Some(id) = entry.event.id {
            entry.links = Mutex::new(cards.linked_cards(id));
        }
        Self(entry)
    }
}

impl Command for DeleteEventCommand {
    fn execute(&self, events: &EventService) -> Result<()> {
        self.0.replay(events, None, false)
    }

    fn undo(&self, events: &EventService) -> Result<()> {
        self.0.replay(events, None, true)
    }

    fn apply(
        &self,
        events: &EventService,
        cards: Option<&mut CountdownService>,
        undo: bool,
    ) -> Result<()> {
        self.0.replay(events, cards, undo)
    }

    fn affects(&self, id: i64) -> bool {
        self.0.event.id == Some(id)
    }

    fn description(&self) -> String {
        format!("Delete event \"{}\"", self.0.event.title)
    }
}

/// Manager for undo/redo stacks
#[derive(Debug)]
pub struct UndoManager {
    /// Stack of commands that can be undone
    undo_stack: Vec<EventCommand>,
    /// Stack of commands that can be redone
    redo_stack: Vec<EventCommand>,
    /// Maximum number of commands to keep in history
    max_history: usize,
}

impl Default for UndoManager {
    fn default() -> Self {
        Self::new()
    }
}

impl UndoManager {
    pub fn new() -> Self {
        Self {
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            max_history: 50,
        }
    }

    /// Push a command onto the undo stack after it has been executed
    pub fn push(&mut self, command: EventCommand) {
        // Clear redo stack when a new command is executed
        self.redo_stack.clear();

        // Add to undo stack
        self.undo_stack.push(command);

        // Trim undo stack if it exceeds max history
        while self.undo_stack.len() > self.max_history {
            self.undo_stack.remove(0);
        }
    }

    pub(crate) fn forget_event(&mut self, id: i64) {
        self.redo_stack.clear();
        self.undo_stack.retain(|command| !command.affects(id));
    }

    pub fn undo(&mut self, events: &EventService) -> Result<Option<String>> {
        self.apply(events, None, true)
    }

    pub fn redo(&mut self, events: &EventService) -> Result<Option<String>> {
        self.apply(events, None, false)
    }

    pub(crate) fn apply(
        &mut self,
        events: &EventService,
        cards: Option<&mut CountdownService>,
        undo: bool,
    ) -> Result<Option<String>> {
        let (from, to) = if undo {
            (&mut self.undo_stack, &mut self.redo_stack)
        } else {
            (&mut self.redo_stack, &mut self.undo_stack)
        };
        let Some(command) = from.last() else {
            return Ok(None);
        };
        // A failed write can be retried. Transfer history only after commit.
        command.apply(events, cards, undo)?;
        let description = command.description();
        to.push(from.pop().expect("command was just applied"));
        Ok(Some(description))
    }

    /// Check if there are commands to undo
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Check if there are commands to redo
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Get the description of the next command to undo (owned string for menu display)
    pub fn undo_description(&self) -> Option<String> {
        self.undo_stack.last().map(|cmd| cmd.description())
    }

    /// Get the description of the next command to redo (owned string for menu display)
    pub fn redo_description(&self) -> Option<String> {
        self.redo_stack.last().map(|cmd| cmd.description())
    }

    /// Clear all history
    #[allow(dead_code)]
    pub fn clear(&mut self) {
        self.undo_stack.clear();
        self.redo_stack.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Local;

    fn create_test_event(title: &str) -> Event {
        Event {
            id: Some(1),
            title: title.to_string(),
            description: None,
            location: None,
            start: Local::now(),
            end: Local::now() + chrono::Duration::hours(1),
            all_day: false,
            category: None,
            color: None,
            recurrence_rule: None,
            recurrence_exceptions: None,
            created_at: None,
            updated_at: None,
        }
    }

    #[test]
    fn test_create_event_command_description() {
        let event = create_test_event("Team Meeting");
        let cmd = CreateEventCommand::new(event);
        assert_eq!(cmd.description(), "Create event \"Team Meeting\"");
    }

    #[test]
    fn test_update_event_command_description() {
        let old = create_test_event("Old Title");
        let new = create_test_event("New Title");
        let cmd = UpdateEventCommand::new(old, new);
        assert_eq!(cmd.description(), "Update event \"New Title\"");
    }

    #[test]
    fn test_delete_event_command_description() {
        let event = create_test_event("Meeting to Delete");
        let cmd = DeleteEventCommand::new(event);
        assert_eq!(cmd.description(), "Delete event \"Meeting to Delete\"");
    }

    #[test]
    fn test_undo_manager_can_undo_redo() {
        let mut manager = UndoManager::new();
        assert!(!manager.can_undo());
        assert!(!manager.can_redo());

        let event = create_test_event("Test");
        let cmd: Box<dyn Command + Send + Sync> = Box::new(CreateEventCommand::new(event));
        manager.push(cmd);

        assert!(manager.can_undo());
        assert!(!manager.can_redo());
    }

    #[test]
    fn test_undo_manager_max_history() {
        let mut manager = UndoManager::new();
        manager.max_history = 5;

        for i in 0..10 {
            let event = create_test_event(&format!("Event {}", i));
            let cmd: Box<dyn Command + Send + Sync> = Box::new(CreateEventCommand::new(event));
            manager.push(cmd);
        }

        // Should only have 5 items
        assert_eq!(manager.undo_stack.len(), 5);
    }

    #[test]
    fn test_undo_manager_redo_cleared_on_new_command() {
        let mut manager = UndoManager::new();

        // Push a command
        let event1 = create_test_event("Event 1");
        let cmd1: Box<dyn Command + Send + Sync> = Box::new(CreateEventCommand::new(event1));
        manager.push(cmd1);

        // Simulate undo by moving to redo stack manually (since we can't call actual undo without DB)
        if let Some(cmd) = manager.undo_stack.pop() {
            manager.redo_stack.push(cmd);
        }
        assert!(manager.can_redo());

        // Push a new command - redo stack should be cleared
        let event2 = create_test_event("Event 2");
        let cmd2: Box<dyn Command + Send + Sync> = Box::new(CreateEventCommand::new(event2));
        manager.push(cmd2);

        assert!(!manager.can_redo());
    }
}
