use super::super::geometry::{geometry_changed, geometry_from_viewport_info};
use super::super::windowing::WindowBackend;
use super::card_rendering::{render_card_content, CardStyle, CardUiAction};
use super::frame::{drag_window, WindowFrame};
use super::scale::CardScale;
use crate::services::countdown::{CountdownCardGeometry, CountdownCardState};
use crate::ui_egui::calendar_viewport;
use egui::{self, ViewportClass, ViewportId};
use std::time::Duration as StdDuration;

pub(super) const COUNTDOWN_SETTINGS_HEIGHT: f32 = 870.0;
pub(super) const COUNTDOWN_SETTINGS_MIN_WIDTH: f32 = 640.0;
const CARD_MIN_WIDTH: f32 = 20.0;
const CARD_MIN_HEIGHT: f32 = 20.0;

/// A desktop close request applies only to this countdown window. Layout
/// changes and card deletion require explicit actions in the calendar.
pub(super) fn minimize_on_close(ctx: &egui::Context, id: ViewportId) -> bool {
    // Embedded viewports can share the main window's input.
    if ctx.viewport_id() != id || !ctx.input(|i| i.viewport().close_requested()) {
        return false;
    }
    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    true
}

pub(super) fn viewport_builder_for_card(
    card: &CountdownCardState,
    backend: WindowBackend,
    scale: CardScale,
    frame: WindowFrame,
) -> egui::ViewportBuilder {
    let mut builder = frame
        .viewport(calendar_viewport())
        .with_title(card.event_title.clone())
        .with_resizable(true)
        .with_min_inner_size(egui::vec2(CARD_MIN_WIDTH, CARD_MIN_HEIGHT) * scale.ratio)
        .with_maximize_button(false)
        .with_inner_size(
            egui::vec2(
                card.geometry.width.max(CARD_MIN_WIDTH),
                card.geometry.height.max(CARD_MIN_HEIGHT),
            ) * scale.ratio,
        );

    if backend == WindowBackend::Wayland {
        return builder;
    }
    // Map every card immediately. A hidden child viewport may never receive
    // a second frame, even when its initial coordinates are already correct.
    builder = backend.position(builder, scale.viewport(card.geometry));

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
        // Keep an open editor independently accessible when cards leave the X11 taskbar.
        .with_window_type(egui::X11WindowType::Dialog)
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

pub(super) fn render_countdown_card_ui(
    ctx: &egui::Context,
    class: ViewportClass,
    viewport_id: ViewportId,
    card: &CountdownCardState,
    target_geometry: Option<CountdownCardGeometry>,
    style: &CardStyle,
    frame: WindowFrame,
) -> (CardUiAction, bool) {
    let mut geometry_settled = false;
    if let Some(target) = target_geometry {
        let target = style.scale.viewport(target);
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

    let render = |ui: &mut egui::Ui| {
        style.scale.style(ui);
        let rect = ui.available_rect_before_wrap();
        if !rect.is_finite() || !rect.is_positive() {
            return CardUiAction::None;
        }
        let movable = frame == WindowFrame::CardsOnly && class != ViewportClass::Embedded;
        let sense = if movable {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        };
        let response = ui.interact(rect, ui.make_persistent_id(card.id.0), sense);
        if movable {
            drag_window(&response);
        }
        render_card_content(ui, card, &response, style, false, frame, |_| {})
    };
    let action = if class == ViewportClass::Embedded {
        egui::Window::new(card.effective_title())
            .frame(egui::Frame::window(&ctx.style()).inner_margin(0.0))
            .collapsible(false)
            .resizable(true)
            .default_size(egui::vec2(card.geometry.width, card.geometry.height) * style.scale.ratio)
            .show(ctx, render)
            .and_then(|response| response.inner)
            .unwrap_or(CardUiAction::None)
    } else {
        egui::CentralPanel::default()
            .frame(frame.panel())
            .show(ctx, render)
            .inner
    };
    (action, geometry_settled)
}
