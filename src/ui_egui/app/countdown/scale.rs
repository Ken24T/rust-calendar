//! All egui viewports share calendar zoom. Keep layout and storage in card
//! points, converting at the native window boundary and when painting. This
//! keeps text crisp and pointer hit boxes in the same units as the controls.
use super::super::{geometry::scale_rect, windowing::WindowBackend};
use crate::services::countdown::CountdownCardGeometry as Geometry;
use egui::{Context, Ui};

#[derive(Clone, Copy)]
pub(super) struct CardScale {
    /// Desktop points per card point.
    pub zoom: f32,
    /// egui points per card point.
    pub ratio: f32,
}

impl CardScale {
    pub fn new(ctx: &Context, percent: u16) -> Self {
        let zoom = f32::from(percent) / 100.0;
        Self {
            zoom,
            ratio: zoom / ctx.zoom_factor(),
        }
    }

    pub fn viewport(self, card: Geometry) -> Geometry {
        scale_rect(card, self.ratio)
    }

    pub fn measure(
        self,
        ctx: &Context,
        backend: WindowBackend,
        target: Geometry,
    ) -> Option<Geometry> {
        backend
            .measure_countdown(ctx, self.viewport(target), self.zoom)
            .map(|rect| scale_rect(rect, self.ratio.recip()))
    }

    pub fn style(self, ui: &mut Ui) {
        if self.ratio == 1.0 {
            return;
        }
        let style = ui.style_mut();
        for font in style.text_styles.values_mut() {
            font.size *= self.ratio;
        }
        style.spacing.item_spacing *= self.ratio;
        style.spacing.interact_size *= self.ratio;
        style.spacing.button_padding *= self.ratio;
        style.spacing.icon_width *= self.ratio;
        style.spacing.icon_width_inner *= self.ratio;
        style.spacing.icon_spacing *= self.ratio;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_egui::app::geometry::scale_origin;
    use egui::{pos2, vec2, RawInput, Rect, ViewportId};

    #[test]
    fn position_ignores_both_zooms_and_only_card_zoom_changes_desktop_dimensions() {
        let saved = Geometry {
            x: -800.,
            y: 72.,
            width: 240.,
            height: 180.,
        };
        let ctx = Context::default();
        for (calendar, cards) in [(1.5, 100), (1.25, 100), (1.25, 150), (0.8, 150), (1.5, 80)] {
            ctx.options_mut(|options| options.zoom_factor = calendar);
            let scale = CardScale::new(&ctx, cards);
            let target = scale_origin(saved, scale.zoom.recip());
            let viewport = scale.viewport(target);
            let origin = vec2(viewport.x, viewport.y) * calendar;
            assert!((origin - vec2(saved.x, saved.y)).length() < 0.001);
            let size = vec2(viewport.width, viewport.height);
            assert!((size * calendar - vec2(240., 180.) * scale.zoom).length() < 0.001);

            let mut measured = None;
            for _ in 0..5 {
                let mut raw = RawInput::default();
                let info = raw.viewports.get_mut(&ViewportId::ROOT).unwrap();
                info.native_pixels_per_point = Some(1.25);
                info.inner_rect = Some(Rect::from_min_size(pos2(viewport.x, viewport.y), size));
                let _ = ctx.run(raw, |ctx| {
                    measured = scale.measure(ctx, WindowBackend::X11, target);
                });
            }
            let restored = scale_origin(measured.unwrap(), scale.zoom);
            assert!(!crate::ui_egui::app::geometry::geometry_changed(
                restored, saved
            ));
        }
    }
}
