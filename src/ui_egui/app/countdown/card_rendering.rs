//! Shared painting and actions for standalone and grouped countdown cards.

use super::colors::CardColors;
use super::frame::{hint, FrameAction, WindowFrame};
use super::scale::CardScale;
use crate::services::countdown::{
    CountdownCardState, CountdownCardVisuals, CountdownCategoryId, CountdownNotificationConfig,
    CountdownService, MAX_DAYS_FONT_SIZE,
};
use chrono::{DateTime, Local};

// Card rendering constants
const CARD_ROUNDING: f32 = 8.0;
const CARD_MIN_COUNTDOWN_HEIGHT: f32 = 36.0;
const CARD_SPACING: f32 = 4.0;

/// Format the detailed countdown tooltip for a card
pub fn format_card_tooltip(card: &CountdownCardState, now: DateTime<Local>) -> String {
    let mut lines = Vec::new();

    // Event date range if available
    if let (Some(start), Some(end)) = (card.event_start, card.event_end) {
        let start_str = start.format("%d %b %Y %H:%M").to_string();
        let end_str = if start.date_naive() == end.date_naive() {
            // Same day - just show time for end
            end.format("%H:%M").to_string()
        } else {
            end.format("%d %b %Y %H:%M").to_string()
        };
        lines.push(format!("📅 {} - {}", start_str, end_str));
    }

    // Detailed countdown (DD:HH:MM)
    let duration = card.start_at.signed_duration_since(now);
    if duration.num_seconds() > 0 {
        let total_seconds = duration.num_seconds();
        let days = total_seconds / 86400;
        let hours = (total_seconds % 86400) / 3600;
        let minutes = (total_seconds % 3600) / 60;

        if days > 0 {
            lines.push(format!(
                "⏱ {}d {:02}h {:02}m remaining",
                days, hours, minutes
            ));
        } else if hours > 0 {
            lines.push(format!("⏱ {:02}h {:02}m remaining", hours, minutes));
        } else {
            lines.push(format!("⏱ {:02}m remaining", minutes));
        }
    } else {
        lines.push("⏱ Event has started!".to_string());
    }

    // Target time
    lines.push(format!(
        "🎯 Target: {}",
        card.start_at.format("%d %b %Y %H:%M")
    ));

    // Comment/description if present
    if let Some(body) = card
        .comment
        .as_ref()
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
    {
        lines.push(String::new()); // blank line
        lines.push(format!("📝 {}", body));
    }

    lines.join("\n")
}

/// Action from rendering a single card within the container
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardUiAction {
    None,
    Frame(FrameAction),
    OpenSettings,
    OpenEventDialog,
    GoToDate,
    Delete,
    Refresh,
    ChangeCategory(CountdownCategoryId),
}

/// Shared once per frame across all visible containers.
pub(super) struct CardStyle {
    pub scale: CardScale,
    now: DateTime<Local>,
    notifications: CountdownNotificationConfig,
    defaults: std::collections::HashMap<CountdownCategoryId, CountdownCardVisuals>,
    fallback: CountdownCardVisuals,
    pub categories: Vec<(CountdownCategoryId, String)>,
}

impl CardStyle {
    pub fn new(service: &CountdownService, scale: CardScale) -> Self {
        Self {
            scale,
            now: Local::now(),
            notifications: service.notification_config().clone(),
            defaults: service.effective_visual_defaults_map(),
            fallback: service.visual_defaults().clone(),
            categories: service
                .categories()
                .iter()
                .map(|c| (c.id, c.name.clone()))
                .collect(),
        }
    }
}

