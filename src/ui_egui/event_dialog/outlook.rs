use super::EventDialogState;
use crate::services::{calendar_sync::microsoft::Outlook, database::Database};

/// Only a new event offers a destination. Never fall back to local when a
/// selected account becomes unavailable while the dialog is open.
pub(super) fn destination(ui: &mut egui::Ui, state: &mut EventDialogState, db: &Database) -> bool {
    let service = Outlook::new(db.connection());
    if let Some(id) = state.event_id {
        if let Ok(Some(source)) = service.source_for(id) {
            if let Ok(account) = service.status(source) {
                ui.strong(format!("Outlook · {}", account.address));
            }
            ui.small("Changes to this appointment will be sent to Outlook on the next sync.");
            return true;
        }
        return false;
    }
    if state.is_occurrence_edit() {
        return false;
    }
    let options = service.destinations().unwrap_or_default();
    if !options.is_empty() || state.outlook_destination.is_some() {
        let selected = match state.outlook_destination {
            None => "Local calendar",
            Some(id) => options
                .iter()
                .find(|(key, _)| *key == id)
                .map(|(_, name)| name.as_str())
                .unwrap_or("Outlook unavailable"),
        };
        egui::ComboBox::from_label("Calendar")
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.outlook_destination, None, "Local calendar");
                for (id, name) in &options {
                    ui.selectable_value(&mut state.outlook_destination, Some(*id), name);
                }
            });
    }
    if state.outlook_destination.is_some() {
        ui.small("This appointment will be sent to Outlook on the next sync. No invitations will be sent.");
        if !state.description.is_empty()
            || !state.category.is_empty()
            || state.is_recurring
            || !matches!(state.color.as_str(), "" | "#3B82F6")
        {
            ui.colored_label(ui.visuals().warn_fg_color,"Switch back to Local calendar to clear descriptions, categories, custom colours or recurrence before saving to Outlook.");
        }
        return true;
    }
    false
}
