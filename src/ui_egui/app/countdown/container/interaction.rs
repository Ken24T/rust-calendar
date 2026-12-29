//! Calculate one target for the live indicator and for the final drop.
//! Only the card identity survives across frames, never an old insertion index.
use super::super::card_rendering::CardStyle;
use super::super::container_layout::{calculate_insertion_indicator_rect, ContainerLayout};
use super::ContainerAction;
use crate::services::countdown::{
    ContainerSortMode, CountdownCardId as CardId, CountdownCategory,
    CountdownCategoryId as CategoryId,
};
use egui::{pos2, vec2, Color32, Pos2, Rect, Response, Ui};

#[derive(Default)]
pub(super) struct DragState {
    card: Option<CardId>,
}

impl DragState {
    pub fn observe(&mut self, response: &Response, card: CardId) {
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.card = Some(card);
        }
    }

    pub fn dragging(&self) -> bool {
        self.card.is_some()
    }

    pub fn active(&self, card: CardId) -> bool {
        self.card == Some(card)
    }

    pub fn cancel(&mut self) {
        self.card = None;
    }

    pub fn resolve(
        &mut self,
        ui: &Ui,
        layout: &ContainerLayout,
        order: &[CardId],
        available: Rect,
        category: Option<&CountdownCategory>,
        style: &CardStyle,
    ) -> Option<ContainerAction> {
        let card = self.card?;
        let (pos, released, cancel) = ui.input(|input| {
            let pointer = &input.pointer;
            // Several pointer events can arrive in one frame. A move after
            // mouse-up must not redirect a drop to another card or category.
            let release = input.events.iter().find_map(|event| match event {
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    pos,
                    ..
                } => Some(*pos),
                _ => None,
            });
            (
                release.or_else(|| pointer.interact_pos()),
                release.is_some(),
                !input.focused
                    || input.key_pressed(egui::Key::Escape)
                    || (!pointer.primary_down() && release.is_none()),
            )
        });
        let Some(from) = order.iter().position(|id| *id == card).filter(|_| !cancel) else {
            self.cancel();
            return None;
        };
        if released {
            self.cancel();
        }
        let ratio = style.scale.ratio;
        let strip =
            category.and_then(|cat| DropStrip::new(available, cat.id, &style.categories, ratio));
        let hovered = pos.and_then(|p| strip.as_ref()?.target(p));
        let manual = category.is_none_or(|cat| cat.sort_mode == ContainerSortMode::Manual);
        let insertion = pos
            .filter(|p| {
                manual
                    && available.contains(*p)
                    && strip.as_ref().is_none_or(|s| !s.bounds.contains(*p))
            })
            .map(|p| layout.calculate_insert_index(p, order, from))
            .filter(|before| *before != from && *before != from + 1);

        if released {
            if let Some(target) = hovered {
                return Some(ContainerAction::ChangeCategory(card, target));
            }
            let before = insertion?;
            let mut reordered = order.to_vec();
            reordered.remove(from);
            reordered.insert(before - usize::from(before > from), card);
            return Some(ContainerAction::ReorderCards(reordered));
        }
        // The category strip overlays the final card while dragging. Keep
        // the insertion line above it without shifting any card hit boxes.
        let mut indicator_area = available;
        if let Some(strip) = &strip {
            indicator_area.max.y = strip.bounds.top() - 2.0 * ratio;
        }
        if let Some(rect) = insertion.and_then(|index| {
            calculate_insertion_indicator_rect(layout, order, index, indicator_area)
        }) {
            ui.painter()
                .rect_filled(rect, 2.0 * ratio, Color32::from_rgb(100, 149, 237));
        }
        if let Some(strip) = strip {
            strip.paint(ui, hovered, ratio);
        }
        None
    }
}

struct DropStrip<'a> {
    bounds: Rect,
    buttons: Vec<(CategoryId, &'a str, Rect)>,
}

impl<'a> DropStrip<'a> {
    fn new(
        area: Rect,
        current: CategoryId,
        categories: &'a [(CategoryId, String)],
        ratio: f32,
    ) -> Option<Self> {
        let others = categories.iter().filter(|(id, _)| *id != current);
        let count = others.clone().count() as f32;
        if count == 0.0 {
            return None;
        }
        let to_ui = egui::emath::TSTransform::from_scaling(ratio);
        let area = to_ui.inverse().mul_rect(area);
        let bounds = Rect::from_min_size(
            pos2(area.left() + 4.0, area.bottom() - 36.0),
            vec2(area.width() - 8.0, 32.0),
        );
        let gap = 4.0_f32.min((bounds.width() - 8.0) / (2.0 * count));
        let spacing = gap * (count - 1.0);
        let width = ((bounds.width() - 8.0 - spacing) / count).min(180.0);
        let left = bounds.center().x - (width * count + spacing) * 0.5;
        let buttons = others
            .enumerate()
            .map(|(i, (id, name))| {
                let rect = Rect::from_min_size(
                    pos2(left + i as f32 * (width + gap), bounds.top() + 4.0),
                    vec2(width, 24.0),
                );
                (*id, name.as_str(), to_ui.mul_rect(rect))
            })
            .collect();
        Some(Self {
            bounds: to_ui.mul_rect(bounds),
            buttons,
        })
    }

    fn target(&self, pos: Pos2) -> Option<CategoryId> {
        self.buttons
            .iter()
            .find(|(_, _, rect)| rect.contains(pos))
            .map(|(id, _, _)| *id)
    }

    fn paint(&self, ui: &Ui, hovered: Option<CategoryId>, ratio: f32) {
        ui.painter().rect_filled(
            self.bounds,
            6.0 * ratio,
            Color32::from_rgba_unmultiplied(40, 40, 60, 210),
        );
        for &(id, name, rect) in &self.buttons {
            let bg = if hovered == Some(id) {
                Color32::from_rgb(80, 140, 220)
            } else {
                Color32::from_rgb(60, 60, 80)
            };
            let painter = ui.painter().with_clip_rect(rect);
            painter.rect_filled(rect, 4.0 * ratio, bg);
            painter.rect_stroke(
                rect,
                4.0 * ratio,
                egui::Stroke::new(1.0_f32 * ratio, Color32::from_gray(120)),
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("> {name}"),
                egui::FontId::proportional(12.0 * ratio),
                Color32::WHITE,
            );
        }
    }
}
