//! Shared countdown colours and visual warning timing for every card layout.
use crate::services::countdown::{
    CountdownCardState, CountdownCardVisuals, CountdownNotificationConfig, CountdownWarningState,
    RgbaColor,
};
use chrono::{DateTime, Local};
use egui::{Color32, Context, Stroke, ViewportId};
use std::time::Duration;

const START_PULSE: chrono::Duration = chrono::Duration::seconds(10);
const PULSE_FRAME: Duration = Duration::from_millis(100);

pub(super) struct CardColors {
    pub title_bg: Color32,
    pub title_fg: Color32,
    pub body_bg: Color32,
    pub days_fg: Color32,
    pub stroke: Stroke,
}

impl CardColors {
    pub fn for_card(
        ctx: &Context,
        card: &CountdownCardState,
        defaults: &CountdownCardVisuals,
        now: DateTime<Local>,
        notifications: &CountdownNotificationConfig,
    ) -> Self {
        let v = &card.visuals;
        let mut colors = Self {
            title_bg: resolve(
                v.title_bg_color,
                defaults.title_bg_color,
                v.use_default_title_bg,
            ),
            title_fg: resolve(
                v.title_fg_color,
                defaults.title_fg_color,
                v.use_default_title_fg,
            ),
            body_bg: resolve(
                v.body_bg_color,
                defaults.body_bg_color,
                v.use_default_body_bg,
            ),
            days_fg: resolve(
                v.days_fg_color,
                defaults.days_fg_color,
                v.use_default_days_fg,
            ),
            stroke: Stroke::new(1.0_f32, Color32::from_gray(40)),
        };
        if !notifications.enabled || !notifications.use_visual_warnings {
            return colors;
        }

        match card.warning_state(now, &notifications.warning_thresholds) {
            CountdownWarningState::Normal => {}
            CountdownWarningState::Approaching => {
                colors.stroke = Stroke::new(2.0_f32, Color32::from_rgb(255, 200, 0));
            }
            CountdownWarningState::Imminent => {
                colors.body_bg = Color32::from_rgb(255, 165, 0);
                colors.days_fg = Color32::from_rgb(139, 69, 0);
                colors.stroke = Stroke::new(3.0_f32, Color32::from_rgb(255, 140, 0));
            }
            CountdownWarningState::Critical => {
                let alpha = 255 - pulse(ctx, 2.0) / 2;
                colors.body_bg = Color32::from_rgba_unmultiplied(255, 100, 100, alpha);
                colors.days_fg = Color32::from_rgb(139, 0, 0);
                colors.stroke = Stroke::new(4.0_f32, Color32::from_rgb(200, 0, 0));
            }
            CountdownWarningState::Starting => {
                // A retained card stays in Starting indefinitely. Use its target
                // time so reopening a window or waking from sleep cannot restart it.
                let alpha = if now - card.start_at < START_PULSE {
                    255 - pulse(ctx, 3.0) / 3
                } else {
                    255
                };
                colors.body_bg = Color32::from_rgba_unmultiplied(0, 255, 100, alpha);
                colors.days_fg = Color32::from_rgb(0, 100, 0);
                colors.stroke = Stroke::new(5.0_f32, Color32::from_rgb(0, 200, 0));
            }
        }
        colors
    }
}

fn pulse(ctx: &Context, hz: f64) -> u8 {
    // Immediate viewports redraw together. Schedule one wakeup on the parent
    // so several warnings share it. Static cards use the normal calendar tick.
    ctx.request_repaint_after_for(PULSE_FRAME, ViewportId::ROOT);
    let phase = ctx.input(|input| (input.time * hz).fract());
    (phase * 255.0) as u8
}

fn resolve(value: RgbaColor, default: RgbaColor, use_default: bool) -> Color32 {
    rgba_to_color32(if use_default { default } else { value })
}

pub(super) fn rgba_to_color32(color: RgbaColor) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

pub(super) fn color32_to_rgba(color: egui::Color32) -> RgbaColor {
    RgbaColor {
        r: color.r(),
        g: color.g(),
        b: color.b(),
        a: color.a(),
    }
}
