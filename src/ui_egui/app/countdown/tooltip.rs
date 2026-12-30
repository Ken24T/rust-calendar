//! Hover details for countdown cards and hints for their menu controls.
mod placement;
#[cfg(target_os = "linux")]
pub(super) mod wayland;

use super::colors::CardColors;
use crate::services::countdown::CountdownCardState;
use chrono::{DateTime, Local};
use egui::{
    pos2, vec2, Color32, Frame, Galley, Painter, Pos2, Rect, Response, TextStyle, Ui, Vec2,
    ViewportId,
};
use std::sync::Arc;

/// An interactive tooltip area can cover the pointer in a small viewport and
/// steal the next drag or right-click. Paint only after the pointer settles.
fn hover(ui: &Ui, response: &Response) -> Option<(Painter, Pos2)> {
    let pointer = response.hover_pos()?;
    let ctx = ui.ctx();
    if ctx.is_using_pointer() || ctx.input(|i| i.pointer.any_down()) {
        return None;
    }
    let idle = ctx.input(|i| {
        i.pointer
            .time_since_last_movement()
            .min(i.time_since_last_scroll())
    });
    let remaining = ui.style().interaction.tooltip_delay - idle;
    if remaining > 0. {
        ctx.request_repaint_after_secs(remaining);
        return None;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, response.id));
    Some((painter, pointer))
}

fn placement(pointer: Pos2, size: Vec2, screen: Rect) -> Rect {
    let mut pos = pointer + vec2(8., 16.);
    if pos.y + size.y > screen.bottom() {
        pos.y = pointer.y - size.y - 8.;
    }
    pos = pos.min(screen.max - size).max(screen.min);
    Rect::from_min_size(pos, size)
}

pub(super) fn hint(ui: &Ui, response: &Response, text: impl FnOnce() -> String) {
    let Some((painter, pointer)) = hover(ui, response) else {
        return;
    };
    let screen = ui.ctx().screen_rect();
    let popup = Frame::popup(ui.style());
    let margin = popup.total_margin();
    let width = ui
        .spacing()
        .tooltip_width
        .min(screen.width() - margin.sum().x)
        .max(1.);
    let color = ui.visuals().text_color();
    let galley = painter.layout(text(), TextStyle::Body.resolve(ui.style()), color, width);
    let rect = placement(pointer, galley.size() + margin.sum(), screen);
    painter.add(popup.paint(rect));
    painter.galley((rect - margin).min, galley, color);
}

/// Galleys belong to the hovered viewport's font scale. Keep that layout
/// together when painting on a different surface.
#[derive(Clone)]
struct Callout {
    heading: Arc<Galley>,
    content: Arc<Galley>,
    title: Color32,
    title_text: Color32,
    body: Color32,
    body_text: Color32,
    radius: f32,
    pad: Vec2,
    size: Vec2,
}

impl Callout {
    fn header_height(&self) -> f32 {
        self.heading.size().y + self.pad.y * 2.
    }

    fn paint(&self, painter: &Painter, origin: Pos2, frame: Frame) {
        let rect = Rect::from_min_size(origin, self.size);
        let radius = self.radius;
        painter.add(
            frame
                .fill(self.body)
                .rounding(radius)
                .stroke((1., self.title))
                .paint(rect),
        );
        let header = Rect::from_min_max(
            rect.min,
            pos2(rect.right(), rect.top() + self.header_height()),
        );
        painter.rect_filled(
            header,
            egui::Rounding {
                nw: radius,
                ne: radius,
                ..Default::default()
            },
            self.title,
        );
        painter.rect_stroke(rect, radius, (1., self.title_text.gamma_multiply(0.55)));
        painter.galley(header.min + self.pad, self.heading.clone(), self.title_text);
        painter.galley(
            header.left_bottom() + self.pad,
            self.content.clone(),
            self.body_text,
        );
    }
}

