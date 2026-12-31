//! The whole tile is a target, including its swatch. Draw it in the
//! candidate's own colours so hover previews never change the other tiles.
use super::ThemeDialogAction;
use crate::models::theme::{ColourFamily, ThemePreset};
use crate::ui_egui::theme::tinted_text;
use egui::{pos2, vec2, Align2, Response, Sense, Stroke, TextStyle, Ui, WidgetInfo, WidgetType};

fn tile(ui: &mut Ui, width: f32, preset: ThemePreset, selected: bool) -> Response {
    let height = ui.text_style_height(&TextStyle::Button) + 13.;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(
            WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            preset.name(),
        )
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let theme = preset.as_theme();
    let highlight = response.hovered() || response.has_focus();
    let fill = if selected || highlight {
        theme.today_background
    } else {
        theme.app_background
    };
    let edge = if selected || highlight {
        Stroke::new(if selected { 2.0_f32 } else { 1.0_f32 }, theme.today_border)
    } else {
        Stroke::new(1.0_f32, theme.day_border)
    };
    let painter = ui.painter_at(rect);
    painter.rect(rect, 5., fill, edge);
    let y = rect.center().y;
    let ink = tinted_text(theme.text_primary, fill);
    painter.circle_filled(pos2(rect.left() + 15., y), 6., theme.today_border);
    let font = TextStyle::Button.resolve(ui.style());
    painter.text(
        pos2(rect.left() + 29., y),
        Align2::LEFT_CENTER,
        preset.name(),
        font,
        ink,
    );
    if selected {
        let x = rect.right() - 15.;
        let stroke = Stroke::new(2.0_f32, ink);
        painter.line_segment([pos2(x - 5., y), pos2(x - 1., y + 4.)], stroke);
        painter.line_segment([pos2(x - 1., y + 4.), pos2(x + 6., y - 4.)], stroke);
    }
    response
}

fn grid(
    ui: &mut Ui,
    pairs: impl Iterator<Item = [ThemePreset; 2]>,
    current: &str,
    preview: Option<&str>,
    allow_preview: bool,
) -> ThemeDialogAction {
    let mut action = ThemeDialogAction::None;
    let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
    for pair in pairs {
        ui.horizontal(|ui| {
            for preset in pair {
                let name = preset.name();
                let selected = current.eq_ignore_ascii_case(name);
                let response = tile(ui, width, preset, selected);
                if response.clicked() {
                    action = ThemeDialogAction::ApplyTheme(name.to_owned());
                } else if allow_preview
                    && response.hovered()
                    && preview != Some(name)
                    && (!selected || preview.is_some())
                {
                    action = ThemeDialogAction::PreviewTheme(name.to_owned());
                }
            }
        });
    }
    action
}

pub(super) fn picker(ui: &mut Ui, current: &str, preview: Option<&str>) -> ThemeDialogAction {
    ui.spacing_mut().item_spacing.y = 5.;
    let colours = grid(
        ui,
        ColourFamily::ALL.into_iter().map(ColourFamily::pair),
        current,
        preview,
        true,
    );
    ui.add_space(5.);
    ui.strong("Classic presets");
    let classic = grid(
        ui,
        ThemePreset::CLASSIC_ROWS.into_iter(),
        current,
        preview,
        true,
    );
    if matches!(colours, ThemeDialogAction::None) {
        classic
    } else {
        colours
    }
}

pub(crate) fn colour_menu(ui: &mut Ui, current: &str) -> Option<String> {
    let mut clicked = None;
    ui.menu_button("Colour themes", |ui| {
        ui.set_width(318.);
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().screen_rect().height() - 56.).max(80.))
            .show(ui, |ui| {
                if let ThemeDialogAction::ApplyTheme(name) = grid(
                    ui,
                    ColourFamily::ALL.into_iter().map(ColourFamily::pair),
                    current,
                    None,
                    false,
                ) {
                    clicked = Some(name);
                    ui.close_menu();
                }
            });
    });
    clicked
}
