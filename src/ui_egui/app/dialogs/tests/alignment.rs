//! Check painted controls, including clipping and egui's implicit item gaps.
use super::*;
use chrono::{Datelike, NaiveDate};

/// A form label can sit beside a control, inside a button, or after a checkbox.
/// Ignore decorations in the list on the left of a two-column editor.
fn controls(editor: &mut Editor, label: &str) -> Vec<Rect> {
    let text = editor.label_rect(label, None);
    let screen = Rect::from_min_size(Pos2::ZERO, editor.size);
    let mut rects: Vec<_> = editor
        .frame(vec![])
        .shapes
        .into_iter()
        .filter_map(|shape| {
            let egui::Shape::Rect(r) = shape.shape else {
                return None;
            };
            let rect = r.rect;
            let on_row = (rect.center().y - text.center().y).abs() < 4.;
            let after_label = !label.ends_with(':') || rect.left() >= text.right();
            (on_row && after_label && shape.clip_rect.intersect(screen).contains_rect(rect))
                .then_some(rect)
        })
        .collect();
    rects.sort_by(|a, b| a.left().total_cmp(&b.left()));
    rects.dedup();
    assert!(
        !rects.is_empty(),
        "No visible control on {label} at {text:?}"
    );
    rects
}

fn aligned(actual: f32, expected: f32, label: &str) {
    assert!(
        (actual - expected).abs() < 1.,
        "{label} at {actual}, expected {expected}"
    );
}

fn check_sliders(editor: &mut Editor, name: Rect, labels: &[&str]) {
    let mut value_x = None;
    for label in labels {
        let row = controls(editor, label);
        let [rail, value] = row.as_slice() else {
            panic!("Missing slider or editable value for {label}: {row:?}");
        };
        aligned(rail.left(), name.left(), label);
        aligned(value.left(), *value_x.get_or_insert(value.left()), label);
        aligned(value.right(), name.right(), label);
    }
}

#[test]
fn card_fields_share_both_edges_when_editing_and_resizing() {
    let mut editor = Editor::new(vec2(1150., 920.));
    editor.app.state.countdown_template_manager_state.open();
    for edit in [false, true] {
        if edit {
            editor.click("Default");
            let state = &mut editor.app.state.countdown_template_manager_state;
            assert!(state.editing_template_id.is_some());
            state.visuals.days_font_size = 200.;
            editor.size = vec2(510., 640.);
        }
        let name = controls(&mut editor, "Name:")[0];
        for label in ["Title BG:", "Title Text:", "Body BG:", "Days Text:"] {
            aligned(controls(&mut editor, label)[0].left(), name.left(), label);
        }
        check_sliders(
            &mut editor,
            name,
            &["Title size:", "Days size:", "Width:", "Height:"],
        );
    }
}

#[test]
fn category_presets_share_their_fields_column() {
    let mut editor = Editor::new(vec2(1150., 920.));
    editor.app.state.category_manager_state.open();
    for size in [editor.size, vec2(488., 560.)] {
        editor.size = size;
        let name = controls(&mut editor, "Name:")[0];
        for label in ["Color:", "Icon:", "Presets:"] {
            aligned(controls(&mut editor, label)[0].left(), name.left(), label);
        }
        let first_icon = editor.button("💼");
        let last_icon = editor.button("✈");
        if size.x < 500. {
            assert!(last_icon.y > first_icon.y);
            assert!(last_icon.x >= name.left());
        }
    }
}

#[test]
fn expanded_card_defaults_line_up_with_category_name() {
    let mut editor = Editor::new(vec2(1150., 920.));
    editor.app.state.countdown_category_manager_state.open();
    editor.click("General");
    editor.click("▶ Card Defaults");
    let name = controls(&mut editor, "Name:")[0];
    for label in ["Order:", "Template:"] {
        aligned(controls(&mut editor, label)[0].left(), name.left(), label);
    }
    check_sliders(&mut editor, name, &["Width:", "Height:"]);
    editor.click("— Global defaults —");
    editor.click("Default");
    let background = controls(&mut editor, "Title BG:");
    let text = controls(&mut editor, "Title FG:");
    assert_eq!(background.len(), 2);
    assert_eq!(text.len(), 2);
    aligned(background[0].left(), name.left(), "Preview");
    for (bg, fg) in background.iter().zip(text) {
        aligned(bg.left(), fg.left(), "Preview");
    }
}

