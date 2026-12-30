use super::{event_is_past, event_rendering::parse_color};
use crate::models::event::Event;
use crate::ui_egui::theme::{tinted_text, CalendarTheme};
use chrono::{DateTime, Local};
use egui::Color32;

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Colours shared by all-day ribbons and Month event bars.
pub(super) struct EventPalette {
    pub background: Color32,
    pub text: Color32,
    pub is_past: bool,
}

impl EventPalette {
    pub fn for_event(event: &Event, now: DateTime<Local>) -> Self {
        let is_past = event_is_past(event, now);
        let base = event
            .color
            .as_deref()
            .and_then(parse_color)
            .unwrap_or(Color32::from_rgb(100, 150, 200));
        if is_past {
            Self {
                background: Color32::from_rgba_unmultiplied(
                    (base.r() as f32 * 0.4) as u8,
                    (base.g() as f32 * 0.4) as u8,
                    (base.b() as f32 * 0.4) as u8,
                    140,
                ),
                text: Color32::from_white_alpha(150),
                is_past,
            }
        } else {
            Self {
                background: base,
                text: Color32::WHITE,
                is_past,
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct CalendarCellPalette {
    pub regular_bg: Color32,
    pub weekend_bg: Color32,
    pub today_bg: Color32,
    pub empty_bg: Color32,
    pub border: Color32,
    pub today_border: Color32,
    pub text: Color32,
    pub today_text: Color32,
    pub badge_text: Color32,
    pub hover_overlay: Color32,
    pub hover_border: Color32,
}

impl CalendarCellPalette {
    pub fn from_theme(theme: &CalendarTheme) -> Self {
        Self {
            regular_bg: theme.day_background,
            weekend_bg: theme.weekend_background,
            today_bg: theme.today_background,
            empty_bg: theme.calendar_background,
            border: theme.day_border,
            today_border: theme.today_border,
            text: tinted_text(theme.text_primary, theme.day_background),
            today_text: tinted_text(theme.text_primary, theme.today_background),
            badge_text: theme.on_accent(),
            hover_overlay: with_alpha(theme.today_border, 22),
            hover_border: with_alpha(theme.today_border, if theme.is_dark { 160 } else { 120 }),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DayStripPalette {
    pub strip_bg: Color32,
    pub strip_border: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub header_bg: Color32,
    pub header_text: Color32,
    weekend_bg: Color32,
    weekend_text: Color32,
}

impl DayStripPalette {
    pub fn from_theme(theme: &CalendarTheme) -> Self {
        let weekend_bg = theme
            .header_background
            .lerp_to_gamma(theme.today_border, 0.11);
        Self {
            strip_bg: theme
                .header_background
                .lerp_to_gamma(theme.day_background, 0.45),
            strip_border: theme.day_border,
            accent: theme.today_border,
            on_accent: theme.on_accent(),
            header_bg: theme.header_background,
            header_text: tinted_text(theme.header_text, theme.header_background),
            weekend_bg,
            weekend_text: tinted_text(theme.header_text, weekend_bg),
        }
    }

    pub fn header(&self, weekend: bool) -> (Color32, Color32) {
        if weekend {
            (self.weekend_bg, self.weekend_text)
        } else {
            (self.header_bg, self.header_text)
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TimeGridPalette {
    pub gutter_bg: Color32,
    pub hour_text: Color32,
    pub current_bg: Color32,
    pub hour_bg: Color32,
    pub regular_bg: Color32,
    pub weekend_bg: Color32,
    pub today_bg: Color32,
    pub hour_line: Color32,
    pub slot_line: Color32,
    pub divider: Color32,
    pub hover_overlay: Color32,
}

impl TimeGridPalette {
    pub fn from_theme(theme: &CalendarTheme) -> Self {
        let divider = with_alpha(theme.day_border, 220);
        Self {
            gutter_bg: theme.panel_tint(),
            hour_text: tinted_text(theme.text_secondary, theme.panel_tint()),
            current_bg: theme
                .today_background
                .lerp_to_gamma(theme.today_border, 0.12),
            hour_bg: theme
                .day_background
                .lerp_to_gamma(theme.today_border, 0.035),
            regular_bg: theme.day_background,
            weekend_bg: theme.weekend_background,
            today_bg: theme.today_background,
            hour_line: theme.day_border,
            slot_line: with_alpha(theme.day_border, 170),
            divider,
            hover_overlay: with_alpha(theme.today_border, if theme.is_dark { 80 } else { 50 }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_views_follow_a_custom_accent() {
        let mut theme = CalendarTheme::light();
        let original = TimeGridPalette::from_theme(&theme);
        theme.today_border = Color32::from_rgb(28, 110, 55);
        let grid = TimeGridPalette::from_theme(&theme);
        let month = CalendarCellPalette::from_theme(&theme);
        let strip = DayStripPalette::from_theme(&theme);
        assert_ne!(grid.current_bg, original.current_bg);
        assert_ne!(grid.hover_overlay, original.hover_overlay);
        assert_ne!(strip.header(true), strip.header(false));
        assert_eq!(strip.accent, month.today_border);
        assert_eq!(strip.on_accent, month.badge_text);
        assert_eq!(grid.regular_bg, theme.day_background);
        assert_eq!(grid.today_bg, theme.today_background);
    }
}
