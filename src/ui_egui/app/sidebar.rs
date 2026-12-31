//! Sidebar component with mini calendar and upcoming events.

use super::CalendarApp;
use crate::models::event::Event;
use crate::ui_egui::theme::tinted_text;
use crate::ui_egui::views::event_is_past;
use chrono::{Datelike, Local, NaiveDate};
use egui::{Color32, RichText};

impl CalendarApp {
    /// Render the sidebar panel (left or right based on settings)
    pub(super) fn render_sidebar(&mut self, ctx: &egui::Context) {
        if !self.settings.show_sidebar {
            return;
        }

        // Mini calendar needs: 7 cols × 18px + 6 gaps × 2px + padding ≈ 150px
        const SIDEBAR_MIN_WIDTH: f32 = 150.0;
        const SIDEBAR_MAX_WIDTH: f32 = 300.0;

        // Leave space for all seven days even when a large saved sidebar
        // moves to a smaller screen. The preference stays intact on resize.
        let max_width = (ctx.available_rect().width() - super::views::MIN_CALENDAR_WIDTH)
            .clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
        let width = self
            .settings
            .sidebar_width
            .clamp(SIDEBAR_MIN_WIDTH, max_width);

        // Use unique IDs for left and right panels
        let panel_id = if self.settings.my_day_position_right {
            "sidebar_right"
        } else {
            "sidebar_left"
        };

        // Build the panel - use exact_width to force our size
        let panel_frame = egui::Frame::side_top_panel(&ctx.style())
            .fill(self.active_theme.panel_tint())
            .outer_margin(egui::Margin::ZERO)
            .inner_margin(egui::Margin::same(8.0))
            .stroke(egui::Stroke::NONE);

        let panel = if self.settings.my_day_position_right {
            egui::SidePanel::right(panel_id)
        } else {
            egui::SidePanel::left(panel_id)
        };

        // Use exact_width which disables egui's built-in resizing
        // Set min/max to same value to prevent any resize margin allocation
        let response = panel
            .min_width(width)
            .max_width(width)
            .default_width(width)
            .resizable(false) // Disable egui's resize, we'll handle it ourselves
            .show_separator_line(true)
            .frame(panel_frame)
            .show(ctx, |ui| {
                self.render_sidebar_content(ui);
            });

        // Manual resize handle on the panel edge
        let panel_rect = response.response.rect;
        let resize_grab_width = 4.0; // Fixed grab width

        let resize_rect = if self.settings.my_day_position_right {
            // Resize handle on the left edge of right panel
            egui::Rect::from_x_y_ranges(
                (panel_rect.left() - resize_grab_width)..=(panel_rect.left() + resize_grab_width),
                panel_rect.y_range(),
            )
        } else {
            // Resize handle on the right edge of left panel
            egui::Rect::from_x_y_ranges(
                (panel_rect.right() - resize_grab_width)..=(panel_rect.right() + resize_grab_width),
                panel_rect.y_range(),
            )
        };

        let resize_id = egui::Id::new(panel_id).with("__resize");

        // Check for pointer interaction directly
        let pointer_pos = ctx.input(|i| i.pointer.interact_pos());
        let is_hovering = pointer_pos
            .map(|p| resize_rect.contains(p))
            .unwrap_or(false);
        let is_dragging = ctx.is_being_dragged(resize_id);
        let drag_started = is_hovering && ctx.input(|i| i.pointer.any_pressed());
        let drag_released = ctx.input(|i| i.pointer.any_released());

        // Start drag
        if drag_started && !is_dragging {
            ctx.set_dragged_id(resize_id);
        }

        // Show resize cursor when hovering or dragging
        if is_hovering || is_dragging {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        // Handle drag to resize
        if is_dragging {
            if let Some(pos) = pointer_pos {
                let screen = ctx.screen_rect();
                let new_width = if self.settings.my_day_position_right {
                    screen.right() - pos.x
                } else {
                    pos.x - screen.left()
                };

                let clamped_width = new_width.clamp(SIDEBAR_MIN_WIDTH, max_width);
                if (clamped_width - self.settings.sidebar_width).abs() > 0.5 {
                    self.settings.sidebar_width = clamped_width;
                }
            }

            // Draw resize indicator line
            let x = if self.settings.my_day_position_right {
                panel_rect.left()
            } else {
                panel_rect.right()
            };
            ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, resize_id))
                .line_segment(
                    [
                        egui::pos2(x, panel_rect.top()),
                        egui::pos2(x, panel_rect.bottom()),
                    ],
                    egui::Stroke::new(2.0_f32, self.active_theme.today_border),
                );
        }

