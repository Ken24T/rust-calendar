//! Paired palettes. A shared tint links the two modes while each uses
//! its own accent so controls stay distinct on light and dark surfaces.
use super::{CalendarTheme, EventColors};
use crate::models::theme::ColourFamily;
use egui::Color32;

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub(super) fn theme(family: ColourFamily, dark: bool, name: &str) -> CalendarTheme {
    use ColourFamily::*;
    // Tint, daytime accent, nighttime accent.
    let [tint, deep, bright] = match family {
        Red => [0xf14138, 0xb4232e, 0xff8076],
        Orange => [0xff7b21, 0xb74608, 0xffa05c],
        Yellow => [0xffcf08, 0xd9a700, 0xffda48],
        Green => [0x1caf61, 0x087243, 0x63d995],
        Teal => [0x00aea9, 0x007475, 0x4dd9d3],
        Blue => [0x1f80ff, 0x075bce, 0x69b5ff],
        Purple => [0x9038e2, 0x7328b8, 0xc69bff],
        Pink => [0xf545a2, 0xbd1d72, 0xff91ca],
    }
    .map(rgb);
    let accent = if dark { bright } else { deep };
    let base = if dark { rgb(0x14161d) } else { Color32::WHITE };
    let surface = |light, night| base.lerp_to_gamma(tint, if dark { night } else { light });
    let ink = if dark { rgb(0xf8f9ff) } else { rgb(0x1b1e2a) };
    let muted = if dark { rgb(0xc9cdd9) } else { rgb(0x3e4454) };
    let border = if dark { rgb(0x393f4c) } else { rgb(0xd4d9e2) };
    CalendarTheme {
        name: name.to_owned(),
        is_dark: dark,
        app_background: surface(0.055, 0.07),
        calendar_background: surface(0.04, 0.03),
        weekend_background: surface(0.085, 0.045),
        today_background: surface(0.19, 0.23),
        today_border: accent,
        day_background: surface(0.01, 0.10),
        day_border: border.lerp_to_gamma(accent, 0.19),
        text_primary: ink.lerp_to_gamma(accent, 0.12),
        text_secondary: muted.lerp_to_gamma(accent, 0.14),
        header_background: surface(0.135, 0.16),
        header_text: ink.lerp_to_gamma(accent, 0.36),
        event_colors: EventColors {
            default: accent,
            ..if dark {
                EventColors::dark()
            } else {
                EventColors::default()
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_egui::theme::{luminance, ThemePreset};

    #[test]
    fn colour_themes_round_trip_and_follow_brightness_in_pairs() {
        assert_eq!(ThemePreset::all().len(), 24);
        for family in ColourFamily::ALL {
            let [light, dark] = family.pair();
            for preset in [light, dark] {
                let name = preset.name();
                assert_eq!(ThemePreset::from_name(&name.to_lowercase()), Some(preset));
                assert_eq!(ThemePreset::for_system(name, false), light);
                assert_eq!(ThemePreset::for_system(name, true), dark);
                let theme = CalendarTheme::from_preset_name(name).unwrap();
                assert_eq!(theme.name, name);
                assert_eq!(theme.is_dark, preset == dark);
                let saved = theme.to_toml();
                assert_eq!(CalendarTheme::from_toml(&saved).unwrap().to_toml(), saved);
            }
        }
        assert_eq!(ThemePreset::for_system("Nord", false), ThemePreset::Light);
        assert_eq!(ThemePreset::for_system("Custom", true), ThemePreset::Dark);
    }

    #[test]
    fn colour_theme_text_is_legible_on_calendar_surfaces() {
        for preset in ColourFamily::ALL.into_iter().flat_map(ColourFamily::pair) {
            let theme = preset.as_theme();
            let check = |ink, surface| {
                let (a, b) = (luminance(ink), luminance(surface));
                let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(
                    ratio >= 4.5,
                    "{} {ink:?} on {surface:?} = {ratio}",
                    theme.name
                );
            };
            check(theme.header_text, theme.header_background);
            for background in [
                theme.app_background,
                theme.calendar_background,
                theme.day_background,
                theme.today_background,
                theme.weekend_background,
                theme.header_background,
            ] {
                check(theme.text_primary, background);
                check(theme.text_secondary, background);
            }
        }
    }
}
