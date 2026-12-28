pub mod backup_manager;
pub mod category_manager;
pub mod countdown_category_manager;
pub mod countdown_template_manager;
pub mod export_dialog;
pub mod search_dialog;
pub mod template_manager;
pub mod theme_creator;
pub mod theme_dialog;

/// Leave room for the action row even when display scaling reduces the
/// available height. Only the form fields should scroll.
pub(super) fn scroll_form(ui: &mut egui::Ui, fields: impl FnOnce(&mut egui::Ui)) {
    let footer = ui.spacing().interact_size.y + ui.spacing().item_spacing.y * 3.0 + 12.0;
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() - footer).max(64.0))
        .auto_shrink([false, false])
        .show(ui, fields);
    ui.separator();
}
