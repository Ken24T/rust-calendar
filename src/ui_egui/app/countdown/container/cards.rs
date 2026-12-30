//! Paint the category toolbar and cards within the current viewport.
use super::super::card_rendering::{render_card_content, CardStyle, CardUiAction};
use super::super::container_layout::{
    ContainerLayout, CARD_PADDING, MIN_CARD_HEIGHT, MIN_CARD_WIDTH,
};
use super::super::frame::{drag_window, WindowFrame};
use super::super::tooltip::hint;
use super::interaction::DragState;
use super::{ContainerAction, ContainerWindow};
use crate::services::countdown::{ContainerSortMode, CountdownCardState, CountdownCategory};

impl ContainerWindow<'_> {
    pub(super) fn paint(
        &self,
        ctx: &egui::Context,
        layout: &mut ContainerLayout,
        drag: &mut DragState,
        style: &CardStyle,
        actions: &mut Vec<ContainerAction>,
    ) {
        let cards_only = self.frame == WindowFrame::CardsOnly;
        egui::CentralPanel::default()
            .frame(self.frame.panel())
            .show(ctx, |ui| {
                let ratio = style.scale.ratio;
                style.scale.style(ui);
                layout.padding = CARD_PADDING * ratio;
                layout.min_card_width = MIN_CARD_WIDTH * ratio;
                layout.min_card_height = MIN_CARD_HEIGHT * ratio;
                if let Some(cat) = self
                    .category
                    .filter(|_| self.toolbar_visible && !cards_only)
                {
                    render_container_header(
                        ui,
                        cat,
                        self.cards.len(),
                        drag.dragging(),
                        actions,
                        ratio,
                    );
                    if cat.is_collapsed {
                        drag.cancel();
                        return;
                    }
                }

                let available = ui.available_rect_before_wrap();
                if cards_only {
                    // Register the background first. Each card gets priority
                    // above it. Sensing clicks too prevents egui from giving
                    // a narrow gap to the nearest card's drag target.
                    let gaps = ui.interact(
                        available,
                        ui.id().with("move_group"),
                        egui::Sense::click_and_drag(),
                    );
                    drag_window(&gaps);
                }
                let ids: Vec<_> = self.cards.iter().map(|card| card.id).collect();
                layout.calculate_layout(available, &ids, self.layout().orientation);
                for &card in &self.cards {
                    let Some(rect) = layout.get_card_rect(card.id) else {
                        continue;
                    };
                    let response = ui.interact(
                        rect,
                        ui.make_persistent_id(("countdown", card.id.0)),
                        egui::Sense::click_and_drag(),
                    );
                    drag.observe(&response, card.id);
                    let clicked = render_card_content(
                        ui,
                        card,
                        &response,
                        style,
                        drag.active(card.id),
                        self.frame,
                        |ui| {
                            if self.category.is_some() && self.frame == WindowFrame::Normal {
                                toolbar_menu(ui, self.toolbar_visible, actions);
                            }
                        },
                    );
                    if let Some(action) = card_action(card, clicked) {
                        actions.push(action);
                    }
                }
                if let Some(action) =
                    drag.resolve(ui, layout, &ids, available, self.category, style)
                {
                    actions.push(action);
                }
            });
    }
}

fn toolbar_menu(ui: &mut egui::Ui, visible: bool, actions: &mut Vec<ContainerAction>) {
    let label = if visible {
        "Hide toolbars"
    } else {
        "Show toolbars"
    };
    let toggle = ui.button(label);
    hint(ui, &toggle, || "Applies to all category windows".into());
    if toggle.clicked() {
        actions.push(ContainerAction::SetToolbarsVisible(!visible));
        ui.close_menu();
    }
}

fn card_action(card: &CountdownCardState, action: CardUiAction) -> Option<ContainerAction> {
    let id = card.id;
    Some(match action {
        CardUiAction::None => return None,
        CardUiAction::Frame(action) => ContainerAction::Frame(action),
        CardUiAction::OpenSettings => ContainerAction::OpenSettings(id),
        CardUiAction::OpenEventDialog => ContainerAction::OpenEventDialog(id),
        CardUiAction::GoToDate => ContainerAction::GoToDate(card.start_at.date_naive()),
        CardUiAction::Delete => ContainerAction::DeleteCard(id),
        CardUiAction::Refresh => ContainerAction::RefreshCard(id),
        CardUiAction::ChangeCategory(category) => ContainerAction::ChangeCategory(id, category),
    })
}