        // Stop dragging and save on release
        if drag_released && is_dragging {
            ctx.stop_dragging();
            self.save_settings();
        }
    }

    /// Render the sidebar content
    fn render_sidebar_content(&mut self, ui: &mut egui::Ui) {
        // Clip content to panel width to prevent content from forcing panel wider
        ui.set_clip_rect(ui.available_rect_before_wrap());

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                self.render_sidebar_mini_calendar(ui);
                ui.add_space(8.0);

                super::set_panel_text_style(ui);
                self.render_sidebar_today_agenda(ui);
                ui.add_space(8.0);

                self.render_sidebar_upcoming_events(ui);
            });
    }

    /// Render the mini calendar in the sidebar
    fn render_sidebar_mini_calendar(&mut self, ui: &mut egui::Ui) {
        let today = Local::now().date_naive();
        let viewing_date = self.current_date;

        let heading = self
            .active_theme
            .accent_text(self.active_theme.panel_tint());
        // Header with month navigation
        ui.horizontal(|ui| {
            let previous = ui.small_button("◀").on_hover_text("Previous month");
            if previous.clicked() {
                self.current_date = shift_month(self.current_date, -1);
            }

            // Leave equal space for the arrows at either end.
            let width = ui.available_width() - previous.rect.width() - ui.spacing().item_spacing.x;
            let format = if width < 104.0 { "%b %Y" } else { "%B %Y" };
            let header = RichText::new(viewing_date.format(format).to_string()).color(heading);
            if ui
                .add_sized(
                    [width, previous.rect.height()],
                    egui::SelectableLabel::new(false, header),
                )
                .on_hover_text("Go to today")
                .clicked()
            {
                self.current_date = today;
                self.focus_on_current_time_if_visible();
            }

            if ui.small_button("▶").on_hover_text("Next month").clicked() {
                self.current_date = shift_month(self.current_date, 1);
            }
        });

        ui.add_space(4.0);
        if let Some(date) =
            self.mini_calendar_grid(ui, viewing_date, today, self.active_theme.panel_tint())
        {
            self.current_date = date;
            self.focus_on_current_time_if_visible();
        }
    }

    fn sidebar_heading(&self, ui: &mut egui::Ui, title: &str) {
        let theme = &self.active_theme;
        let fill = theme
            .header_background
            .lerp_to_gamma(theme.today_border, 0.09);
        egui::Frame::none()
            .fill(fill)
            .rounding(4.0)
            .inner_margin(egui::Margin::symmetric(5.0, 3.0))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    RichText::new(title)
                        .strong()
                        .color(tinted_text(theme.header_text, fill)),
                );
            });
        ui.add_space(4.0);
    }

    /// Render the selected day's agenda in the sidebar
    fn render_sidebar_today_agenda(&mut self, ui: &mut egui::Ui) {
        let today = Local::now().date_naive();
        let selected_date = self.current_date;
        let is_today = selected_date == today;

        let events = self.agenda_events();

        // Show different header based on whether viewing today or another date
        let header = if is_today {
            "📅 Today's Agenda".to_string()
        } else {
            format!("📅 {}", selected_date.format("%b %d"))
        };
        self.sidebar_heading(ui, &header);

        let empty_msg = if is_today {
            "No events today"
        } else {
            "No events on this day"
        };

        if events.is_empty() {
            ui.label(RichText::new(empty_msg).weak().italics());
        } else {
            // Give a busy agenda more room on tall windows, leaving most
            // of the remaining space for the longer upcoming list.
            egui::ScrollArea::vertical()
                .max_height((ui.available_height() * 0.4).max(120.0))
                .id_source("today_agenda_scroll")
                .show(ui, |ui| {
                    for event in events.iter().take(5) {
                        self.render_sidebar_event_item(ui, event, !is_today);
                    }
                    if events.len() > 5 {
                        ui.label(
                            RichText::new(format!("...and {} more", events.len() - 5))
                                .weak()
                                .small(),
                        );
                    }
                });
        }
    }

    /// Render upcoming events in the sidebar
    fn render_sidebar_upcoming_events(&mut self, ui: &mut egui::Ui) {
        let upcoming = std::mem::take(&mut self.frame_events.upcoming);

        self.sidebar_heading(ui, "📆 Upcoming Events");

        if upcoming.is_empty() {
            ui.label(RichText::new("No upcoming events").weak().italics());
        } else {
            egui::ScrollArea::vertical()
                .min_scrolled_height(200.0)
                .id_source("upcoming_events_scroll")
                .show(ui, |ui| {
                    for event in &upcoming {
                        self.render_sidebar_event_item(ui, event, true);
                    }
                });
        }
    }

    /// Render a single event item in the sidebar
    fn render_sidebar_event_item(&mut self, ui: &mut egui::Ui, event: &Event, show_date: bool) {
        let event_color = event
            .color
            .as_deref()
            .and_then(parse_hex_color)
            .unwrap_or(Color32::from_rgb(100, 150, 200));

        ui.horizontal(|ui| {
            if event.all_day && event_is_past(event, Local::now()) {
                ui.set_opacity(0.55);
            }

            // Color indicator
            let (rect, _) = ui.allocate_exact_size(egui::vec2(4.0, 16.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 2.0, event_color);

            ui.vertical(|ui| {
                // Leave room for the scrollbar after the colour marker and gap.
                ui.set_max_width(ui.available_width() - ui.spacing().item_spacing.x);

                // Truncated labels already show the full title on hover.
                let title = egui::Label::new(RichText::new(&event.title).small())
                    .sense(egui::Sense::click())
                    .truncate();
                if ui
                    .add(title)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.focus_on_event(event);
                }

                // Time/date info
                let time_str = if event.all_day {
                    if show_date {
                        event.start.format("%b %d - All day").to_string()
                    } else {
                        "All day".to_string()
                    }
                } else if show_date {
                    event.start.format("%b %d, %H:%M").to_string()
                } else {
                    event.start.format("%H:%M").to_string()
                };
                let ink = tinted_text(
                    self.active_theme.text_secondary,
                    self.active_theme.panel_tint(),
                );
                ui.add(egui::Label::new(RichText::new(&time_str).color(ink).small()).truncate());
            });
        });
        ui.add_space(2.0);
    }

    /// Toggle sidebar visibility
    pub(super) fn toggle_sidebar(&mut self) {
        self.settings.show_sidebar = !self.settings.show_sidebar;
        self.save_settings();
    }

    /// Save settings to database
    fn save_settings(&self) {
        let settings_service = self.context.settings_service();
        if let Err(err) = settings_service.update(&self.settings) {
            log::error!("Failed to save settings: {}", err);
        }
    }
}

/// Shift a date by the given number of months
fn shift_month(date: NaiveDate, delta: i32) -> NaiveDate {
    let total_months = (date.year() * 12) + (date.month() as i32 - 1) + delta;
    let new_year = total_months.div_euclid(12);
    let new_month = (total_months.rem_euclid(12) + 1) as u32;
    let max_day = days_in_month(new_year, new_month);
    let day = date.day().min(max_day);
    NaiveDate::from_ymd_opt(new_year, new_month, day).unwrap_or(date)
}

/// Get the number of days in a given month
fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(next_year, next_month, 1)
        .and_then(|d| d.pred_opt())
        .map(|d| d.day())
        .unwrap_or(30)
}

/// Parse a hex color string to Color32
fn parse_hex_color(s: &str) -> Option<Color32> {
    let s = s.trim_start_matches('#');
    if s.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some(Color32::from_rgb(r, g, b))
    } else {
        None
    }
}
