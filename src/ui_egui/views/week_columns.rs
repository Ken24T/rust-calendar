//! The date strip, all-day lanes and every time slot use the same gutter,
//! gaps and column widths, even when the grid scrolls independently.
use super::palette::DayStripPalette;
use super::utils::{get_full_day_names, get_short_day_names};
use super::week_shared::{format_short_date, TIME_LABEL_WIDTH};
use crate::models::settings::Settings;
use chrono::{Datelike, Local, NaiveDate, Weekday};
use egui::{
    Align, Align2, Color32, FontId, Frame, Layout, Margin, Rect, RichText, Sense, Stroke, Ui, Vec2,
};

const COLUMN_SPACING: f32 = 1.0;
const HEADER_HEIGHT: f32 = 48.0;
const HEADER_PADDING: Margin = Margin::symmetric(6.0, 4.0);

pub(super) struct WeekColumns<'a> {
    pub dates: &'a [NaiveDate],
    pub width: f32,
}

impl<'a> WeekColumns<'a> {
    pub fn new(available: f32, dates: &'a [NaiveDate]) -> Option<Self> {
        if dates.is_empty() {
            return None;
        }
        // Keep the same allowance for the vertical scrollbar in all rows.
        const SCROLLBAR_WIDTH: f32 = 16.0;
        let count = dates.len() as f32;
        let space = available - TIME_LABEL_WIDTH - SCROLLBAR_WIDTH - count * COLUMN_SPACING;
        Some(Self {
            dates,
            width: (space / count).max(1.0),
        })
    }

    pub fn offset_for(&self, date: NaiveDate) -> Option<f32> {
        let index = self.dates.iter().position(|&day| day == date)?;
        Some(TIME_LABEL_WIDTH + COLUMN_SPACING + index as f32 * (self.width + COLUMN_SPACING))
    }

    /// Return the reserved gutter so callers can paint a week number or hour.
    pub fn row(
        &self,
        ui: &mut Ui,
        height: f32,
        mut cell: impl FnMut(&mut Ui, usize, NaiveDate),
    ) -> Rect {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (gutter, _) =
                ui.allocate_exact_size(Vec2::new(TIME_LABEL_WIDTH, height), Sense::hover());
            for (index, &date) in self.dates.iter().enumerate() {
                ui.add_space(COLUMN_SPACING);
                cell(ui, index, date);
            }
            gutter
        })
        .inner
    }

    pub fn header(
        &self,
        ui: &mut Ui,
        settings: &Settings,
        palette: &DayStripPalette,
        is_dark: bool,
    ) {
        // Pick a format for the whole row. A wrapped weekday would displace
        // its date, and only the year-first format includes a year here.
        let font = FontId::proportional(12.0);
        let widest =
            ui.painter()
                .layout_no_wrap("Wednesday".into(), font.clone(), palette.header_text);
        let compact = widest.size().x + HEADER_PADDING.sum().x > self.width;
        let date_format = if compact && settings.date_format.starts_with(['Y', 'y']) {
            "MM/DD"
        } else {
            &settings.date_format
        };
        // Index by actual weekday. A filtered week can skip several dates.
        let names = if compact {
            get_short_day_names(0)
        } else {
            get_full_day_names(0)
        };
        let today = Local::now().date_naive();
        let weekend = weekend_colour(palette.header_bg, is_dark);
        let gutter = self.row(ui, HEADER_HEIGHT, |ui, _, date| {
            let is_today = date == today;
            let background = if is_today {
                palette.today_cell_bg
            } else if matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
                weekend
            } else {
                palette.header_bg
            };
            let (border, name_colour, date_colour) = if is_today {
                (
                    palette.accent_line,
                    palette.today_text,
                    palette.today_date_text,
                )
            } else {
                (
                    palette.strip_border,
                    palette.header_text,
                    palette.header_text,
                )
            };
            let name = names[date.weekday().num_days_from_sunday() as usize];
            let frame = Frame::none()
                .fill(background)
                .rounding(6.0)
                .stroke(Stroke::new(1.0_f32, border))
                .inner_margin(HEADER_PADDING);
            ui.allocate_ui_with_layout(
                Vec2::new(self.width, HEADER_HEIGHT),
                Layout::top_down(Align::Center),
                |ui| {
                    frame.show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(name)
                                    .font(font.clone())
                                    .color(name_colour)
                                    .strong(),
                            );
                            ui.label(
                                RichText::new(format_short_date(date, date_format))
                                    .size(11.0)
                                    .color(date_colour),
                            )
                            .on_hover_ui(|ui| {
                                ui.label(date.format("%A, %d %B %Y").to_string());
                            });
                        });
                    });
                },
            );
        });
        if settings.show_week_numbers {
            ui.painter().text(
                gutter.center(),
                Align2::CENTER_CENTER,
                format!("W{}", self.dates[0].iso_week().week()),
                font,
                palette.header_text,
            );
        }
    }
}

fn weekend_colour(header: Color32, is_dark: bool) -> Color32 {
    let factor = if is_dark { 1.15 } else { 0.92 };
    let channel = |value: u8| (f32::from(value) * factor).min(255.0) as u8;
    Color32::from_rgb(
        channel(header.r()),
        channel(header.g()),
        channel(header.b()),
    )
}
