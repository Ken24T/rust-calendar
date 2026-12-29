use super::super::geometry::{geometry_changed, geometry_from_viewport_info};
use super::super::windowing::WindowBackend;
use super::colors::CardColors;
use super::container::format_card_tooltip;
use crate::services::countdown::{
    CountdownCardGeometry, CountdownCardState, CountdownCardVisuals, CountdownCategoryId,
    CountdownNotificationConfig, MAX_DAYS_FONT_SIZE,
};
use crate::ui_egui::calendar_viewport;
use chrono::{DateTime, Local};
use egui::{self, ViewportClass, ViewportId};
use std::time::Duration as StdDuration;

pub(super) const COUNTDOWN_SETTINGS_HEIGHT: f32 = 870.0;
pub(super) const COUNTDOWN_SETTINGS_MIN_WIDTH: f32 = 640.0;
const CARD_MIN_WIDTH: f32 = 20.0;
const CARD_MIN_HEIGHT: f32 = 20.0;

// Guard against infinite/invalid layout hints that can surface while a viewport is initializing.
fn resolve_dimension(value: f32, fallback: f32, min: f32) -> f32 {
    if value.is_finite() && value > 0.0 {
        value.max(min)
    } else {
        fallback.max(min)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CountdownCardUiAction {
    None,
    OpenSettings,
    OpenEventDialog,
    GoToDate,
    GeometrySettled,
    Delete,
    Refresh,
    ChangeCategory(CountdownCategoryId),
}

pub(super) fn viewport_builder_for_card(
    card: &CountdownCardState,
    backend: WindowBackend,
) -> egui::ViewportBuilder {
    let mut builder = calendar_viewport()
        .with_title(card.event_title.clone())
        .with_resizable(true)
        .with_transparent(false)
        .with_decorations(true)
        .with_min_inner_size(egui::vec2(CARD_MIN_WIDTH, CARD_MIN_HEIGHT))
        .with_minimize_button(false)
        .with_maximize_button(false)
        .with_inner_size(egui::vec2(
            card.geometry.width.max(CARD_MIN_WIDTH),
            card.geometry.height.max(CARD_MIN_HEIGHT),
        ));

    if backend == WindowBackend::Wayland {
        return builder;
    }
    // Map every card immediately. A hidden child viewport may never receive
    // a second frame, even when its initial coordinates are already correct.
    builder = backend.position(builder, card.geometry);

    if card.visuals.always_on_top {
        builder = builder.with_always_on_top();
    }

    builder
}

pub(super) fn viewport_builder_for_settings(
    geometry: Option<CountdownCardGeometry>,
    card: &CountdownCardState,
    backend: WindowBackend,
) -> egui::ViewportBuilder {
    let mut builder = calendar_viewport()
        .with_title(format!("Settings: {}", card.effective_title()))
        .with_resizable(true)
        .with_min_inner_size(egui::vec2(COUNTDOWN_SETTINGS_MIN_WIDTH, 400.0));

    if let Some(geometry) = geometry {
        builder = backend
            .position(builder, geometry)
            .with_inner_size(egui::vec2(
                geometry.width.max(COUNTDOWN_SETTINGS_MIN_WIDTH),
                geometry.height.clamp(400.0, COUNTDOWN_SETTINGS_HEIGHT),
            ));
    } else {
        builder = builder.with_inner_size(egui::vec2(
            COUNTDOWN_SETTINGS_MIN_WIDTH,
            COUNTDOWN_SETTINGS_HEIGHT,
        ));
    }

    builder
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_countdown_card_ui(
    ctx: &egui::Context,
    class: ViewportClass,
    viewport_id: ViewportId,
    card: &CountdownCardState,
    now: DateTime<Local>,
    target_geometry: Option<CountdownCardGeometry>,
    notification_config: &CountdownNotificationConfig,
    categories: &[(CountdownCategoryId, String)],
    effective_visual_defaults: &CountdownCardVisuals,
) -> CountdownCardUiAction {
    let colors = CardColors::for_card(
        ctx,
        card,
        effective_visual_defaults,
        now,
        notification_config,
    );
    let title_font_size = card.visuals.title_font_size.max(12.0);
    let font_size = card.visuals.days_font_size.clamp(32.0, MAX_DAYS_FONT_SIZE);

    let mut geometry_settled = false;
    if let Some(target) = target_geometry {
        let target_position = egui::pos2(target.x, target.y);
        let target_size = egui::vec2(target.width, target.height);
        ctx.send_viewport_cmd_to(
            viewport_id,
            egui::ViewportCommand::OuterPosition(target_position),
        );
        ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::InnerSize(target_size));

        geometry_settled = ctx.input(|input| {
            let info = input.viewport();
            geometry_from_viewport_info(info)
                .map(|current| !geometry_changed(target, current))
                .unwrap_or(false)
        });

        ctx.input(|input| {
            if let Some(current) = geometry_from_viewport_info(input.viewport()) {
                log::debug!(
                    "card {:?} target geometry {:?}, current viewport geometry {:?}",
                    card.id,
                    target,
                    current
                );
            }
        });

        if !geometry_settled {
            ctx.request_repaint_after(StdDuration::from_millis(16));
        }
    }

    struct RenderResult {
        action: CountdownCardUiAction,
    }

    let render = |ui: &mut egui::Ui| {
        let mut action = CountdownCardUiAction::None;
        let rounding = egui::Rounding::from(8.0);
        let frame = egui::Frame::none()
            .fill(colors.body_bg)
            .rounding(rounding)
            .stroke(colors.stroke);

        let inner = frame.show(ui, |ui| {
            let available = ui.available_size();
            let width = resolve_dimension(available.x, card.geometry.width, CARD_MIN_WIDTH);
            let total_height =
                resolve_dimension(available.y, card.geometry.height, CARD_MIN_HEIGHT).max(60.0);
            let spacing = 4.0;
            let min_countdown_height = 36.0;
            let desired_title_height = (title_font_size * 1.4).clamp(22.0, 48.0);
            let max_title_height = (total_height - min_countdown_height - spacing).max(20.0);
            let title_height = desired_title_height.min(max_title_height);
            let countdown_height =
                (total_height - title_height - spacing).max(min_countdown_height);

            let title_size = egui::vec2(width, title_height);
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
                                            .size(title_font_size)
                                            .strong(),
                                    )
                                    .truncate()
                                    .wrap_mode(egui::TextWrapMode::Truncate),
                                );
                            });
                        });
                },
            );

            ui.add_space(spacing);

            let countdown_size = egui::vec2(width, countdown_height);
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
                    let available_width = width * 0.9; // Leave 10% margin

                    // Estimate width per character (roughly 0.6 of font size for monospace digits)
                    let estimated_text_width = font_size * 0.6 * char_count as f32;

                    let adjusted_font_size = if estimated_text_width > available_width {
                        // Scale down to fit available width
                        (available_width / (0.6 * char_count as f32))
                            .max(32.0)
                            .min(font_size)
                    } else {
                        font_size
                    };

                    let countdown_response = countdown_ui.label(
                        egui::RichText::new(countdown_text)
                            .size(adjusted_font_size)
                            .color(colors.days_fg),
                    );

                    // Enhanced tooltip with event details and countdown
                    countdown_response.on_hover_ui_at_pointer(|ui| {
                        ui.label(format_card_tooltip(card, now));
                    });
                },
            );
        });

        inner.response.context_menu(|ui| {
            if card.event_id.is_some() && ui.button("📝 Edit event...").clicked() {
                action = CountdownCardUiAction::OpenEventDialog;
                ui.close_menu();
            }
            if ui.button("⚙ Card settings...").clicked() {
                action = CountdownCardUiAction::OpenSettings;
                ui.close_menu();
            }
            if ui.button("📅 Go to date").clicked() {
                action = CountdownCardUiAction::GoToDate;
                ui.close_menu();
            }
            if ui.button("🔄 Refresh countdown").clicked() {
                action = CountdownCardUiAction::Refresh;
                ui.close_menu();
            }
            if categories.len() > 1 {
                ui.menu_button("📂 Move to category", |ui| {
                    for (cat_id, cat_name) in categories {
                        if *cat_id == card.category_id {
                            ui.label(egui::RichText::new(format!("✓ {cat_name}")).strong());
                        } else if ui.button(cat_name).clicked() {
                            action = CountdownCardUiAction::ChangeCategory(*cat_id);
                            ui.close_menu();
                        }
                    }
                });
            }
            ui.separator();
            if ui.button("🗑 Delete card").clicked() {
                action = CountdownCardUiAction::Delete;
                ui.close_menu();
            }
        });

        RenderResult { action }
    };

    let result = match class {
        ViewportClass::Embedded => {
            let mut action = CountdownCardUiAction::None;
            egui::Window::new(card.effective_title())
                .collapsible(false)
                .resizable(true)
                .show(ctx, |ui| {
                    action = render(ui).action;
                });
            action
        }
        _ => {
            let mut output: Option<RenderResult> = None;
            egui::CentralPanel::default()
                .frame(egui::Frame::none().fill(colors.body_bg))
                .show(ctx, |ui| {
                    // Force the UI to respect the card's target geometry
                    ui.set_min_size(egui::vec2(card.geometry.width, card.geometry.height));
                    output = Some(render(ui));
                });

            output
                .map(|outcome| outcome.action)
                .unwrap_or(CountdownCardUiAction::None)
        }
    };

    if geometry_settled {
        CountdownCardUiAction::GeometrySettled
    } else {
        result
    }
}
