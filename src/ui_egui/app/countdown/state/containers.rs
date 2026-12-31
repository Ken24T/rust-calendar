//! Borrow cards while drawing each viewport. Apply actions only after the
//! complete frame so a category change cannot draw the same card twice.
use super::super::{
    card_rendering::CardStyle,
    container::{ContainerAction, ContainerWindow},
    frame::WindowFrame,
    scale::CardScale,
};
use super::{
    CountdownRenderResult, CountdownUiState, DeleteCardRequest, GoToDateRequest,
    OpenEventDialogRequest,
};
use crate::services::countdown::{
    ContainerSortMode, CountdownCategoryId, CountdownDisplayMode, CountdownService, CountdownWindow,
};
use crate::ui_egui::app::displays::Displays;
use chrono::Local;
use egui::{Context, Vec2};
use std::collections::{HashMap, HashSet};

impl CountdownUiState {
    pub(super) fn render_containers(
        &mut self,
        ctx: &Context,
        displays: &Displays,
        service: &mut CountdownService,
        card_size: Vec2,
        scale: CardScale,
    ) -> CountdownRenderResult {
        let mut result = CountdownRenderResult::default();
        if service.cards().is_empty() {
            self.reset_container_state();
            return result;
        }
        let mut actions = Vec::new();
        let mut visible = HashSet::new();
        let style = CardStyle::new(service, scale);
        let cards = service.ordered_cards();
        let backend = self.window_backend;
        let mut show = |window: ContainerWindow<'_>| {
            let id = window.category.map(|category| category.id);
            visible.insert(id);
            let state = self.containers.entry(id).or_default();
            let changes = window.show(ctx, displays, backend, state, &style);
            actions.extend(changes.into_iter().map(|action| (id, action)));
        };

        if service.display_mode() == CountdownDisplayMode::Container {
            show(ContainerWindow {
                category: None,
                frame: WindowFrame::new(
                    service.container_cards_only(),
                    self.adjusting.contains(&CountdownWindow::Shared),
                ),
                toolbar_visible: false,
                cards,
                saved: service.container_geometry(),
                card_size,
            });
        } else {
            let mut groups = HashMap::<_, Vec<_>>::new();
            for card in cards {
                groups.entry(card.category_id).or_default().push(card);
            }
            for category in service.categories() {
                let mut group = groups.remove(&category.id).unwrap_or_default();
                // A collapsed category consists only of its toolbar. Keep its
                // collapsed state when hiding it, without exposing its cards.
                let toolbar_visible = service.category_toolbars_visible();
                if (category.is_collapsed && !toolbar_visible)
                    || (!category.is_collapsed && group.is_empty())
                {
                    continue;
                }
                if category.sort_mode == ContainerSortMode::Date {
                    group.sort_by_key(|c| c.start_at);
                }
                let size = egui::vec2(category.default_card_width, category.default_card_height);
                show(ContainerWindow {
                    category: Some(category),
                    // A collapsed category has no card to right-click. Keep
                    // its normal expand control until it has cards on view.
                    frame: WindowFrame::new(
                        category.cards_only && !category.is_collapsed,
                        self.adjusting
                            .contains(&CountdownWindow::Category(category.id)),
                    ),
                    toolbar_visible,
                    cards: group,
                    saved: category.container_geometry,
                    card_size: size.max(card_size),
                });
            }
        }
        // An emptied category loses its native viewport. It needs a fresh
        // placement, with no pending drag, if it gains a card again.
        self.containers.retain(|key, _| visible.contains(key));
        for (category, action) in actions {
            self.apply_container_action(ctx, service, category, action, card_size, &mut result);
        }
        result
    }

    fn apply_container_action(
        &mut self,
        ctx: &Context,
        service: &mut CountdownService,
        category: Option<CountdownCategoryId>,
        action: ContainerAction,
        card_size: Vec2,
        result: &mut CountdownRenderResult,
    ) {
        use ContainerAction::*;
        match action {
            ReorderCards(order) => match category {
                Some(id) => service.reorder_category_cards(id, order),
                None => service.reorder_cards(order),
            },
            GeometryChanged(geometry) => match category {
                Some(id) => service.update_category_container_geometry(id, geometry),
                None => service.update_container_geometry(geometry),
            },
            DeleteCard(card_id) => {
                if let Some(card) = service.cards().iter().find(|c| c.id == card_id) {
                    result.delete_card_requests.push(DeleteCardRequest {
                        card_id,
                        card_title: card.event_title.clone(),
                    });
                }
                self.open_settings.remove(&card_id);
                self.settings_geometry.remove(&card_id);
                self.settings_needs_layout.remove(&card_id);
                self.settings_snapshots.remove(&card_id);
            }
            OpenSettings(id) | OpenEventDialog(id) => {
                let Some(card) = service.cards().iter().find(|c| c.id == id) else {
                    return;
                };
                if let Some(event_id) = card
                    .event_id
                    .filter(|_| matches!(action, OpenEventDialog(_)))
                {
                    result.event_dialog_requests.push(OpenEventDialogRequest {
                        event_id,
                        card_id: id,
                        visuals: card.visuals.clone(),
                    });
                } else {
                    self.open_settings_dialog(card, service);
                }
            }
            GoToDate(date) => result.go_to_date_requests.push(GoToDateRequest { date }),
            RefreshCard(_) => ctx.request_repaint(),
            ChangeCategory(card, target) => {
                service.set_card_category(card, target);
            }
            ToggleCollapse(id) => service.toggle_category_collapsed(id),
            Frame(change) => {
                let window = category.map_or(CountdownWindow::Shared, CountdownWindow::Category);
                self.apply_frame_action(ctx, service, window, change);
            }
            SetToolbarsVisible(visible) => {
                service.set_category_toolbars_visible(visible);
                ctx.request_repaint();
            }
            SetSortMode(id, mode) => service.set_category_sort_mode(id, mode),
            QuickAddCard(id) => {
                let start = Local::now() + chrono::Duration::days(7);
                service.create_card_in_category(
                    None,
                    "New Countdown",
                    start,
                    None,
                    None,
                    None,
                    None,
                    card_size.x,
                    card_size.y,
                    id,
                );
            }
        }
    }
}
