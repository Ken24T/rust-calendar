//! Cinnamon reports frame origins in desktop coordinates. The Wayland client
//! still owns its content size. Never pass titles or other user text to Eval.
use gtk::{gio, glib::variant::ToVariant};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Window {
    pub seq: u32,
    pub title: String,
    pub frame: [i32; 4],
    pub content: [i32; 2],
    pub fixed: bool,
    pub minimized: bool,
}

#[derive(Deserialize)]
pub(super) struct Desktop {
    pub windows: Vec<Window>,
    pub areas: Vec<[i32; 4]>,
}

fn evaluate(script: &str) -> Option<String> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let (ok, result) = bus
        .call_sync(
            Some("org.Cinnamon"),
            "/org/Cinnamon",
            "org.Cinnamon",
            "Eval",
            Some(&(script,).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            150,
            gio::Cancellable::NONE,
        )
        .ok()?
        .get::<(bool, String)>()?;
    ok.then_some(result)
}

// Check ownership again when moving. A window may have disappeared between calls.
fn own_windows() -> String {
    format!(
        "global.get_window_actors().map(a=>a.get_meta_window()).filter(\
        w=>w.get_pid()==={} && w.get_wm_class()==='rust-calendar' && \
        w.get_client_type()===imports.gi.Meta.WindowClientType.WAYLAND)",
        std::process::id()
    )
}

pub(super) fn read() -> Option<Desktop> {
    let script = format!(
        r#"(()=>{{
        const own = {};
        if (!own.length) return null;
        const rect = r => [r.x, r.y, r.width, r.height];
        const areas = Array.from({{length:global.display.get_n_monitors()}},
            (_, i) => rect(own[0].get_work_area_for_monitor(i)));
        const size = r => [r.width, r.height];
        const windows = own.map(w => ({{
            seq:w.get_stable_sequence(), title:w.get_title() || '',
            frame:rect(w.get_frame_rect()), content:size(w.get_buffer_rect()),
            minimized:w.minimized,
            fixed:!!(w.get_maximized() || w.is_fullscreen())
        }}));
        return {{windows, areas}};
    }})()"#,
        own_windows()
    );
    let mut desktop: Desktop = serde_json::from_str(&evaluate(&script)?).ok()?;
    // Stacking order changes on focus. The stable sequence is creation order.
    desktop.windows.sort_unstable_by_key(|window| window.seq);
    Some(desktop)
}

pub(super) fn move_windows(moves: &[(u32, i32, i32)]) -> Vec<u32> {
    let Ok(points) = serde_json::to_string(moves) else {
        return Vec::new();
    };
    // One request for the whole layout. Move without focusing, changing the
    // size or bringing a minimised calendar back to the foreground.
    let script = format!(
        r#"(()=>{{
        const own = {}, confirmed = [];
        for (const [seq, x, y] of {points}) {{
            const w = own.find(w=>w.get_stable_sequence()===seq);
            if (!w || w.get_maximized() || w.is_fullscreen()) continue;
            w.move_frame(false, x, y);
            const frame = w.get_frame_rect();
            if (frame.x === x && frame.y === y) confirmed.push(seq);
        }}
        return confirmed;
    }})()"#,
        own_windows()
    );
    evaluate(&script)
        .and_then(|result| serde_json::from_str(&result).ok())
        .unwrap_or_default()
}

/// Frames and work areas in Cinnamon logical pixels, relative to the
/// hovered client's surface (below any client-side decorations).
pub(in crate::ui_egui::app) fn callout_bounds() -> Option<(egui::Rect, egui::Rect, Vec<egui::Rect>)>
{
    let script = format!(
        r#"(()=>{{
        const [x,y]=global.get_pointer();
        const own={}.filter(w=>!w.minimized && w.showing_on_its_workspace());
        const w=own.reverse().find(w=>{{
            const b=w.get_buffer_rect();
            return x>=b.x && x<b.x+b.width && y>=b.y && y<b.y+b.height;
        }});
        if (!w) return null;
        const b=w.get_buffer_rect(), rect=r=>[r.x-b.x,r.y-b.y,r.width,r.height];
        return [rect(w.get_frame_rect()),rect(w.get_work_area_for_monitor(w.get_monitor())),
                own.filter(o=>o!==w).map(o=>rect(o.get_frame_rect()))];
    }})()"#,
        own_windows()
    );
    let (frame, area, others): ([i32; 4], [i32; 4], Vec<[i32; 4]>) =
        serde_json::from_str(&evaluate(&script)?).ok()?;
    let rect = |[x, y, w, h]: [i32; 4]| {
        egui::Rect::from_min_size(
            egui::pos2(x as f32, y as f32),
            egui::vec2(w as f32, h as f32),
        )
    };
    Some((
        rect(frame),
        rect(area),
        others.into_iter().map(rect).collect(),
    ))
}