/// Paint the stopwatch here so the native window title needs no emoji font.
fn stopwatch(ui: &mut egui::Ui, ratio: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(15., 16.) * ratio, egui::Sense::hover());
    let center = rect.center() + egui::vec2(0., 1.5) * ratio;
    let stroke = egui::Stroke::new(1.4_f32 * ratio, egui::Color32::from_gray(210));
    let painter = ui.painter();
    painter.circle_stroke(center, 5.6 * ratio, stroke);
    let point = |x, y| center + egui::vec2(x, y) * ratio;
    painter.line_segment([point(-1.8, -8.), point(1.8, -8.)], stroke);
    painter.line_segment([point(0., -8.), point(0., -6.)], stroke);
    painter.line_segment([point(4., -4.), point(5.5, -5.5)], stroke);
    painter.line_segment([center, point(1.6, -3.2)], stroke);
}

fn sort_controls(
    ui: &mut egui::Ui,
    mode: ContainerSortMode,
    ratio: f32,
) -> Option<ContainerSortMode> {
    use ContainerSortMode::{Date, Manual};
    let width = ui.available_width() / ratio;
    if width < 100. {
        let (label, icon, next, tip) = match mode {
            Date => (
                "Date",
                "📅",
                Manual,
                "Sorted by date. Click to enable manual reordering.",
            ),
            Manual => (
                "Manual",
                "✋",
                Date,
                "Manual order. Click to sort by event date.",
            ),
        };
        return ui
            .button(if width >= 58. { label } else { icon })
            .on_hover_text(tip)
            .clicked()
            .then_some(next);
    }

    let mut change = None;
    for (choice, label, hint) in [
        (
            Manual,
            "Manual",
            "Drag a card onto another card to reorder them.",
        ),
        (
            Date,
            "Date",
            "Sort by event date. Choose Manual to reorder cards.",
        ),
    ] {
        let button = if mode == choice {
            egui::Button::new(egui::RichText::new(label).color(egui::Color32::WHITE))
                .fill(egui::Color32::from_rgb(38, 99, 174))
        } else {
            egui::Button::new(label)
        };
        if ui.add(button).on_hover_text(hint).clicked() && choice != mode {
            change = Some(choice);
        }
    }
    change
}

fn render_container_header(
    ui: &mut egui::Ui,
    category: &CountdownCategory,
    card_count: usize,
    dragging: bool,
    actions: &mut Vec<ContainerAction>,
    ratio: f32,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0 * ratio;

        // Collapse/expand toggle
        let arrow = if category.is_collapsed { "▶" } else { "▼" };
        if ui
            .button(arrow)
            .on_hover_text(if category.is_collapsed {
                "Expand container"
            } else {
                "Collapse container"
            })
            .clicked()
        {
            actions.push(ContainerAction::ToggleCollapse(category.id));
        }

        let remaining = ui.available_width() / ratio;
        if remaining >= 105. {
            stopwatch(ui, ratio);
        }
        let hint = dragging && card_count > 1 && category.sort_mode == ContainerSortMode::Date;
        if hint && remaining >= 205. {
            let message = if remaining >= 265. {
                "Choose Manual to reorder"
            } else {
                "Use Manual"
            };
            ui.label(
                egui::RichText::new(message)
                    .size(11. * ratio)
                    .color(egui::Color32::WHITE),
            );
        } else if remaining >= 135. {
            let count = if remaining < 195. {
                card_count.to_string()
            } else {
                format!(
                    "{} card{}",
                    card_count,
                    if card_count == 1 { "" } else { "s" }
                )
            };
            ui.label(
                egui::RichText::new(count)
                    .size(11. * ratio)
                    .color(egui::Color32::from_gray(190)),
            );
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Quick-add button
            if ui
                .button("➕")
                .on_hover_text("Add a new countdown card in this category")
                .clicked()
            {
                actions.push(ContainerAction::QuickAddCard(category.id));
            }

            if let Some(new_mode) = sort_controls(ui, category.sort_mode, ratio) {
                actions.push(ContainerAction::SetSortMode(category.id, new_mode));
            }
        });
    });

    ui.add_space(2.0 * ratio);
}
