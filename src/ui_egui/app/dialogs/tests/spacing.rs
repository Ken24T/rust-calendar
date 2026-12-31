use super::*;
use crate::ui_egui::theme::CalendarTheme;

fn check_dialog(title: &str, labels: &[&str], open: impl FnOnce(&mut CalendarApp)) {
    let mut editor = Editor::new(vec2(1133., 803.));
    open(&mut editor.app);

    // Keep the same dialog open through a resize. Sizes are logical points,
    // equivalent to 1360 × 964 at 120% and 900 × 540 at 150%.
    for (size, theme) in [
        (editor.size, CalendarTheme::light()),
        (vec2(600., 360.), CalendarTheme::dark()),
    ] {
        editor.size = size;
        theme.apply_to_context(&editor.ctx);
        for _ in 0..4 {
            editor.frame(vec![]);
        }
        let bounds = editor
            .ctx
            .memory(|m| m.area_rect(egui::Id::new(title)))
            .unwrap_or_else(|| panic!("{title} did not open"));
        let screen = Rect::from_min_size(Pos2::ZERO, size);
        assert!(
            screen.shrink(8.).contains_rect(bounds),
            "{title} {bounds:?} at {size:?}"
        );

        // Check real, unclipped text, including the footer on short windows.
        for label in labels {
            let rect = editor.label_rect(label, None);
            assert!(
                bounds.shrink2(vec2(12., 8.)).contains_rect(rect),
                "{title}: {label} at {rect:?} touches the frame {bounds:?}"
            );
        }
    }
}

#[test]
fn form_headings_and_actions_keep_their_padding_after_resize() {
    check_dialog(
        "New Event",
        &["Basic Information", "Save", "Cancel"],
        |app| {
            app.show_event_dialog = true;
        },
    );
    check_dialog("Settings", &["Calendar", "💾 Save", "✖ Cancel"], |app| {
        app.show_settings_dialog = true;
    });
    check_dialog("🔍 Search Events", &["Search:", "Close"], |app| {
        app.state.show_search_dialog = true;
    });
    check_dialog("Export Events", &["Export...", "Cancel"], |app| {
        app.state.show_export_range_dialog = true;
    });
    check_dialog("About Rust Calendar", &["📅 Rust Calendar"], |app| {
        app.state.show_about_dialog = true;
    });
    check_dialog("Discard Changes", &["Discard", "Cancel"], |app| {
        app.confirm_dialog.request(ConfirmAction::DiscardChanges);
    });
}

#[test]
fn management_dialogs_and_their_controls_fit_after_resize() {
    check_dialog(
        "📋 Manage Event Templates",
        &["New Template", "Create", "Cancel"],
        |app| {
            let manager = &mut app.state.template_manager_state;
            manager.open(app.context.database());
            manager.start_new_template(60);
        },
    );
    check_dialog("📂 Manage Categories", &["Categories", "Close"], |app| {
        app.state.category_manager_state.open();
    });
    check_dialog(
        "📂 Countdown Categories",
        &["Categories", "Close"],
        |app| {
            app.state.countdown_category_manager_state.open();
        },
    );
    check_dialog(
        "🎨 Card Templates",
        &["Templates", "➕ New Template", "Close"],
        |app| {
            app.state.countdown_template_manager_state.open();
        },
    );
    check_dialog("Backup Manager", &["Database Backups", "Close"], |app| {
        app.state.backup_manager_state.show_dialog = true;
    });
    check_dialog(
        "Themes",
        &[
            "Theme Presets",
            "Red Light",
            "Red Dark",
            "📥 Import",
            "Close",
        ],
        |app| {
            app.state.theme_dialog_state.open("Light");
        },
    );
    check_dialog(
        "Create Custom Theme",
        &["Theme Details", "Save", "Cancel"],
        |app| {
            app.state
                .theme_creator_state
                .open_create(CalendarTheme::light());
        },
    );
}

#[test]
fn expanded_export_calendar_keeps_the_footer_visible() {
    let mut editor = Editor::new(vec2(600., 360.));
    editor.app.state.show_export_range_dialog = true;
    let date = editor.app.state.export_dialog_state.start_date;
    editor.click(&format!("📅 {}", date.format("%B %d, %Y")));
    editor.button("Su");
    editor.button("Export...");
    editor.click("Cancel");
    assert!(!editor.app.state.show_export_range_dialog);
}

#[test]
fn overlap_warning_lines_up_with_event_sections() {
    let mut editor = Editor::new(vec2(600., 360.));
    let existing = &editor.event;
    editor.app.event_dialog_date = Some(existing.start.date_naive());
    editor.app.event_dialog_time = Some(existing.start.time());
    editor.app.show_event_dialog = true;
    let warning = editor.label_rect("⚠", None);
    let heading = editor.label_rect("Basic Information", None);
    assert!((warning.left() - heading.left()).abs() < 3.);
    assert!(warning.bottom() < heading.top());
    editor.click("Cancel");
    assert!(!editor.app.show_event_dialog);
}
