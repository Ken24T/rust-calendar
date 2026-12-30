//! Day cell rendering for the month view.
//!
//! Extracted from `month_view.rs` — renders individual day cells including
//! event indicators, context menus, tooltips, and click handling.

use chrono::{Local, NaiveDate};
use egui::{Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::HashSet;

use super::month_context_menu;
use super::palette::{CalendarCellPalette, EventPalette};
use super::week_shared::DeleteConfirmRequest;
use super::{event_is_past, is_synced_event, CountdownRequest};
use crate::models::event::Event;
use crate::services::database::Database;

use super::month_view::{MonthView, MonthViewAction};

impl MonthView {
    /// Truncate text to fit within a given pixel width, using binary search
    /// and appending "…" when truncation is needed.
    pub(super) fn truncate_single_line_to_width(
        ui: &egui::Ui,
        text: &str,
        font_id: &egui::FontId,
        color: Color32,
        max_width: f32,
    ) -> String {
        if max_width <= 0.0 {
            return String::new();
        }

        let measure_width = |candidate: &str| {
            let layout_job = egui::text::LayoutJob::simple(
                candidate.to_string(),
                font_id.clone(),
                color,
                f32::INFINITY,
            );
            ui.fonts(|f| f.layout_job(layout_job).size().x)
        };

        if measure_width(text) <= max_width {
            return text.to_string();
        }

        let ellipsis = "…";
        if measure_width(ellipsis) > max_width {
            return String::new();
        }

        let mut char_boundaries: Vec<usize> = text.char_indices().map(|(idx, _)| idx).collect();
        char_boundaries.push(text.len());

        let mut low = 0usize;
        let mut high = char_boundaries.len().saturating_sub(1);

        while low < high {
            let mid = (low + high).div_ceil(2);
            let prefix = &text[..char_boundaries[mid]];
            let candidate = format!("{}{}", prefix, ellipsis);

            if measure_width(&candidate) <= max_width {
                low = mid;
            } else {
                high = mid.saturating_sub(1);
            }
        }

        if low == 0 {
            ellipsis.to_string()
        } else {
            format!("{}{}", &text[..char_boundaries[low]], ellipsis)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_day_cell(
        ui: &mut egui::Ui,
        day: i32,
        date: NaiveDate,
        is_today: bool,
        is_weekend: bool,
        events: &[&Event],
        synced_event_ids: &std::collections::HashSet<i64>,
        database: &'static Database,
        show_event_dialog: &mut bool,
        event_dialog_date: &mut Option<NaiveDate>,
        event_dialog_recurrence: &mut Option<String>,
        event_to_edit: &mut Option<i64>,
        countdown_requests: &mut Vec<CountdownRequest>,
        active_countdown_events: &HashSet<i64>,
        palette: CalendarCellPalette,
        desired_size: Vec2,
    ) -> (MonthViewAction, Option<DeleteConfirmRequest>, Option<Event>) {
        let (rect, response) =
            ui.allocate_exact_size(desired_size, Sense::click().union(Sense::hover()));

        // Background
        let bg_color = if is_today {
            palette.today_bg
        } else if is_weekend {
            palette.weekend_bg
        } else {
            palette.regular_bg
        };
        ui.painter().rect_filled(rect, 2.0, bg_color);

        // Border
        let border_color = if is_today {
            palette.today_border
        } else {
            palette.border
        };
        ui.painter()
            .rect_stroke(rect, 2.0, Stroke::new(1.0_f32, border_color));

        // Hover emphasis with cursor change
        if response.hovered() {
            ui.painter()
                .rect_stroke(rect, 2.0, Stroke::new(2.0_f32, palette.hover_border));
            ui.painter().rect_filled(rect, 2.0, palette.hover_overlay);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }

        // Day number label - clickable to switch to day view
        // Define clickable area for the day number (don't allocate, just check pointer)
        let day_number_rect = Rect::from_min_size(
            Pos2::new(rect.left() + 2.0, rect.top() + 2.0),
            Vec2::new(30.0, 20.0),
        );

        let pointer_pos = ui.input(|i| i.pointer.hover_pos());
        let day_number_hovered = pointer_pos.is_some_and(|pos| day_number_rect.contains(pos));
        let day_number_clicked = response.clicked() && day_number_hovered;

        // Keep the badge inside the date row and leave the larger click target intact.
        let badge = day_number_rect.shrink2(egui::vec2(2.0, 0.5));
        let text_color = if is_today {
            ui.painter().rect_filled(badge, 6.0, palette.today_border);
            palette.badge_text
        } else {
            palette.text
        };

        // Underline on hover to indicate clickability
        if day_number_hovered {
            ui.painter().line_segment(
                [
                    badge.left_bottom() + egui::vec2(3.0, -2.0),
                    badge.right_bottom() - egui::vec2(3.0, 2.0),
                ],
                Stroke::new(1.0_f32, text_color),
            );
        }

        ui.painter().text(
            badge.center(),
            egui::Align2::CENTER_CENTER,
            day.to_string(),
            egui::FontId::proportional(14.0),
            text_color,
        );

        // Return action if day number clicked
        if day_number_clicked {
            return (MonthViewAction::SwitchToDayView(date), None, None);
        }

        let mut event_hitboxes: Vec<(Rect, Event)> = Vec::new();
        // The date and overflow link share the first line. Each title has
        // its own 16-point hit box and two points of separation.
        let mut y_offset = 24.0;
        let visible = (((rect.height() - y_offset) / 18.0).floor() as usize).min(3);
        let now = Local::now();

        for &event in events.iter().take(visible) {
            let event_is_synced = is_synced_event(event.id, synced_event_ids);
            let colors = EventPalette::for_event(event, now);

            // Event indicator bar
            let event_rect = Rect::from_min_size(
                Pos2::new(rect.left() + 3.0, rect.top() + y_offset),
                Vec2::new(rect.width() - 6.0, 16.0),
            );

            ui.painter().rect_filled(event_rect, 2.0, colors.background);
            event_hitboxes.push((event_rect, event.clone()));

            let text_color = colors.text;

            // Build title text with location icon and category badge if present
            let location_icon = if event
                .location
                .as_ref()
                .map(|l| !l.is_empty())
                .unwrap_or(false)
            {
                "📍"
            } else {
                ""
            };

            let title_text = if let Some(category) = &event.category {
                format!(
                    "{}{}{} [{}]",
                    if event_is_synced { "🔒 " } else { "" },
                    location_icon,
                    event.title,
                    category
                )
            } else {
                format!(
                    "{}{}{}",
                    if event_is_synced { "🔒 " } else { "" },
                    location_icon,
                    event.title
                )
            };

            // Event title constrained to a single truncated line
            let font_id = egui::FontId::proportional(11.0);
            let available_width = event_rect.width() - 6.0;
            let single_line_title = Self::truncate_single_line_to_width(
                ui,
                &title_text,
                &font_id,
                text_color,
                available_width,
            );

            ui.painter().text(
                Pos2::new(event_rect.left() + 3.0, event_rect.center().y),
                egui::Align2::LEFT_CENTER,
                single_line_title,
                font_id,
                text_color,
            );

            y_offset += 18.0;
        }

        let pointer_pos = response
            .interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.hover_pos()));
        let pointer_hit = pointer_pos.and_then(|pos| {
            event_hitboxes
                .iter()
                .rev()
                .find(|(hit_rect, _)| hit_rect.contains(pos))
                .map(|(hit_rect, event)| (*hit_rect, event.clone()))
        });
        let pointer_event = pointer_hit.as_ref().map(|(_, event)| event.clone());
        let single_event_fallback = if events.len() == 1 && event_hitboxes.len() == 1 {
            Some(event_hitboxes[0].1.clone())
        } else {
            None
        };

        // Show tooltip when hovering over an event and draw hover highlight
        if let Some((hit_rect, hovered_event)) = &pointer_hit {
            if response.hovered() && hit_rect.contains(pointer_pos.unwrap_or_default()) {
                // Draw subtle hover highlight on the event
                ui.painter().rect_stroke(
                    hit_rect.expand(1.0),
                    3.0,
                    Stroke::new(2.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 180)),
                );

                // Show pointer cursor
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);

                let tooltip_text = super::week_shared::format_event_tooltip(
                    hovered_event,
                    is_synced_event(hovered_event.id, synced_event_ids),
                );
                response.clone().on_hover_ui_at_pointer(|ui| {
                    ui.label(tooltip_text);
                });
            }
        } else if response.hovered() {
            // Show hint tooltip when hovering on empty space in day cell
            response.clone().on_hover_text("Click to view this day\nDouble-click to create event\nRight-click for more options");
        }

        if events.len() > visible {
            let remaining = events.len() - visible;
            let more_rect = Rect::from_min_max(
                Pos2::new(day_number_rect.right(), rect.top() + 2.0),
                Pos2::new(rect.right() - 3.0, rect.top() + 22.0),
            );
            let is_hovered =
                response.hovered() && pointer_pos.is_some_and(|pos| more_rect.contains(pos));
            let more_text = if more_rect.width() >= 50.0 {
                format!("+{remaining} more")
            } else {
                format!("+{remaining}")
            };
            if is_hovered {
                ui.painter()
                    .rect_filled(more_rect, 2.0, palette.today_border.gamma_multiply(0.2));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.painter().with_clip_rect(more_rect).text(
                more_rect.right_center() - Vec2::new(2.0, 0.0),
                egui::Align2::RIGHT_CENTER,
                more_text,
                egui::FontId::proportional(10.0),
                palette.text,
            );
            if is_hovered {
                // Show tooltip with hidden events using egui's popup system
                let tooltip_id = egui::Id::new("more_events_tooltip").with(date);
                egui::containers::popup::show_tooltip(
                    ui.ctx(),
                    egui::LayerId::new(egui::Order::Tooltip, tooltip_id),
                    tooltip_id,
                    |ui| {
                        ui.label(egui::RichText::new("Hidden events:").strong());
                        for event in events.iter().skip(visible) {
                            let time_str = if event.all_day {
                                "All day".to_string()
                            } else {
                                event.start.format("%H:%M").to_string()
                            };
                            let label =
                                egui::RichText::new(format!("• {} - {}", time_str, event.title));
                            ui.label(if event.all_day && event_is_past(event, now) {
                                label.weak()
                            } else {
                                label
                            });
                        }
                        ui.label(egui::RichText::new("\nClick to view day").small().weak());
                    },
                );
            }

            // Check if clicked on "+X more"
            if response.clicked() && is_hovered {
                return (MonthViewAction::SwitchToDayView(date), None, None);
            }
        }

        // Context menu (extracted to month_context_menu module)
        let context_result = month_context_menu::render_cell_context_menu(
            ui,
            &response,
            rect,
            date,
            events,
            &pointer_event,
            &single_event_fallback,
            &pointer_hit,
            synced_event_ids,
            countdown_requests,
            active_countdown_events,
            database,
            show_event_dialog,
            event_dialog_date,
            event_dialog_recurrence,
            event_to_edit,
        );

        let delete_confirm_request = context_result.delete_confirm_request;
        let occurrence_to_edit = context_result.occurrence_to_edit;

        // Handle pending template selection (return action)
        if let Some(template_action) = context_result.template_action {
            return (template_action, delete_confirm_request, occurrence_to_edit);
        }

        // Double-click on event opens edit dialog, on empty space creates new event
        if response.double_clicked() {
            if let Some(event) = pointer_event.clone() {
                // Double-click on event - edit it
                if let Some(id) = event.id {
                    if is_synced_event(Some(id), synced_event_ids) {
                        return (
                            MonthViewAction::None,
                            delete_confirm_request,
                            occurrence_to_edit,
                        );
                    }
                    *show_event_dialog = true;
                    *event_to_edit = Some(id);
                    *event_dialog_date = Some(date);
                }
                return (
                    MonthViewAction::None,
                    delete_confirm_request,
                    occurrence_to_edit,
                );
            } else {
                // Double-click on empty space - create new event for this date
                *show_event_dialog = true;
                *event_dialog_date = Some(date);
                *event_dialog_recurrence = None;
                return (
                    MonthViewAction::None,
                    delete_confirm_request,
                    occurrence_to_edit,
                );
            }
        }

        // Single left-click anywhere in day cell switches to default view for that date
        if response.clicked() {
            return (
                MonthViewAction::SwitchToDefaultView(date),
                delete_confirm_request,
                occurrence_to_edit,
            );
        }

        (
            MonthViewAction::None,
            delete_confirm_request,
            occurrence_to_edit,
        )
    }
}
