//! Place details outside the entire countdown window, including its frame.
#[cfg(test)]
mod tests;

use super::Callout;
use crate::ui_egui::app::{displays::Displays, CalendarApp};
use egui::{pos2, vec2, Context, Frame, Pos2, Rect, Vec2, ViewportId};

/// Immediate viewports share one context. Each frame, the hovered card
/// posts details and the root takes them after all children have painted.
#[derive(Clone, Default)]
struct Hover {
    request: Option<Request>,
    inline_owner: Option<ViewportId>,
    used_inline: bool,
}

impl Hover {
    fn inline(&mut self, owner: ViewportId) -> bool {
        self.used_inline = self.inline_owner == Some(owner);
        self.used_inline
    }

    fn finish_frame(&mut self) -> Option<Request> {
        // Retry native placement on the next hover, even on the same card.
        if !std::mem::take(&mut self.used_inline) {
            self.inline_owner = None;
        }
        self.request.take()
    }
}

fn hover<R>(ctx: &Context, f: impl FnOnce(&mut Hover) -> R) -> R {
    let id = egui::Id::new("countdown_callout");
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Hover>(id)))
}

pub(super) fn inline(ctx: &Context) -> bool {
    let owner = ctx.viewport_id();
    hover(ctx, |state| state.inline(owner))
}

#[derive(Clone)]
pub(super) struct Request {
    pub callout: Callout,
    pub pointer: Pos2,
    pub owner: ViewportId,
    pub scale: f32,
    #[cfg(target_os = "linux")]
    pub atlas: std::sync::Arc<egui::epaint::mutex::Mutex<egui::epaint::TextureAtlas>>,
    #[cfg(target_os = "linux")]
    pub client_size: Vec2,
    outer: Option<Rect>,
    inner: Option<Rect>,
    monitor: Option<Vec2>,
}

pub(super) fn request(ctx: &Context, pointer: Pos2, callout: Callout) {
    let owner = ctx.viewport_id();
    #[cfg(target_os = "linux")]
    let atlas = ctx.fonts(|fonts| fonts.texture_atlas());
    let request = ctx.input(|i| Request {
        #[cfg(target_os = "linux")]
        atlas,
        #[cfg(target_os = "linux")]
        client_size: i.screen_rect.size(),
        callout,
        pointer,
        owner,
        scale: i.pixels_per_point(),
        outer: i.viewport().outer_rect,
        inner: i.viewport().inner_rect,
        monitor: i.viewport().monitor_size,
    });
    hover(ctx, |state| state.request = Some(request));
}

impl CalendarApp {
    pub(in crate::ui_egui::app) fn present_callout(
        &mut self,
        ctx: &Context,
        _frame: &eframe::Frame,
    ) {
        let request = hover(ctx, Hover::finish_frame);
        // A Wayland toplevel can steal keyboard focus even if it requests
        // no activation. Only use the attached surface on that backend.
        #[cfg(target_os = "linux")]
        let wayland = self.window_backend == crate::ui_egui::app::windowing::WindowBackend::Wayland;
        #[cfg(not(target_os = "linux"))]
        let wayland = false;
        #[cfg(target_os = "linux")]
        if wayland {
            let host = &mut self.countdown_ui.callout;
            if self.cinnamon.is_some() && request.is_some() && host.is_none() {
                *host = super::wayland::Host::new(_frame);
            }
            if let Some(host) = host {
                if host.update(ctx, request.as_ref()).is_some() {
                    return;
                }
            }
        }
        let Some(request) = request else { return };
        if wayland || request.viewport(ctx, &self.state.displays).is_none() {
            hover(ctx, |state| state.inline_owner = Some(request.owner));
            ctx.request_repaint();
        }
    }
}

impl Request {
    fn viewport(&self, ctx: &Context, displays: &Displays) -> Option<()> {
        let outer = self.outer.or(self.inner)?;
        let pointer = self.inner.unwrap_or(outer).min + self.pointer.to_vec2();
        let area = displays
            .monitors()
            .iter()
            .map(|m| Rect::from_min_size(pos2(m.x, m.y), vec2(m.width, m.height)) / self.scale)
            .find(|r| r.contains(pointer))
            .or_else(|| self.monitor.map(|s| Rect::from_min_size(Pos2::ZERO, s)))?;
        let id = ViewportId::from_hash_of(("countdown_details", self.owner));
        let zoom = ctx.zoom_factor();
        let others: Vec<_> = ctx.input(|i| {
            i.raw
                .viewports
                .iter()
                .filter_map(|(&other, v)| {
                    if other == id || other == self.owner || v.minimized == Some(true) {
                        return None;
                    }
                    let scale = v.native_pixels_per_point? * zoom / self.scale;
                    Some(v.outer_rect? * scale)
                })
                .collect()
        });
        let size = (self.callout.size + Vec2::splat(4.)).ceil();
        let pos = outside(outer, area, &others, pointer, size, 8.)?;
        let builder = egui::ViewportBuilder::default()
            .with_title("Countdown details")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_active(false)
            .with_mouse_passthrough(true)
            .with_taskbar(false)
            .with_always_on_top()
            .with_window_type(egui::X11WindowType::Tooltip)
            .with_position(pos)
            .with_inner_size(size);
        ctx.show_viewport_immediate(id, builder, |child, class| {
            if class == egui::ViewportClass::Embedded {
                return None;
            }
            self.callout.paint(
                &child.layer_painter(egui::LayerId::background()),
                pos2(2., 2.),
                Frame::none(),
            );
            Some(())
        })
    }
}

/// All arguments use the same coordinate system, including negative origins.
/// Prefer the closer edge, avoiding nearby windows wherever there is room.
pub(super) fn outside(
    owner: Rect,
    area: Rect,
    others: &[Rect],
    pointer: Pos2,
    size: Vec2,
    gap: f32,
) -> Option<Pos2> {
    if !area.is_finite()
        || !owner.is_finite()
        || !pointer.is_finite()
        || !size.is_finite()
        || size.min_elem() <= 0.
        || size.x > area.width()
        || size.y > area.height()
    {
        return None;
    }
    let start = (pointer - size * 0.5).min(area.max - size).max(area.min);
    let choices = [
        pos2(owner.right() + gap, start.y),
        pos2(owner.left() - gap - size.x, start.y),
        pos2(start.x, owner.bottom() + gap),
        pos2(start.x, owner.top() - gap - size.y),
    ];
    choices
        .into_iter()
        .map(|p| Rect::from_min_size(p, size))
        .filter(|r| area.contains_rect(*r))
        .min_by(|a, b| {
            let overlap = |r: &Rect| {
                others
                    .iter()
                    .map(|w| {
                        let clipped = r.intersect(*w);
                        if clipped.is_positive() {
                            clipped.area()
                        } else {
                            0.
                        }
                    })
                    .sum::<f32>()
            };
            overlap(a).total_cmp(&overlap(b)).then_with(|| {
                a.distance_to_pos(pointer)
                    .total_cmp(&b.distance_to_pos(pointer))
            })
        })
        .map(|r| r.min)
}
