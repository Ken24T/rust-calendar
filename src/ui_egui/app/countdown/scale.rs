//! All egui viewports share calendar zoom. Keep layout and storage in card
//! points, converting at the native window boundary and when painting. This
//! keeps text crisp and pointer hit boxes in the same units as the controls.
use super::super::{geometry::scale_rect, windowing::WindowBackend};
use super::frame::WindowFrame;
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
        frame: WindowFrame,
        target: Geometry,
    ) -> Option<Geometry> {
        let target = self.viewport(target);
        if backend == WindowBackend::X11 && frame.settling_x11(ctx, target) {
            return None;
        }
        backend
            .measure_countdown(ctx, target, self.zoom)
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
    use egui::{pos2, vec2, RawInput, Rect, ViewportCommand, ViewportId};

    #[test]
    fn x11_frame_changes_keep_live_bounds_and_discard_transient_measurements() {
        use WindowFrame::{Adjusting, CardsOnly, Normal};
        let ctx = Context::default();
        ctx.options_mut(|options| options.zoom_factor = 1.25);
        let scale = CardScale::new(&ctx, 100);
        let id = ViewportId::from_hash_of("countdown");
        let origin = pos2(-460., 2.);
        let size = vec2(148., 156.);
        let run = |frame, pos, border| {
            let mut raw = RawInput {
                viewport_id: id,
                ..Default::default()
            };
            let info = raw.viewports.entry(id).or_default();
            let bar = vec2(0., border);
            info.inner_rect = Some(Rect::from_min_size(pos + bar, size));
            info.outer_rect = Some(Rect::from_min_size(pos, size + bar));
            let mut measured = None;
            let output = ctx.run(raw, |ctx| {
                measured = scale.measure(ctx, WindowBackend::X11, frame, Geometry::default());
            });
            (measured, output.viewport_output[&id].commands.clone())
        };
        let configure = vec![
            ViewportCommand::OuterPosition(origin),
            ViewportCommand::InnerSize(size),
        ];
        assert!(run(CardsOnly, origin, 0.).1.is_empty());
        assert_eq!(run(Adjusting, origin, 0.), (None, configure.clone()));
        let stale = pos2(origin.x, -24.);
        assert_eq!(run(Adjusting, stale, 26.), (None, vec![]));
        assert_eq!(run(Normal, stale, 26.), (None, vec![]));
        let (rect, commands) = run(Normal, origin, 26.);
        assert_eq!(rect.unwrap().y, origin.y / scale.ratio);
        assert!(commands.is_empty());
        assert_eq!(run(CardsOnly, origin, 26.), (None, configure));
    }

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
                    measured = scale.measure(ctx, WindowBackend::X11, WindowFrame::Normal, target);
                });
            }
            let restored = scale_origin(measured.unwrap(), scale.zoom);
            assert!(!crate::ui_egui::app::geometry::geometry_changed(
                restored, saved
            ));
        }
    }
}
