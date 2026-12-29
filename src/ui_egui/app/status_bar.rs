//! Status bar component showing view info, date, event count, and contextual hints.
//!
//! The status bar displays:
//! - Current view type and date
//! - Event counts (today's events + visible period events)
//! - Next upcoming event with countdown
//! - Calendar zoom and save/sync status
//! - Contextual keyboard shortcuts based on current state

use super::state::ViewType;
use super::CalendarApp;
use chrono::{Datelike, Duration};
use egui::{Color32, RichText, Sense};

/// Get theme-aware secondary text color
fn secondary_text_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_gray(160)
    } else {
        Color32::from_gray(100)
    }
}

/// Get theme-aware hint text color
fn hint_text_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_gray(140)
    } else {
        Color32::from_gray(110)
    }
}

/// Get theme-aware separator color
fn separator_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_gray(80)
    } else {
        Color32::from_gray(180)
    }
}

impl CalendarApp {
    /// Render the status bar at the bottom of the window
    pub(super) fn render_status_bar(&mut self, ctx: &egui::Context) {
        let is_dark = self.active_theme.is_dark;

        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(24.0)
            .show(ctx, |ui| {
                // Use a size between small print and menu text for this panel
                // alone. The calendar zoom also scales these logical points.
                ui.style_mut()
                    .text_styles
                    .insert(egui::TextStyle::Small, egui::FontId::proportional(11.0));
                ui.horizontal_centered(|ui| {
                    let width = ui.available_width();
                    if width < 840.0 {
                        ui.spacing_mut().item_spacing.x = 4.0;
                    }
                    self.render_status_left(ui, is_dark, width);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.render_status_right(ui, is_dark);
                    });
                });
            });
    }

    /// Render left side of status bar: view indicator, date, event counts
    fn render_status_left(&mut self, ui: &mut egui::Ui, is_dark: bool, width: f32) {
        let secondary_color = secondary_text_color(is_dark);
        let sep_color = separator_color(is_dark);

        // View indicator
        let view_name = match self.current_view {
            ViewType::Day => "📅 Day",
            ViewType::Week => "📆 Week",
            ViewType::WorkWeek => "💼 Work Week",
            ViewType::Month => "📅 Month",
        };
        ui.label(RichText::new(view_name).small());

        ui.separator();

        // Current date - clickable to open date picker
        let format = if width < 520.0 {
            "%d %b %Y"
        } else if width < 840.0 {
            "%a %d %b %Y"
        } else {
            "%A, %B %d, %Y"
        };
        let date_str = self.current_date.format(format).to_string();
        let date_response =
            ui.add(egui::Label::new(RichText::new(&date_str).small()).sense(Sense::click()));
        if date_response.clicked() {
            self.state.date_picker_state.open(self.current_date);
        }
        if date_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        date_response.on_hover_text("Click to go to a specific date");

        ui.separator();

        // Week number
        let week_num = self.current_date.iso_week().week();
        ui.label(
            RichText::new(format!("W{}", week_num))
                .small()
                .color(secondary_color),
        );

        ui.separator();

        // Event counts - clickable to open search
        let today_count = self.frame_events.today_count;
        let visible_count = self.frame_events.visible.len();

        // Today's events (always shown)
        let today_text = format!("{today_count} today");
        let today_response =
            ui.add(egui::Label::new(RichText::new(&today_text).small()).sense(Sense::click()));
        if today_response.clicked() {
            self.state.show_search_dialog = true;
        }
        if today_response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        // Leave room for sync, save and zoom even in a narrow Work Week.
        if self.current_view != ViewType::Day && ui.available_width() < 240.0 {
            today_response
                .on_hover_text(format!("{visible_count} in view\nClick to search events"));
        } else {
            today_response.on_hover_text("Click to search events");
            if self.current_view != ViewType::Day {
                ui.label(RichText::new(" · ").small().color(sep_color));
                ui.label(RichText::new(format!("{visible_count} in view")).small());
            }
        }
    }

    /// Render the current zoom, save status, next event and keyboard hints
    fn render_status_right(&mut self, ui: &mut egui::Ui, is_dark: bool) {
        // Allocate essential information from the right edge first. A long
        // sync message or event title must never cover the date or search.
        // Use the live calendar zoom so previews and cancellation are visible
        // independently of the monitor scale and countdown settings.
        let zoom = ui.ctx().zoom_factor() * 100.0;
        ui.label(RichText::new(format!("{zoom:.0}%")).small())
            .on_hover_text("Calendar zoom\nCtrl++ to zoom in, Ctrl+− to zoom out, Ctrl+0 to reset");
        ui.separator();
        self.render_save_status(ui, is_dark);
        ui.separator();
        self.render_calendar_sync_status(ui, is_dark);

        if ui.available_width() > 120.0 {
            ui.separator();
            self.render_next_event(ui, is_dark);
        }
        self.render_contextual_hints(ui, hint_text_color(is_dark));
    }

    /// Render contextual keyboard hints based on current app state
    fn render_contextual_hints(&self, ui: &mut egui::Ui, hint_color: Color32) {
        let any_dialog_open = self.show_event_dialog
            || self.show_settings_dialog
            || self.state.show_search_dialog
            || self.state.theme_dialog_state.is_open
            || self.state.date_picker_state.is_open
            || self.state.show_about_dialog
            || self.confirm_dialog.is_open();

        let hint = if any_dialog_open {
            "Esc: Close"
        } else {
            "Ctrl+N: New   ·   D/W/M: View   ·   Arrows: Navigate"
        };
        let galley = ui.painter().layout_no_wrap(
            hint.to_owned(),
            egui::TextStyle::Small.resolve(ui.style()),
            hint_color,
        );
        let gap = ui.spacing().item_spacing.x;
        if galley.size().x + 2.0 * gap <= ui.available_width() {
            ui.add(egui::Separator::default().spacing(gap));
            ui.label(galley);
        }
    }

    /// Render save/sync status indicator
    fn render_save_status(&self, ui: &mut egui::Ui, is_dark: bool) {
        let countdown_dirty = self.context.countdown_service().is_dirty();

        // Colors that work in both light and dark themes
        let (unsaved_color, saved_color) = if is_dark {
            (
                Color32::from_rgb(255, 180, 80),
                Color32::from_rgb(100, 200, 120),
            )
        } else {
            (
                Color32::from_rgb(200, 120, 0),
                Color32::from_rgb(60, 140, 60),
            )
        };

        if countdown_dirty {
            // Unsaved changes
            let response = ui.label(RichText::new("● Unsaved").small().color(unsaved_color));
            response.on_hover_text("There are unsaved changes");
        } else {
            // All saved
            let response = ui.label(RichText::new("✔ Saved").small().color(saved_color));
            response.on_hover_text("All changes saved");
        }
    }

    /// Render calendar sync scheduler status and next-run countdown.
    fn render_calendar_sync_status(&self, ui: &mut egui::Ui, is_dark: bool) {
        let neutral_color = secondary_text_color(is_dark);
        let info_color = if is_dark {
            Color32::from_rgb(110, 180, 255)
        } else {
            Color32::from_rgb(50, 110, 190)
        };
        let error_color = if is_dark {
            Color32::from_rgb(255, 150, 150)
        } else {
            Color32::from_rgb(190, 60, 60)
        };

        let countdown_text = self
            .calendar_sync_next_due_in
            .map(format_scheduler_countdown);

        let (status_text, color) = if let Some(message) = &self.calendar_sync_status_message {
            let with_countdown = if let Some(wait) = countdown_text {
                format!("{} · next {}", message, wait)
            } else {
                message.clone()
            };

            let color = if self.calendar_sync_status_is_error {
                error_color
            } else {
                info_color
            };

            (with_countdown, color)
        } else if let Some(wait) = countdown_text {
            (format!("↻ Calendar sync in {}", wait), neutral_color)
        } else if ui.available_width() < 110.0 {
            ("↻ Sync idle".to_string(), neutral_color)
        } else {
            ("↻ Calendar sync idle".to_string(), neutral_color)
        };

        ui.add(egui::Label::new(RichText::new(&status_text).small().color(color)).truncate())
            .on_hover_text(status_text);
    }

    /// Render next upcoming event with countdown
    fn render_next_event(&self, ui: &mut egui::Ui, is_dark: bool) {
        // Theme-aware accent color for next event
        let accent_color = if is_dark {
            Color32::from_rgb(100, 180, 255)
        } else {
            Color32::from_rgb(40, 100, 180)
        };
        let muted_color = secondary_text_color(is_dark);

        if let Some((title, duration)) = &self.frame_events.next {
            let countdown = format_duration_short(*duration);
            let truncated_title = short_title(title);
            let next_text = format!("Next: {} in {}", truncated_title, countdown);
            ui.add(
                egui::Label::new(RichText::new(&next_text).small().color(accent_color)).truncate(),
            )
            .on_hover_text(format!("Upcoming: {title} in {countdown}"));
        } else {
            ui.label(
                RichText::new("No upcoming events")
                    .small()
                    .color(muted_color),
            );
        }
    }
}

