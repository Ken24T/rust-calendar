//! Native viewport adapter for combined and per-category countdown windows.
mod cards;
mod interaction;

use super::super::{displays::Displays, geometry::scale_origin, windowing::WindowBackend};
use super::card_rendering::CardStyle;
use super::container_layout::{
    placement::WindowLayout, ContainerLayout, CONTAINER_MIN_HEIGHT, CONTAINER_MIN_WIDTH,
};
use super::frame::{FrameAction, WindowFrame};
use super::render::minimize_on_close;
use crate::services::countdown::{
    ContainerSortMode, CountdownCardGeometry, CountdownCardId, CountdownCardState,
    CountdownCategory, CountdownCategoryId, LayoutOrientation,
};
use crate::ui_egui::calendar_viewport;
use egui::{vec2, Context, Vec2, ViewportCommand, ViewportId};

/// Actions that can result from container UI interactions
#[derive(Debug, PartialEq)]
pub(super) enum ContainerAction {
    /// Reorder cards to the specified order
    ReorderCards(Vec<CountdownCardId>),
    /// Delete a specific card
    DeleteCard(CountdownCardId),
    /// Open settings for a specific card
    OpenSettings(CountdownCardId),
    /// Open the event dialog for a specific card
    OpenEventDialog(CountdownCardId),
    /// Navigate to a specific date in the calendar
    GoToDate(chrono::NaiveDate),
    /// Refresh a specific card
    RefreshCard(CountdownCardId),
    /// Change a card's category
    ChangeCategory(CountdownCardId, CountdownCategoryId),
    /// Container geometry changed
    GeometryChanged(CountdownCardGeometry),
    /// Toggle the collapsed state of this container's category
    ToggleCollapse(CountdownCategoryId),
    SetToolbarsVisible(bool),
    Frame(FrameAction),
    /// Set the sort mode for this container's category
    SetSortMode(CountdownCategoryId, ContainerSortMode),
    /// Quick-add a new card in this category
    QuickAddCard(CountdownCategoryId),
}

/// State belongs to one viewport and is discarded when that viewport closes.
#[derive(Default)]
pub(super) struct ContainerState {
    previous: Option<WindowLayout>,
    layout: ContainerLayout,
    drag: interaction::DragState,
    skip_measurements: u32,
}

impl ContainerState {
    pub fn reset_position(&mut self) {
        *self = Self {
            skip_measurements: 30,
            ..Default::default()
        };
    }
}

pub(super) struct ContainerWindow<'a> {
    pub category: Option<&'a CountdownCategory>,
    pub frame: WindowFrame,
    pub toolbar_visible: bool,
    pub cards: Vec<&'a CountdownCardState>,
    pub saved: Option<CountdownCardGeometry>,
    pub card_size: Vec2,
}

impl ContainerWindow<'_> {
    fn layout(&self) -> WindowLayout {
        WindowLayout {
            count: self.cards.len(),
            collapsed: self.category.is_some_and(|c| c.is_collapsed),
            orientation: self
                .category
                .map_or(LayoutOrientation::Auto, |c| c.orientation),
            card_size: self.card_size,
        }
    }

    pub fn show(
        &self,
        ctx: &Context,
        displays: &Displays,
        backend: WindowBackend,
        state: &mut ContainerState,
        style: &CardStyle,
    ) -> Vec<ContainerAction> {
        let (id, title, index) = match self.category {
            Some(cat) => (
                ViewportId::from_hash_of(format!("countdown_category_{}", cat.id.0)),
                // Native title bars can lack a stopwatch glyph. Draw the icon
                // in the category toolbar where we control the pixels.
                cat.name.clone(),
                cat.id.0 as usize,
            ),
            None => (
                ViewportId::from_hash_of("countdown_container"),
                "Countdown Cards".into(),
                1,
            ),
        };
        let frame = self.layout();
        let scale = style.scale;
        let zoom = scale.zoom;
        let saved = self.saved.map(|g| scale_origin(g, zoom.recip()));
        let plan = frame.plan(state.previous.replace(frame), saved);
        let placed = displays.place(ctx, id, plan.expanded, index, zoom);
        let size = plan.visible_size(placed);
        let mut builder = self
            .frame
            .viewport(calendar_viewport())
            .with_title(title)
            .with_resizable(true)
            .with_min_inner_size(vec2(CONTAINER_MIN_WIDTH, CONTAINER_MIN_HEIGHT) * scale.ratio);
        if plan.first {
            builder = backend
                .position(builder, scale.viewport(placed))
                .with_inner_size(size * scale.ratio);
        }
        if plan.resize {
            // Desktop size reports can lag behind a collapse or an expansion.
            state.skip_measurements = state.skip_measurements.max(2);
        }
        let mut actions = Vec::new();
        ctx.show_viewport_immediate(id, builder, |child, _| {
            if minimize_on_close(child, id) {
                return;
            }
            if plan.first && backend != WindowBackend::Wayland {
                child.send_viewport_cmd(ViewportCommand::OuterPosition(egui::pos2(
                    placed.x * scale.ratio,
                    placed.y * scale.ratio,
                )));
                child.send_viewport_cmd(ViewportCommand::InnerSize(size * scale.ratio));
            }

            // Keep the compositor in charge of Wayland positions. During
            // collapse its initial configure must also use the header size.
            let target = CountdownCardGeometry {
                width: size.x,
                height: size.y,
                ..placed
            };
            let measured = scale
                .measure(child, backend, self.frame, target)
                .filter(|_| {
                    if state.skip_measurements == 0 {
                        return true;
                    }
                    state.skip_measurements -= 1;
                    child.request_repaint();
                    false
                });
            if let Some(change) = plan.geometry_change(saved, placed, measured) {
                actions.push(ContainerAction::GeometryChanged(scale_origin(change, zoom)));
            }
            self.paint(
                child,
                &mut state.layout,
                &mut state.drag,
                style,
                &mut actions,
            );
        });

        // Existing immediate viewports honour resizes sent from their parent.
        if plan.resize && !plan.first {
            ctx.send_viewport_cmd_to(id, ViewportCommand::InnerSize(size * scale.ratio));
        }
        actions
    }
}

#[cfg(test)]
mod tests;