#[test]
fn event_shortcuts_checkboxes_and_actions_align_with_fields() {
    let mut editor = Editor::new(vec2(1150., 920.));
    editor.app.show_event_dialog = true;
    let title = controls(&mut editor, "Title:")[0];
    for label in [
        "Create countdown card after saving",
        "Same day",
        "All-day event",
        "Start time:",
        "Repeat this event",
        "Save",
    ] {
        aligned(controls(&mut editor, label)[0].left(), title.left(), label);
    }
}

#[test]
fn event_date_picker_opens_under_the_input_and_updates_the_end_date() {
    let mut editor = Editor::new(vec2(1150., 920.));
    let start = Local::now().date_naive() + Duration::days(12);
    editor.app.event_dialog_date = Some(start);
    editor.app.show_event_dialog = true;
    let field = controls(&mut editor, "Title:")[0];
    let date_text = format!("📅 {}", start.format("%B %d, %Y"));
    let y = editor.button("Start date:").y;
    let start_button = editor.button_on_row(&date_text, Some(y));
    editor.click_at(start_button);
    aligned(
        controls(&mut editor, "◀◀")[0].left(),
        field.left(),
        "Start picker",
    );
    editor.click("▶");
    editor.click("15");
    let state = editor.app.event_dialog_state.as_ref().unwrap();
    let next = start + chrono::Months::new(1);
    assert_eq!(state.date, next.with_day(15).unwrap());
    assert_eq!(state.end_date, state.date);
}

#[test]
fn settings_checkboxes_and_dropdowns_follow_the_same_column() {
    let mut editor = Editor::new(vec2(1150., 920.));
    editor.app.show_settings_dialog = true;
    let day = controls(&mut editor, "First day of week:")[0];
    for label in ["Date format:", "Default Event Start Time:", "Default view:"] {
        let field = controls(&mut editor, label)[0];
        aligned(field.left(), day.left(), label);
        aligned(field.right(), day.right(), label);
    }
    for label in ["Show Sidebar", "Use system theme", "Show ribbon"] {
        aligned(controls(&mut editor, label)[0].left(), day.left(), label);
    }
    let nested = controls(&mut editor, "Position on right side")[0];
    aligned(
        nested.left(),
        editor.label_rect("Show Sidebar", None).left(),
        "Sidebar option",
    );
}

#[test]
fn export_picker_centres_dates_and_respects_the_start_date() {
    let mut editor = Editor::new(vec2(850., 720.));
    editor.app.state.show_export_range_dialog = true;
    let date = |d| NaiveDate::from_ymd_opt(2027, 12, d).unwrap();
    editor.app.state.export_dialog_state.start_date = date(12);
    editor.app.state.export_dialog_state.end_date = date(20);
    editor.click("📅 December 20, 2027");
    let thursday = editor.button("Th");
    for day in ["9", "16", "23", "30"] {
        aligned(editor.button(day).x, thursday.x, day);
    }
    let arrows = controls(&mut editor, "◀◀")[0];
    let shortcuts = controls(&mut editor, "Quick select:")[0];
    aligned(arrows.left(), shortcuts.left(), "Date picker");
    editor.click("10");
    assert_eq!(editor.app.state.export_dialog_state.end_date, date(20));
    editor.click("16");
    assert_eq!(editor.app.state.export_dialog_state.end_date, date(16));
}

#[test]
fn clear_and_close_align_on_the_right_of_search_results() {
    let mut editor = Editor::new(vec2(880., 680.));
    editor.app.state.show_search_dialog = true;
    editor.app.state.search_dialog_state.query = "Original".into();
    let clear = controls(&mut editor, "Clear");
    let close = controls(&mut editor, "Close");
    let clear = clear.last().unwrap();
    aligned(clear.left(), close[0].left(), "Clear");
    aligned(clear.right(), close[0].right(), "Clear");
    editor.click("Clear");
    assert!(editor.app.state.search_dialog_state.query.is_empty());
}
