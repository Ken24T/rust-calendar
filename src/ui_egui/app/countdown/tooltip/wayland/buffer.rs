//! A wl_shm buffer for the attached surface. Read glyphs from the same atlas
//! as the hovered card so fonts, icon fallbacks and line breaks match egui.
use super::Request;
use egui::{pos2, vec2, Color32, Galley, Rect, Vec2};
use std::io::Write;

pub(super) fn draw(request: &Request, width: i32, height: i32) -> Option<std::fs::File> {
    let callout = &request.callout;
    let scale = request.scale;
    let inset = Vec2::splat(super::INSET) * scale;
    let radius = callout.radius * scale;
    let rect = Rect::from_min_size(inset.to_pos2(), callout.size * scale);
    let core = rect.shrink(radius);
    let split = inset.y + callout.header_height() * scale;
    let rim = callout.title.lerp_to_gamma(callout.title_text, 0.45);
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            // Signed distance to the edge gives a one-pixel antialiased rim.
            let point = pos2(x as f32 + 0.5, y as f32 + 0.5);
            let fill = if point.y < split {
                callout.title
            } else {
                callout.body
            };
            if core.contains(point) {
                let [r, g, b, a] = fill.to_array();
                bytes.extend_from_slice(&u32::from_be_bytes([a, r, g, b]).to_ne_bytes());
                continue;
            }
            let edge = core.distance_to_pos(point) - radius;
            let color = fill.lerp_to_gamma(rim, (edge + scale).clamp(0., 1.));
            let alpha = (0.5 - edge).clamp(0., 1.);
            let shadow = 0.22 * (1. - edge / (super::INSET * scale)).clamp(0., 1.);
            let [r, g, b, a] = Color32::from_black_alpha((255. * shadow) as u8)
                .lerp_to_gamma(color, alpha)
                .to_array();
            bytes.extend_from_slice(&u32::from_be_bytes([a, r, g, b]).to_ne_bytes());
        }
    }
    let atlas = request.atlas.lock();
    let image = atlas.image();
    let mut draw_text = |galley: &Galley, offset: Vec2, ink: Color32| {
        for glyph in galley.rows.iter().flat_map(|row| &row.glyphs) {
            let uv = glyph.uv_rect;
            let start = (glyph.pos + uv.offset + offset) * scale + inset;
            for ty in uv.min[1]..uv.max[1] {
                let y = start.y.round() as i32 + i32::from(ty - uv.min[1]);
                if !(0..height).contains(&y) {
                    continue;
                }
                for tx in uv.min[0]..uv.max[0] {
                    let x = start.x.round() as i32 + i32::from(tx - uv.min[0]);
                    if !(0..width).contains(&x) {
                        continue;
                    }
                    let texel = usize::from(ty) * image.width() + usize::from(tx);
                    let Some(&coverage) = image.pixels.get(texel) else {
                        continue;
                    };
                    if coverage == 0. {
                        continue;
                    }
                    let pos = ((y * width + x) * 4) as usize;
                    let px = &mut bytes[pos..pos + 4];
                    let [_, r, g, b] =
                        u32::from_ne_bytes([px[0], px[1], px[2], px[3]]).to_be_bytes();
                    let [r, g, b, _] = Color32::from_rgb(r, g, b)
                        .lerp_to_gamma(ink, coverage.powf(0.55))
                        .to_array();
                    px.copy_from_slice(&u32::from_be_bytes([255, r, g, b]).to_ne_bytes());
                }
            }
        }
    };
    draw_text(&callout.heading, callout.pad, callout.title_text);
    draw_text(
        &callout.content,
        callout.pad + vec2(0., callout.header_height()),
        callout.body_text,
    );
    drop(atlas);
    let mut file = tempfile::tempfile().ok()?;
    file.write_all(&bytes).ok()?;
    Some(file)
}
