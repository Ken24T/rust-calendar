//! Shared window controls for individual cards and both container layouts.
use super::CountdownUiState;
use crate::services::countdown::{CountdownDisplayMode, CountdownService, CountdownWindow};
use egui::{CursorIcon, Ui, ViewportBuilder, ViewportCommand};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum WindowFrame {
    Normal,
    CardsOnly,
    Adjusting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FrameAction {
    CardsOnly(bool),
    Adjust(bool),
}

impl WindowFrame {
    pub fn new(enabled: bool, adjusting: bool) -> Self {
        match (enabled, adjusting) {
            (false, _) => Self::Normal,
            (true, true) => Self::Adjusting,
            (true, false) => Self::CardsOnly,
        }
    }

    pub fn viewport(self, builder: ViewportBuilder) -> ViewportBuilder {
        // Allocate an alpha-capable surface once. Switching presentation
        // keeps the same native window, including its monitor and geometry.
        builder
            .with_transparent(true)
            .with_decorations(self != Self::CardsOnly)
    }

    pub fn panel(self) -> egui::Frame {
        let frame = egui::Frame::none();
        if self == Self::CardsOnly {
            frame
        } else {
            frame.fill(egui::Color32::from_gray(30))
        }
    }

    pub fn menu(self, ui: &mut Ui) -> Option<FrameAction> {
        let mut enabled = self != Self::Normal;
        let toggle = ui.checkbox(&mut enabled, "Cards only");
        hint(ui, &toggle, || {
            "Drag the gaps to move a group. Drag a single card directly.".into()
        });
        let action = if toggle.changed() {
            FrameAction::CardsOnly(enabled)
        } else {
            let label = match self {
                Self::Normal => return None,
                Self::CardsOnly => "Show frame",
                Self::Adjusting => "Finish adjusting",
            };
            let adjust = ui.button(label);
            if self == Self::CardsOnly {
                hint(ui, &adjust, || {
                    "Show the frame temporarily to resize this window.".into()
                });
            }
            if !adjust.clicked() {
                return None;
            }
            FrameAction::Adjust(self == Self::CardsOnly)
        };
        ui.close_menu();
        Some(action)
    }
}

/// Let the desktop move this viewport, including across differently scaled
/// monitors. Start exactly once on a primary press owned by this response.
pub(super) fn drag_window(response: &egui::Response) {
    // An embedded child shares the calendar's viewport.
    if response.ctx.viewport_id() == egui::ViewportId::ROOT {
        return;
    }
    if response.hovered() {
        response.ctx.set_cursor_icon(CursorIcon::Grab);
    }
    if response.is_pointer_button_down_on()
        && response
            .ctx
            .input(|i| i.pointer.primary_pressed() && i.pointer.primary_down())
    {
        response.ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
}

/// An egui tooltip area can cover the pointer in a small native viewport,
/// intercepting the next press. Paint the hint without creating a hit target.
pub(super) fn hint(ui: &Ui, response: &egui::Response, text: impl FnOnce() -> String) {
    let Some(pointer) = response.hover_pos() else {
        return;
    };
    let ctx = ui.ctx();
    if ctx.is_using_pointer() {
        return;
    }
    let idle = ctx.input(|i| {
        i.pointer
            .time_since_last_movement()
            .min(i.time_since_last_scroll())
    });
    let remaining = ui.style().interaction.tooltip_delay - idle;
    if remaining > 0. {
        ctx.request_repaint_after_secs(remaining);
        return;
    }
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, response.id));
    let screen = ctx.screen_rect();
    let popup = egui::Frame::popup(ui.style());
    let margin = popup.total_margin();
    let width = ui
        .spacing()
        .tooltip_width
        .min(screen.width() - margin.sum().x)
        .max(1.);
    let color = ui.visuals().text_color();
    let galley = painter.layout(
        text(),
        egui::TextStyle::Body.resolve(ui.style()),
        color,
        width,
    );
    let size = galley.size() + margin.sum();
    let mut pos = pointer + egui::vec2(8., 16.);
    if pos.y + size.y > screen.bottom() {
        pos.y = pointer.y - size.y - 8.;
    }
    pos = pos.min(screen.max - size).max(screen.min);
    let rect = egui::Rect::from_min_size(pos, size);
    painter.add(popup.paint(rect));
    painter.galley((rect - margin).min, galley, color);
}

impl CountdownUiState {
    pub(super) fn apply_frame_action(
        &mut self,
        ctx: &egui::Context,
        service: &mut CountdownService,
        window: CountdownWindow,
        action: FrameAction,
    ) {
        match action {
            FrameAction::CardsOnly(enabled) => {
                self.adjusting.remove(&window);
                service.set_cards_only(window, enabled);
            }
            FrameAction::Adjust(true) => {
                self.adjusting.insert(window);
            }
            FrameAction::Adjust(false) => {
                self.adjusting.remove(&window);
            }
        }
        ctx.request_repaint();
    }

    /// The calendar menu remains reachable even for a tiny window, an empty
    /// category or a layout whose toolbar is hidden.
    pub(in crate::ui_egui::app) fn cards_only_menu(
        &mut self,
        ui: &mut Ui,
        service: &mut CountdownService,
    ) {
        let mut change = None;
        let mut option = |ui: &mut Ui, window, name: &str, mut enabled| {
            if ui.checkbox(&mut enabled, name).changed() {
                change = Some((window, enabled));
                ui.close_menu();
            }
        };
        match service.display_mode() {
            CountdownDisplayMode::Container => {
                option(
                    ui,
                    CountdownWindow::Shared,
                    "Cards only",
                    service.container_cards_only(),
                );
            }
            mode => {
                ui.menu_button("Cards only", |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(320.)
                        .show(ui, |ui| {
                            if mode == CountdownDisplayMode::CategoryContainers {
                                for cat in service.categories() {
                                    option(
                                        ui,
                                        CountdownWindow::Category(cat.id),
                                        &cat.name,
                                        cat.cards_only,
                                    );
                                }
                            } else {
                                for card in service.cards() {
                                    option(
                                        ui,
                                        CountdownWindow::Individual(card.id),
                                        card.effective_title(),
                                        card.cards_only,
                                    );
                                }
                                if service.cards().is_empty() {
                                    ui.weak("No countdown cards");
                                }
                            }
                        });
                });
            }
        }
        if let Some((window, enabled)) = change {
            self.apply_frame_action(ui.ctx(), service, window, FrameAction::CardsOnly(enabled));
        }
    }
}
