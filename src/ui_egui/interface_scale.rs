//! One zoom factor shared by the calendar and every native countdown viewport.
use crate::models::settings::{default_ui_scale, MAX_UI_SCALE, MIN_UI_SCALE, UI_SCALE_STEP};
use egui::{Context, Key, Modifiers, Ui};

fn factor(percent: u16) -> f32 {
    f32::from(percent) / 100.0
}

pub(super) fn initialise(ctx: &Context, percent: u16) {
    let first_frame = ctx.frame_nr() == 0;
    ctx.options_mut(|options| {
        // Handle shortcuts ourselves so they respect the draft and the same limits.
        options.zoom_with_keyboard = false;
        if first_frame {
            // No previous frame exists for egui to rescale at startup.
            options.zoom_factor = factor(percent);
        }
    });
    if !first_frame {
        // Restoring a backup can replace the calendar while a frame is active.
        apply(ctx, percent);
    }
}

pub(super) fn apply(ctx: &Context, percent: u16) {
    ctx.set_zoom_factor(factor(percent));
}

pub(super) fn shortcut(ctx: &Context, current: u16) -> Option<u16> {
    ctx.input_mut(|input| {
        let mut pressed = |key| {
            input.consume_key(Modifiers::COMMAND, key) || input.consume_key(Modifiers::CTRL, key)
        };
        let next = if pressed(Key::Num0) {
            default_ui_scale()
        } else if pressed(Key::Plus) || pressed(Key::Equals) {
            (current + UI_SCALE_STEP).min(MAX_UI_SCALE)
        } else if pressed(Key::Minus) {
            (current - UI_SCALE_STEP).max(MIN_UI_SCALE)
        } else {
            return None;
        };
        (current != next).then_some(next)
    })
}

pub(super) fn control(ui: &mut Ui, label_width: f32, percent: &mut u16) -> egui::Response {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(label_width, 20.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| ui.label("Interface scale:"),
        );
        if ui
            .add_enabled(*percent > MIN_UI_SCALE, egui::Button::new("−"))
            .on_hover_text("Decrease interface scale by 5%")
            .clicked()
        {
            *percent -= UI_SCALE_STEP;
        }
        // A menu stays accurate when live scaling would move a slider under the pointer.
        egui::ComboBox::from_id_source("interface_scale")
            .width(68.0)
            .selected_text(format!("{percent}%"))
            .show_ui(ui, |ui| {
                for value in (MIN_UI_SCALE..=MAX_UI_SCALE).step_by(usize::from(UI_SCALE_STEP)) {
                    ui.selectable_value(percent, value, format!("{value}%"));
                }
            });
        if ui
            .add_enabled(*percent < MAX_UI_SCALE, egui::Button::new("+"))
            .on_hover_text("Increase interface scale by 5%")
            .clicked()
        {
            *percent += UI_SCALE_STEP;
        }
        if ui
            .add_enabled(
                *percent != default_ui_scale(),
                egui::Button::new("Reset to 100%"),
            )
            .clicked()
        {
            *percent = default_ui_scale();
        }
    })
    .response
}