fn short_title(title: &str) -> String {
    if title.chars().nth(25).is_some() {
        format!("{}…", title.chars().take(24).collect::<String>())
    } else {
        title.to_owned()
    }
}

fn format_scheduler_countdown(duration: std::time::Duration) -> String {
    let total_secs = duration.as_secs();
    let minutes = total_secs / 60;
    let seconds = total_secs % 60;
    format!("{:02}:{:02}", minutes, seconds)
}

/// Format a duration into a short human-readable string
fn format_duration_short(duration: Duration) -> String {
    let total_seconds = duration.num_seconds();

    if total_seconds < 0 {
        return "now".to_string();
    }

    let days = total_seconds / 86400;
    let hours = (total_seconds % 86400) / 3600;
    let minutes = (total_seconds % 3600) / 60;

    if days > 0 {
        if hours > 0 {
            format!("{}d {}h", days, hours)
        } else {
            format!("{}d", days)
        }
    } else if hours > 0 {
        if minutes > 0 {
            format!("{}h {}m", hours, minutes)
        } else {
            format!("{}h", hours)
        }
    } else if minutes > 0 {
        format!("{}m", minutes)
    } else {
        "< 1m".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::short_title;

    #[test]
    fn upcoming_titles_never_split_utf8() {
        let prefix = "a".repeat(23);
        assert_eq!(
            short_title(&format!("{prefix}🎂 party")),
            format!("{prefix}🎂…")
        );
        assert_eq!(short_title("Déjeuner à Sydney"), "Déjeuner à Sydney");
        assert_eq!(short_title(&"é".repeat(25)), "é".repeat(25));
    }
}
