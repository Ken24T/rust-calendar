//! Derive interface colours from the same theme fields available in the editor.
//! The saved theme and its export format need no extra colour settings.
use super::CalendarTheme;
use egui::{Color32, Stroke, Visuals};

pub(crate) fn luminance(color: Color32) -> f32 {
    let rgb = egui::Rgba::from(color);
    0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b()
}

fn contrast(ink: Color32, bg: f32) -> f32 {
    let fg = luminance(ink);
    (bg.max(fg) + 0.05) / (bg.min(fg) + 0.05)
}

fn legible(ink: Color32, bg: f32) -> bool {
    contrast(ink, bg) >= 4.5
}

/// egui paints the entire rail with the inactive widget fill, even on hover.
/// Give it a visible edge without changing the fill of nearby inputs.
pub(crate) fn card_slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        let background = visuals.window_fill;
        let bg = luminance(background);
        let accent = tinted_text(visuals.selection.stroke.color, background);
        let rail = (5..10)
            .map(|step| background.lerp_to_gamma(accent, step as f32 / 10.0))
            .find(|&shade| contrast(shade, bg) >= 3.0)
            .unwrap_or(accent);
        visuals.widgets.inactive.bg_fill = rail;
        ui.add(slider)
    })
    .inner
}

/// Prefer the chosen ink when it is legible even at small text sizes.
pub(crate) fn readable(preferred: Color32, background: Color32) -> Color32 {
    let preferred = preferred.to_opaque();
    let bg = luminance(background);
    if legible(preferred, bg) {
        preferred
    } else if legible(Color32::BLACK, bg) {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// Keep the hue of a secondary label or link on a tinted surface. For a
/// low-contrast custom colour, shift only as far as needed towards black or white.
pub(crate) fn tinted_text(preferred: Color32, background: Color32) -> Color32 {
    let preferred = preferred.to_opaque();
    let fallback = readable(preferred, background);
    if preferred == fallback {
        return preferred;
    }
    let bg = luminance(background);
    for step in 1..8 {
        let ink = preferred.lerp_to_gamma(fallback, step as f32 / 8.);
        if legible(ink, bg) {
            return ink;
        }
    }
    fallback
}

impl CalendarTheme {
    pub(crate) fn menu_fill(&self) -> Color32 {
        let fill = if self.is_dark {
            self.app_background.lerp_to_gamma(self.today_border, 0.22)
        } else {
            self.today_border.lerp_to_gamma(self.text_primary, 0.48)
        };
        // Keep the band dark enough for white text, even with a pastel accent.
        tinted_text(fill, Color32::WHITE)
    }

    /// Only the top row uses the dark band. Popups keep the window palette.
    pub(crate) fn style_menu(&self, visuals: &mut Visuals) {
        let fill = self.menu_fill();
        let lighter = fill.lerp_to_gamma(Color32::WHITE, 0.14);
        let highlight = if legible(Color32::WHITE, luminance(lighter)) {
            lighter
        } else {
            fill.lerp_to_gamma(Color32::BLACK, 0.18)
        };
        visuals.override_text_color = Some(Color32::WHITE);
        visuals.widgets.hovered.weak_bg_fill = highlight;
        visuals.widgets.open.weak_bg_fill = highlight;
        visuals.widgets.active.weak_bg_fill = highlight;
    }

    pub(crate) fn panel_tint(&self) -> Color32 {
        self.app_background.lerp_to_gamma(self.today_border, 0.06)
    }

    pub(crate) fn accent_text(&self, background: Color32) -> Color32 {
        tinted_text(self.today_border, background)
    }

    pub(crate) fn on_accent(&self) -> Color32 {
        readable(
            if self.is_dark {
                self.app_background
            } else {
                Color32::WHITE
            },
            self.today_border,
        )
    }

    /// Use a solid selection only in navigation controls. In a text field
    /// egui keeps the original glyph colour when selecting a range.
    pub(crate) fn navigation_selection(&self, ui: &mut egui::Ui) {
        let visuals = ui.visuals_mut();
        visuals.selection.bg_fill = self.today_border;
        visuals.selection.stroke = Stroke::new(1.0_f32, self.on_accent());
    }

    pub(super) fn style_surfaces(&self, visuals: &mut Visuals) {
        let accent = self.today_border;
        let ink = tinted_text(self.text_primary, self.app_background);
        let button = self.app_background.lerp_to_gamma(accent, 0.09);
        let hover = self.app_background.lerp_to_gamma(accent, 0.18);
        let active = self.app_background.lerp_to_gamma(accent, 0.26);
        let edge = self.day_border.lerp_to_gamma(accent, 0.22);

        visuals.window_fill = self.app_background;
        visuals.panel_fill = self.app_background;
        visuals.window_stroke = Stroke::new(1.0_f32, edge);
        visuals.extreme_bg_color = self.day_background;
        visuals.faint_bg_color = self.panel_tint();
        visuals.hyperlink_color = self.accent_text(self.app_background);
        visuals.selection.bg_fill = active;
        visuals.selection.stroke = Stroke::new(1.5_f32, self.accent_text(active));

        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = self.day_background;
        widgets.noninteractive.bg_stroke.color = self.day_border;
        widgets.noninteractive.fg_stroke.color = ink;
        widgets.inactive.bg_fill = self.day_background;
        widgets.inactive.weak_bg_fill = button;
        widgets.inactive.bg_stroke = Stroke::new(1.0_f32, edge);
        widgets.inactive.fg_stroke.color = tinted_text(ink, button);
        for (widget, fill) in [
            (&mut widgets.hovered, hover),
            (&mut widgets.active, active),
            (&mut widgets.open, active),
        ] {
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = Stroke::new(1.0_f32, accent);
            widget.fg_stroke.color = tinted_text(ink, fill);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_egui::theme::ThemePreset;

    fn assert_readable(ink: Color32, fill: Color32) {
        assert!(contrast(ink, luminance(fill)) >= 4.5, "{ink:?} on {fill:?}");
    }

    #[test]
    fn painted_card_tracks_stand_out_without_recolouring_neighbouring_fields() {
        let ctx = egui::Context::default();
        for preset in ThemePreset::all() {
            let theme = preset.as_theme();
            theme.apply_to_context(&ctx);
            let mut width = 120.0;
            let frame = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let before = ui.visuals().widgets.inactive.bg_fill;
                    card_slider(ui, egui::Slider::new(&mut width, 60.0..=400.0));
                    assert_eq!(before, ui.visuals().widgets.inactive.bg_fill);
                });
            });
            let spacing = &ctx.style().spacing;
            let track = frame
                .shapes
                .iter()
                .find_map(|shape| {
                    let egui::Shape::Rect(r) = &shape.shape else {
                        return None;
                    };
                    ((r.rect.width() - spacing.slider_width).abs() < 1.0
                        && (r.rect.height() - spacing.slider_rail_height).abs() < 1.0)
                        .then_some(r.fill)
                })
                .expect("slider track");
            assert!(
                contrast(track, luminance(theme.app_background)) >= 3.0,
                "{preset:?}"
            );
        }
    }

    #[test]
    fn presets_keep_labels_readable_in_every_menu_and_button_state() {
        let ctx = egui::Context::default();
        for preset in ThemePreset::all() {
            let theme = preset.as_theme();
            theme.apply_to_context(&ctx);
            let mut visuals = ctx.style().visuals.clone();
            assert_eq!(visuals.panel_fill, theme.app_background);
            assert_readable(visuals.text_color(), visuals.panel_fill);
            assert_readable(theme.on_accent(), theme.today_border);
            assert_readable(theme.accent_text(theme.panel_tint()), theme.panel_tint());
            let w = &visuals.widgets;
            for button in [w.inactive, w.hovered, w.open, w.active] {
                assert_readable(button.text_color(), button.weak_bg_fill);
            }
            theme.style_menu(&mut visuals);
            assert_readable(visuals.text_color(), theme.menu_fill());
            assert_readable(visuals.text_color(), visuals.widgets.open.weak_bg_fill);
            assert_ne!(visuals.widgets.open.weak_bg_fill, theme.menu_fill());
        }
    }

    #[test]
    fn pale_custom_accent_keeps_its_fill_and_gets_readable_text() {
        let mut theme = CalendarTheme::light();
        theme.today_border = Color32::from_rgb(200, 255, 212);
        assert_eq!(theme.on_accent(), Color32::BLACK);
        assert_readable(
            theme.accent_text(theme.app_background),
            theme.app_background,
        );
        assert_readable(Color32::WHITE, theme.menu_fill());
        assert_ne!(theme.panel_tint(), CalendarTheme::light().panel_tint());
        let ink = Color32::from_rgb(20, 56, 33);
        assert_eq!(tinted_text(ink, theme.panel_tint()), ink);
    }

    #[test]
    fn navigation_selection_does_not_recolour_text_fields() {
        let ctx = egui::Context::default();
        let theme = CalendarTheme::dark();
        theme.apply_to_context(&ctx);
        let normal = ctx.style().visuals.selection;
        assert_ne!(normal.bg_fill, theme.today_border);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.horizontal(|ui| {
                    theme.navigation_selection(ui);
                    let selected = ui.visuals().selection;
                    assert_eq!(selected.bg_fill, theme.today_border);
                    assert_readable(selected.stroke.color, selected.bg_fill);
                });
                assert_eq!(ui.visuals().selection, normal);
            });
        });
    }
}
