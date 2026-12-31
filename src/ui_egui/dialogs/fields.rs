//! Compact, left-labelled forms with section headings between rows.
use egui::{Slider, Ui};

/// Label width in logical points. The normal item gap follows the label.
pub(super) struct FieldColumn(pub f32);

pub(super) const CARD_FIELDS: FieldColumn = FieldColumn(76.0);
const VALUE_WIDTH: f32 = 58.0;

impl FieldColumn {
    pub(super) fn row(&self, ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui)) {
        ui.horizontal(|ui| {
            let used = ui.label(label).rect.width();
            ui.add_space((self.0 - used).max(0.0));
            contents(ui);
        });
    }

    /// Keep continuation lines under the controls, clear of the label.
    pub(super) fn wrapped(&self, ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui)) {
        self.row(ui, label, |ui| {
            ui.horizontal_wrapped(contents);
        });
    }

    pub(super) fn slider(&self, ui: &mut Ui, label: &str, slider: Slider<'_>) {
        self.row(ui, label, |ui| {
            // Slider uses interact_size for the editable value. Limit this
            // change to its row so colour buttons retain their normal size.
            ui.spacing_mut().slider_width = track_width(ui);
            ui.spacing_mut().interact_size.x = VALUE_WIDTH;
            crate::ui_egui::theme::card_slider(ui, slider);
        });
    }
}

/// Line up the outer edges of card names, selectors and slider values.
pub(super) fn control_width(ui: &Ui) -> f32 {
    track_width(ui) + ui.spacing().item_spacing.x + VALUE_WIDTH
}

fn track_width(ui: &Ui) -> f32 {
    (ui.available_width() - VALUE_WIDTH - ui.spacing().item_spacing.x)
        .min(ui.spacing().slider_width)
        .max(48.0)
}
