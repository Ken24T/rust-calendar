pub mod backup_manager;
pub mod category_manager;
pub mod countdown_category_manager;
pub mod countdown_template_manager;
pub mod export_dialog;
mod fields;
pub mod search_dialog;
pub mod template_manager;
pub mod theme_creator;
pub mod theme_dialog;

/// egui sizes a window by its content. Reserve space for the frame, title
/// and a small gap to the calendar edge, including after a zoom change.
pub(super) fn form_window(
    ctx: &egui::Context,
    title: &'static str,
    size: [f32; 2],
) -> egui::Window<'static> {
    let style = ctx.style();
    let margin = style.spacing.window_margin.sum();
    let heading = egui::TextStyle::Heading.resolve(&style);
    let title_height = ctx.fonts(|fonts| fonts.row_height(&heading)) + margin.y;
    let available = ctx.screen_rect().size() - margin - egui::vec2(24.0, title_height + 24.0);
    egui::Window::new(title)
        .collapsible(false)
        .resizable(true)
        .default_size(size)
        .min_height(220.0)
        .max_size(available.max(egui::Vec2::splat(1.0)))
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
}

/// Leave room for the action row even when display scaling reduces the
/// available height. Account for the separator, its gap and the button row.
fn form_body_height(ui: &egui::Ui) -> f32 {
    let footer = ui.spacing().interact_size.y + ui.spacing().item_spacing.y * 3.0 + 12.0;
    (ui.available_height() - footer).max(48.0)
}

fn form_separator(ui: &mut egui::Ui) {
    ui.separator();
    ui.add_space(4.0);
}

pub(super) fn scroll_form(ui: &mut egui::Ui, fields: impl FnOnce(&mut egui::Ui)) {
    // At high zoom a fixed-width field can exceed the window. Scroll the
    // fields independently so the dialog edges and actions stay reachable.
    egui::ScrollArea::both()
        .max_height(form_body_height(ui))
        .auto_shrink([false, false])
        .show(ui, fields);
    form_separator(ui);
}