/// Paint a card. Its outer response owns both dragging and the context menu.
pub(super) fn render_card_content(
    ui: &mut egui::Ui,
    card: &CountdownCardState,
    response: &egui::Response,
    style: &CardStyle,
    is_being_dragged: bool,
    window_frame: WindowFrame,
    window_menu: impl FnOnce(&mut egui::Ui),
) -> CardUiAction {
    let ratio = style.scale.ratio;
    let rect = response.rect;
    let now = style.now;
    let visual_defaults = style
        .defaults
        .get(&card.category_id)
        .unwrap_or(&style.fallback);
    let mut colors =
        CardColors::for_card(ui.ctx(), card, visual_defaults, now, &style.notifications);
    if is_being_dragged {
        colors.stroke = egui::Stroke::new(3.0_f32, egui::Color32::from_rgb(100, 149, 237));
    }
    colors.stroke.width *= ratio;
    let title_font_size = card.visuals.title_font_size.max(12.0);
    let font_size = card.visuals.days_font_size.clamp(32.0, MAX_DAYS_FONT_SIZE);

    // Allocate the rect for this card
    let mut child_ui = ui.child_ui(rect, egui::Layout::top_down(egui::Align::LEFT), None);
    // A selectable title or number would steal the card's drag gesture.
    child_ui.style_mut().interaction.selectable_labels = false;
    // The title and number already account for CARD_SPACING. Extra widget
    // spacing would paint over the drag gap or clip the bottom corners.
    child_ui.spacing_mut().item_spacing.y = 0.;
    child_ui.set_clip_rect(ui.clip_rect().intersect(rect));

    let rounding = egui::Rounding::from(CARD_ROUNDING * ratio);
    ui.painter()
        .rect(rect, rounding, colors.body_bg, colors.stroke);

    child_ui.scope(|ui| {
        let width = rect.width() / ratio;
        let total_height = (rect.height() / ratio).max(60.0);

        let desired_title_height = (title_font_size * 1.4).clamp(22.0, 48.0);
        let max_title_height = (total_height - CARD_MIN_COUNTDOWN_HEIGHT - CARD_SPACING).max(20.0);
        let title_height = desired_title_height.min(max_title_height);
        let countdown_height =
            (total_height - title_height - CARD_SPACING).max(CARD_MIN_COUNTDOWN_HEIGHT);

        // Title bar
        let title_size = egui::vec2(width, title_height) * ratio;
        ui.allocate_ui_with_layout(
            title_size,
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
            |title_ui| {
                egui::Frame::none()
                    .fill(colors.title_bg)
                    .rounding(egui::Rounding {
                        nw: rounding.nw,
                        ne: rounding.ne,
                        sw: 0.0,
                        se: 0.0,
                    })
                    .show(title_ui, |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(card.effective_title())
                                        .color(colors.title_fg)
                                        .size(title_font_size * ratio)
                                        .strong(),
                                )
                                .truncate()
                                .wrap_mode(egui::TextWrapMode::Truncate),
                            );
                        });
                    });
            },
        );

        ui.add_space(CARD_SPACING * ratio);

        // Countdown number
        let countdown_size = egui::vec2(width, countdown_height) * ratio;
        ui.allocate_ui_with_layout(
            countdown_size,
            egui::Layout::centered_and_justified(egui::Direction::TopDown),
            |countdown_ui| {
                let duration = card.start_at.signed_duration_since(now);
                let total_hours = duration.num_hours();

                // Show HH:MM if less than 24 hours, otherwise show days
                let countdown_text = if (0..24).contains(&total_hours) {
                    let hours = total_hours;
                    let minutes = (duration.num_minutes() % 60).max(0);
                    format!("{:02}:{:02}", hours, minutes)
                } else if total_hours < 0 {
                    // Event has passed
                    "00:00".to_string()
                } else {
                    let days_remaining = (card.start_at.date_naive() - now.date_naive())
                        .num_days()
                        .max(0);
                    days_remaining.to_string()
                };

                // Calculate font size based on available space and number of characters
                let char_count = countdown_text.len();
                let available_width = width * 0.9;
                let estimated_text_width = font_size * 0.6 * char_count as f32;

                let adjusted_font_size = if estimated_text_width > available_width {
                    (available_width / (0.6 * char_count as f32))
                        .max(32.0)
                        .min(font_size)
                } else {
                    font_size
                };

                let countdown_response = countdown_ui.label(
                    egui::RichText::new(countdown_text)
                        .size(adjusted_font_size * ratio)
                        .color(colors.days_fg),
                );

                if countdown_response.hovered() && !countdown_ui.ctx().is_context_menu_open() {
                    hint(countdown_ui, &countdown_response, || {
                        format_card_tooltip(card, now)
                    });
                }
            },
        );
    });

    card_menu(response, card, style, window_frame, window_menu)
}

fn card_menu(
    response: &egui::Response,
    card: &CountdownCardState,
    style: &CardStyle,
    window_frame: WindowFrame,
    window_menu: impl FnOnce(&mut egui::Ui),
) -> CardUiAction {
    let categories = &style.categories;
    let mut action = CardUiAction::None;
    response.context_menu(|ui| {
        style.scale.style(ui);
        // The popup is confined to the card's native window, which can be
        // much shorter than the menu. Keep the last actions reachable.
        let space = ui.ctx().screen_rect().size() - ui.spacing().menu_margin.sum();
        ui.set_max_width(space.x.clamp(1., 190. * style.scale.ratio));
        egui::ScrollArea::vertical()
            .min_scrolled_height(1.)
            .max_height(space.y.max(1.))
            .show(ui, |ui| {
                if let Some(change) = window_frame.menu(ui) {
                    action = CardUiAction::Frame(change);
                }
                window_menu(ui);
                ui.separator();
                if card.event_id.is_some() && ui.button("📝 Edit event...").clicked() {
                    action = CardUiAction::OpenEventDialog;
                    ui.close_menu();
                }
                if ui.button("⚙ Card settings...").clicked() {
                    action = CardUiAction::OpenSettings;
                    ui.close_menu();
                }
                if ui.button("📅 Go to date").clicked() {
                    action = CardUiAction::GoToDate;
                    ui.close_menu();
                }
                if ui.button("🔄 Refresh countdown").clicked() {
                    action = CardUiAction::Refresh;
                    ui.close_menu();
                }
                if categories.len() > 1 {
                    ui.menu_button("📂 Move to category", |ui| {
                        for (cat_id, cat_name) in categories {
                            if *cat_id == card.category_id {
                                ui.label(egui::RichText::new(format!("✓ {cat_name}")).strong());
                            } else if ui.button(cat_name).clicked() {
                                action = CardUiAction::ChangeCategory(*cat_id);
                                ui.close_menu();
                            }
                        }
                    });
                }
                ui.separator();
                if ui.button("🗑 Delete card").clicked() {
                    action = CardUiAction::Delete;
                    ui.close_menu();
                }
            });
    });

    action
}