/// Use the colours already resolved for this card, including category defaults
/// and visual warnings. Keep the callout opaque over numbers and neighbouring cards.
pub(super) fn card(
    ui: &Ui,
    response: &Response,
    card: &CountdownCardState,
    now: DateTime<Local>,
    colors: &CardColors,
) {
    let Some((painter, pointer)) = hover(ui, response) else {
        return;
    };
    let ctx = ui.ctx();
    let external =
        ctx.viewport_id() != ViewportId::ROOT && !ctx.embed_viewports() && !placement::inline(ctx);
    let title = colors.title_bg.to_opaque();
    // A lighter tint (or deeper shade) separates the details from the same
    // colour on a neighbouring card. Keep the title band an exact match.
    let body = colors.body_bg.to_opaque();
    let body = if luminance(body) > 0.18 {
        body.lerp_to_gamma(Color32::WHITE, 0.62)
    } else {
        body.lerp_to_gamma(Color32::BLACK, 0.30)
    };
    let title_text = readable(colors.title_fg, title);
    let body_text = readable(colors.days_fg, body);
    let font = TextStyle::Body.resolve(ui.style());
    let line = ui.text_style_height(&TextStyle::Body);
    let screen = if external {
        // The parent may be only as big as the countdown number. Size for
        // the display instead, with a limit for very long event descriptions.
        let monitor = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(vec2(640., 480.));
        Rect::from_min_size(Pos2::ZERO, monitor.min(vec2(34., 22.) * line))
    } else {
        ctx.screen_rect()
    };
    let compact = screen.width() < 12. * line || screen.height() < 8. * line;
    let screen = screen.shrink(if compact { 2. } else { 0.5 * line });
    let pad = if compact {
        vec2(0.36, 0.18)
    } else {
        vec2(0.7, 0.36)
    } * line;
    let width = ui
        .spacing()
        .tooltip_width
        .min(screen.width() - 2. * pad.x)
        .max(1.);

    let heading = painter.layout(
        remaining(card, now, compact),
        font.clone(),
        title_text,
        width,
    );
    let header_height = heading.size().y + 2. * pad.y;
    let mut job = egui::text::LayoutJob::simple(details(card), font, body_text, width);
    let available = screen.height() - header_height - 2. * pad.y;
    let row_height = if compact { line } else { 1.2 * line };
    job.sections[0].format.line_height = Some(row_height);
    job.wrap.max_rows = (available / row_height).floor().max(1.) as usize;
    let content = painter.layout_job(job);
    let size = vec2(
        heading.size().x.max(content.size().x),
        header_height + content.size().y,
    ) + 2. * pad;
    let callout = Callout {
        heading,
        content,
        title,
        title_text,
        body,
        body_text,
        radius: 0.4 * line,
        pad,
        size,
    };
    if external {
        placement::request(ctx, pointer, callout);
    } else {
        callout.paint(
            &painter,
            placement(pointer, size, screen).min,
            Frame::popup(ui.style()),
        );
    }
}

fn luminance(color: Color32) -> f32 {
    let rgb = egui::Rgba::from(color);
    0.2126 * rgb.r() + 0.7152 * rgb.g() + 0.0722 * rgb.b()
}

/// The card's large number may use a lower contrast than small text can tolerate.
fn readable(preferred: Color32, background: Color32) -> Color32 {
    const MIN_CONTRAST: f32 = 4.5;
    let preferred = preferred.to_opaque();
    let fg = luminance(preferred);
    let bg = luminance(background);
    if (bg.max(fg) + 0.05) / (bg.min(fg) + 0.05) >= MIN_CONTRAST {
        preferred
    } else if (bg + 0.05) / 0.05 >= MIN_CONTRAST {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

fn remaining(card: &CountdownCardState, now: DateTime<Local>, compact: bool) -> String {
    let seconds = card.start_at.signed_duration_since(now).num_seconds();
    let days = seconds / 86400;
    let hours = (seconds / 3600) % 24;
    let minutes = (seconds / 60) % 60;
    if seconds <= 0 {
        return "⏱ Event has started!".into();
    }
    let suffix = if compact { "" } else { " remaining" };
    if days > 0 {
        format!("⏱ {days}d {hours:02}h {minutes:02}m{suffix}")
    } else if hours > 0 {
        format!("⏱ {hours:02}h {minutes:02}m{suffix}")
    } else {
        format!("⏱ {minutes:02}m{suffix}")
    }
}

fn details(card: &CountdownCardState) -> String {
    let mut lines = Vec::new();
    if let (Some(start), Some(end)) = (card.event_start, card.event_end) {
        let end_format = if start.date_naive() == end.date_naive() {
            "%H:%M"
        } else {
            "%d %b %Y %H:%M"
        };
        lines.push(format!(
            "📅 {} - {}",
            start.format("%d %b %Y %H:%M"),
            end.format(end_format)
        ));
    }
    lines.push(format!(
        "🎯 Target: {}",
        card.start_at.format("%d %b %Y %H:%M")
    ));
    if let Some(note) = card
        .comment
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        lines.push(format!("📝 {note}"));
    }
    lines.join("\n")
}

#[test]
fn callout_preserves_readable_colours_and_corrects_low_contrast() {
    let navy = Color32::from_rgb(13, 38, 100);
    let green = Color32::from_rgb(152, 255, 94);
    assert_eq!(readable(navy, green), navy);
    assert_eq!(readable(green, navy), green);
    assert_eq!(readable(navy, navy), Color32::WHITE);
    assert_eq!(readable(Color32::WHITE, green), Color32::BLACK);
}
