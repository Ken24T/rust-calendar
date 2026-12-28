use super::container::{render_container_window, ContainerAction, ContainerLayout, DragState};
use super::render::{render_countdown_card_ui, viewport_builder_for_card, CountdownCardUiAction};
use crate::services::countdown::{
    CardSettingsSnapshot, ContainerSortMode, CountdownCardGeometry, CountdownCardId,
    CountdownCardState, CountdownCardVisuals, CountdownCategoryId, CountdownDisplayMode,
    CountdownService, LayoutOrientation,
};
use chrono::Local;
use egui::{self, Context};
use std::collections::{HashMap, HashSet};

use super::super::geometry::{geometry_changed, viewport_info};
use super::super::windowing::WindowBackend;
use super::state_settings::default_settings_geometry_for;

/// A request to open the event dialog for a countdown card
#[derive(Debug, Clone)]
pub struct OpenEventDialogRequest {
    pub event_id: i64,
    pub card_id: CountdownCardId,
    pub visuals: CountdownCardVisuals,
}

/// A request to navigate to a specific date in the calendar
#[derive(Debug, Clone)]
pub struct GoToDateRequest {
    pub date: chrono::NaiveDate,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct CountdownRenderSnapshot {
    waiting_on_geometry: bool,
    geometry: CountdownCardGeometry,
}

#[derive(Default)]
pub(in super::super) struct CountdownUiState {
    pub(super) window_backend: WindowBackend,
    pending_geometry: HashMap<CountdownCardId, PendingGeometryState>,
    pub(super) open_settings: HashSet<CountdownCardId>,
    pub(super) settings_geometry: HashMap<CountdownCardId, CountdownCardGeometry>,
    pub(super) settings_needs_layout: HashSet<CountdownCardId>,
    pub(super) settings_snapshots: HashMap<CountdownCardId, CardSettingsSnapshot>,
    pub(super) render_log_state: HashMap<CountdownCardId, CountdownRenderSnapshot>,
    pub(super) pending_event_body_updates: Vec<(i64, Option<String>)>,
    geometry_samples: HashMap<CountdownCardId, GeometrySampleState>,
    // Container mode fields
    container_layout: ContainerLayout,
    container_drag_state: DragState,
    // Category containers mode — per-category layout and drag state
    category_layouts: HashMap<CountdownCategoryId, ContainerLayout>,
    category_drag_states: HashMap<CountdownCategoryId, DragState>,
    // Pending delete requests from settings dialogs
    pub(super) pending_delete_requests: Vec<DeleteCardRequest>,
    // Skip geometry updates for this many frames (used after reset)
    skip_geometry_frames: u32,
}

const MAX_PENDING_GEOMETRY_FRAMES: u32 = 120;
const GEOMETRY_STABILITY_FRAMES: u32 = 4;

/// Request to confirm countdown card deletion
#[derive(Debug, Clone)]
pub struct DeleteCardRequest {
    pub card_id: CountdownCardId,
    pub card_title: String,
}

/// Result of rendering countdown cards, containing various navigation requests
#[derive(Default)]
pub struct CountdownRenderResult {
    pub event_dialog_requests: Vec<OpenEventDialogRequest>,
    pub go_to_date_requests: Vec<GoToDateRequest>,
    pub delete_card_requests: Vec<DeleteCardRequest>,
}

impl CountdownUiState {
    pub(in super::super) fn new(service: &CountdownService, window_backend: WindowBackend) -> Self {
        let mut state = Self {
            window_backend,
            ..Self::default()
        };
        for card in service.cards() {
            state.mark_card_pending(card.id, card.geometry);
        }
        state
    }

    /// Reset container state so it will re-initialize on next render
    pub(in super::super) fn reset_container_state(&mut self) {
        self.container_layout.initialized = false;
    }

    /// Open the settings dialog for a card, taking a snapshot of its current
    /// state so that Cancel can revert the preview changes.
    fn open_settings_dialog(&mut self, card: &CountdownCardState, service: &CountdownService) {
        let card_id = card.id;
        // Only snapshot once per dialog session (idempotent on re-insert)
        if self.open_settings.insert(card_id) {
            if let Some(snapshot) = service.snapshot_card_settings(card_id) {
                self.settings_snapshots.insert(card_id, snapshot);
            }
        }
        let default_geometry = default_settings_geometry_for(card);
        self.settings_geometry
            .entry(card_id)
            .or_insert(default_geometry);
        self.settings_needs_layout.insert(card_id);
    }

    /// Full reset of all UI state when card positions are reset.
    /// This clears pending geometry, resets container layout completely,
    /// and clears any geometry sampling state to prevent flashing/feedback loops.
    ///
    /// IMPORTANT: We clear pending_geometry entirely (not re-populate it) so that
    /// cards render immediately at their new positions without the hide/show cycle
    /// that causes flickering.
    pub(in super::super) fn reset_all_ui_state(&mut self) {
        log::info!("Resetting all countdown UI state for position reset");

        // Completely reset container layout to default state
        self.container_layout = ContainerLayout::default();
        // Skip geometry change detection for 30 frames to let the window settle
        self.container_layout.skip_geometry_frames = 30;

        // Clear ALL pending geometry - do NOT re-populate!
        // This ensures cards render immediately at new positions without visibility toggling
        self.pending_geometry.clear();

        // Clear geometry sampling state
        self.geometry_samples.clear();

        // Clear render log state so next render logs fresh info
        self.render_log_state.clear();

        // Reset container drag state
        self.container_drag_state = DragState::default();

        // Reset category container state
        self.category_layouts.clear();
        self.category_drag_states.clear();

        // Skip geometry updates for individual cards too
        self.skip_geometry_frames = 30;
    }

    /// Drain pending delete requests from settings dialogs
    pub(in super::super) fn drain_delete_requests(&mut self) -> Vec<DeleteCardRequest> {
        std::mem::take(&mut self.pending_delete_requests)
    }

    pub(in super::super) fn mark_card_pending(
        &mut self,
        card_id: CountdownCardId,
        geometry: CountdownCardGeometry,
    ) {
        // Waiting for absolute coordinates on Wayland would never finish.
        if self.window_backend != WindowBackend::Wayland {
            self.pending_geometry
                .insert(card_id, PendingGeometryState::new(geometry));
        }
    }

    fn pending_geometry_target(
        &mut self,
        ctx: &Context,
        viewport_id: egui::ViewportId,
        card_id: CountdownCardId,
    ) -> Option<CountdownCardGeometry> {
        let state = self.pending_geometry.get_mut(&card_id)?;
        state.attempts += 1;
        if state.attempts < MAX_PENDING_GEOMETRY_FRAMES {
            return Some(state.target);
        }

        // Some window managers constrain the requested size or position.
        // Stop sending commands so the user can move and resize the card.
        log::warn!("Accepting desktop placement for countdown card {card_id:?}");
        self.clear_geometry_wait_state(&card_id);
        ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Visible(true));
        None
    }

    pub(in super::super) fn render_cards(
        &mut self,
        ctx: &Context,
        service: &mut CountdownService,
        default_card_width: f32,
        default_card_height: f32,
    ) -> CountdownRenderResult {
        // Branch based on display mode
        match service.display_mode() {
            CountdownDisplayMode::IndividualWindows => self.render_individual_windows(ctx, service),
            CountdownDisplayMode::Container => {
                self.render_container_mode(ctx, service, default_card_width, default_card_height)
            }
            CountdownDisplayMode::CategoryContainers => self.render_category_containers_mode(
                ctx,
                service,
                default_card_width,
                default_card_height,
            ),
        }
    }

    /// Render countdown cards in container mode (all cards in a single window)
    fn render_container_mode(
        &mut self,
        ctx: &Context,
        service: &mut CountdownService,
        default_card_width: f32,
        default_card_height: f32,
    ) -> CountdownRenderResult {
        let cards = service.cards().to_vec();

        // Don't show empty container - wait until there are cards to display
        if cards.is_empty() {
            return CountdownRenderResult::default();
        }

        let now = Local::now();
        let notification_config = service.notification_config().clone();
        let visual_defaults = service.visual_defaults().clone();
        let effective_defaults_map = service.effective_visual_defaults_map();
        let container_geometry = service.container_geometry();
        let card_order = service.card_order().to_vec();
        let categories: Vec<(CountdownCategoryId, String)> = service
            .categories()
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();

        let mut event_dialog_requests = Vec::new();
        let mut go_to_date_requests = Vec::new();

        // Render the container
        let actions = render_container_window(
            ctx,
            self.window_backend,
            &cards,
            &card_order,
            &mut self.container_layout,
            &mut self.container_drag_state,
            now,
            &notification_config,
            &effective_defaults_map,
            &visual_defaults,
            container_geometry,
            default_card_width,
            default_card_height,
            &categories,
            "Countdown Cards",
            "countdown_container",
            None,  // No cross-category drop zones in single-container mode
            false, // not collapsed
            ContainerSortMode::default(), // date sort
            LayoutOrientation::Auto, // auto-detect for single container
        );

        // Collect delete requests
        let mut delete_card_requests = Vec::new();

        // Process container actions
        for action in actions {
            match action {
                ContainerAction::None => {}
                ContainerAction::ReorderCards(new_order) => {
                    service.reorder_cards(new_order);
                }
                ContainerAction::DeleteCard(card_id) => {
                    log::info!("Delete confirmation requested for card {:?}", card_id);
                    if let Some(card) = cards.iter().find(|c| c.id == card_id) {
                        delete_card_requests.push(DeleteCardRequest {
                            card_id,
                            card_title: card.event_title.clone(),
                        });
                    }
                    // Clean up UI state (will be finalized if confirmed)
                    self.open_settings.remove(&card_id);
                    self.settings_geometry.remove(&card_id);
                    self.settings_needs_layout.remove(&card_id);
                    self.settings_snapshots.remove(&card_id);
                }
                ContainerAction::OpenSettings(card_id) => {
                    if let Some(card) = cards.iter().find(|c| c.id == card_id) {
                        self.open_settings_dialog(card, service);
                    }
                }
                ContainerAction::OpenEventDialog(card_id) => {
                    if let Some(card) = cards.iter().find(|c| c.id == card_id) {
                        if let Some(event_id) = card.event_id {
                            event_dialog_requests.push(OpenEventDialogRequest {
                                event_id,
                                card_id,
                                visuals: card.visuals.clone(),
                            });
                        } else {
                            // Fall back to card settings if no event
                            self.open_settings_dialog(card, service);
                        }
                    }
                }
                ContainerAction::GoToDate(date) => {
                    go_to_date_requests.push(GoToDateRequest { date });
                }
                ContainerAction::RefreshCard(_card_id) => {
                    ctx.request_repaint();
                }
                ContainerAction::GeometryChanged(geometry) => {
                    service.update_container_geometry(geometry);
                }
                ContainerAction::Closed => {
                    // User closed the container - switch back to individual windows mode
                    log::info!("Container closed, switching to individual windows mode");
                    service.set_display_mode(CountdownDisplayMode::IndividualWindows);
                    // Reset initialized flag so next open will re-apply stored geometry
                    self.container_layout.initialized = false;
                }
                ContainerAction::ChangeCategory(card_id, cat_id) => {
                    log::info!("Change category for card {:?} to {:?}", card_id, cat_id);
                    service.set_card_category(card_id, cat_id);
                }
                ContainerAction::ToggleCollapse(_)
                | ContainerAction::SetSortMode(_, _)
                | ContainerAction::QuickAddCard(_) => {
                    // These actions only apply in category containers mode
                }
            }
        }

        CountdownRenderResult {
            event_dialog_requests,
            go_to_date_requests,
            delete_card_requests,
        }
    }

    /// Render countdown cards in category containers mode — one container window per category.
    fn render_category_containers_mode(
        &mut self,
        ctx: &Context,
        service: &mut CountdownService,
        default_card_width: f32,
        default_card_height: f32,
    ) -> CountdownRenderResult {
        let all_cards = service.cards().to_vec();

        if all_cards.is_empty() {
            return CountdownRenderResult::default();
        }

        let now = Local::now();
        let notification_config = service.notification_config().clone();
        let visual_defaults = service.visual_defaults().clone();
        let effective_defaults_map = service.effective_visual_defaults_map();
        let categories: Vec<(CountdownCategoryId, String)> = service
            .categories()
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();

        // Snapshot per-category data so we can release the service borrow
        struct CategorySnapshot {
            id: CountdownCategoryId,
            name: String,
            container_geometry: Option<CountdownCardGeometry>,
            card_width: f32,
            card_height: f32,
            is_collapsed: bool,
            sort_mode: ContainerSortMode,
            orientation: LayoutOrientation,
        }

        let cat_snapshots: Vec<CategorySnapshot> = service
            .categories()
            .iter()
            .map(|c| CategorySnapshot {
                id: c.id,
                name: c.name.clone(),
                container_geometry: c.container_geometry,
                card_width: c.default_card_width,
                card_height: c.default_card_height,
                is_collapsed: c.is_collapsed,
                sort_mode: c.sort_mode,
                orientation: c.orientation,
            })
            .collect();

        let card_order = service.card_order().to_vec();

        let mut event_dialog_requests = Vec::new();
        let mut go_to_date_requests = Vec::new();
        let mut delete_card_requests = Vec::new();

        // Collect deferred actions to apply after rendering all categories
        let mut category_changes: Vec<(CountdownCardId, CountdownCategoryId)> = Vec::new();
        let mut geometry_updates: Vec<(CountdownCategoryId, CountdownCardGeometry)> = Vec::new();
        let mut reorder_updates: Vec<Vec<CountdownCardId>> = Vec::new();
        let mut closed_categories: Vec<CountdownCategoryId> = Vec::new();
        let mut toggle_collapses: Vec<CountdownCategoryId> = Vec::new();
        let mut sort_mode_updates: Vec<(CountdownCategoryId, ContainerSortMode)> = Vec::new();
        let mut quick_add_categories: Vec<CountdownCategoryId> = Vec::new();

        for cat_snap in &cat_snapshots {
            // Filter cards for this category
            let cat_cards: Vec<CountdownCardState> = all_cards
                .iter()
                .filter(|c| c.category_id == cat_snap.id)
                .cloned()
                .collect();

            // Skip categories with no cards (unless collapsed — still show the header)
            if cat_cards.is_empty() && !cat_snap.is_collapsed {
                continue;
            }

            // Build per-category card order respecting sort mode
            let cat_card_order: Vec<CountdownCardId> = match cat_snap.sort_mode {
                ContainerSortMode::Date => {
                    // Sort by start_at date ascending
                    let mut sorted = cat_cards.clone();
                    sorted.sort_by_key(|c| c.start_at);
                    sorted.iter().map(|c| c.id).collect()
                }
                ContainerSortMode::Manual => {
                    // Preserve global ordering, filtered to this category
                    if card_order.is_empty() {
                        cat_cards.iter().map(|c| c.id).collect()
                    } else {
                        card_order
                            .iter()
                            .filter(|id| cat_cards.iter().any(|c| c.id == **id))
                            .copied()
                            .collect()
                    }
                }
            };

            // Get or create per-category layout and drag state
            let layout = self.category_layouts.entry(cat_snap.id).or_default();
            let drag_state = self.category_drag_states.entry(cat_snap.id).or_default();

            let window_title = format!("⏱ {}", cat_snap.name);
            let viewport_id_suffix = format!("countdown_category_{}", cat_snap.id.0);

            let actions = render_container_window(
                ctx,
                self.window_backend,
                &cat_cards,
                &cat_card_order,
                layout,
                drag_state,
                now,
                &notification_config,
                &effective_defaults_map,
                &visual_defaults,
                cat_snap.container_geometry,
                cat_snap.card_width.max(default_card_width),
                cat_snap.card_height.max(default_card_height),
                &categories,
                &window_title,
                &viewport_id_suffix,
                Some(cat_snap.id),
                cat_snap.is_collapsed,
                cat_snap.sort_mode,
                cat_snap.orientation,
            );

            // Process container actions for this category
            for action in actions {
                match action {
                    ContainerAction::None => {}
                    ContainerAction::ReorderCards(new_order) => {
                        reorder_updates.push(new_order);
                    }
                    ContainerAction::DeleteCard(card_id) => {
                        log::info!(
                            "Delete requested for card {:?} in category {:?}",
                            card_id,
                            cat_snap.id
                        );
                        if let Some(card) = cat_cards.iter().find(|c| c.id == card_id) {
                            delete_card_requests.push(DeleteCardRequest {
                                card_id,
                                card_title: card.event_title.clone(),
                            });
                        }
                        self.open_settings.remove(&card_id);
                        self.settings_geometry.remove(&card_id);
                        self.settings_needs_layout.remove(&card_id);
                        self.settings_snapshots.remove(&card_id);
                    }
                    ContainerAction::OpenSettings(card_id) => {
                        if let Some(card) = cat_cards.iter().find(|c| c.id == card_id) {
                            self.open_settings_dialog(card, service);
                        }
                    }
                    ContainerAction::OpenEventDialog(card_id) => {
                        if let Some(card) = cat_cards.iter().find(|c| c.id == card_id) {
                            if let Some(event_id) = card.event_id {
                                event_dialog_requests.push(OpenEventDialogRequest {
                                    event_id,
                                    card_id,
                                    visuals: card.visuals.clone(),
                                });
                            } else {
                                self.open_settings_dialog(card, service);
                            }
                        }
                    }
                    ContainerAction::GoToDate(date) => {
                        go_to_date_requests.push(GoToDateRequest { date });
                    }
                    ContainerAction::RefreshCard(_) => {
                        ctx.request_repaint();
                    }
                    ContainerAction::GeometryChanged(geometry) => {
                        geometry_updates.push((cat_snap.id, geometry));
                    }
                    ContainerAction::Closed => {
                        closed_categories.push(cat_snap.id);
                    }
                    ContainerAction::ChangeCategory(card_id, cat_id) => {
                        log::info!("Change category for card {:?} to {:?}", card_id, cat_id);
                        category_changes.push((card_id, cat_id));
                    }
                    ContainerAction::ToggleCollapse(cat_id) => {
                        toggle_collapses.push(cat_id);
                    }
                    ContainerAction::SetSortMode(cat_id, mode) => {
                        sort_mode_updates.push((cat_id, mode));
                    }
                    ContainerAction::QuickAddCard(cat_id) => {
                        quick_add_categories.push(cat_id);
                    }
                }
            }
        }

        // Apply deferred mutations
        for (card_id, cat_id) in category_changes {
            service.set_card_category(card_id, cat_id);
        }
        for (cat_id, geometry) in geometry_updates {
            service.update_category_container_geometry(cat_id, geometry);
        }
        for new_order in reorder_updates {
            service.reorder_cards(new_order);
        }
        for cat_id in toggle_collapses {
            service.toggle_category_collapsed(cat_id);
        }
        for (cat_id, mode) in sort_mode_updates {
            service.set_category_sort_mode(cat_id, mode);
        }
        for cat_id in quick_add_categories {
            let start = Local::now() + chrono::Duration::days(7);
            service.create_card_in_category(
                None,
                "New Countdown",
                start,
                None,
                None,
                None,
                None,
                default_card_width,
                default_card_height,
                cat_id,
            );
        }
        // If any category container was closed, switch back to individual windows
        if !closed_categories.is_empty() {
            log::info!("Category container(s) closed, switching to individual windows mode");
            service.set_display_mode(CountdownDisplayMode::IndividualWindows);
            // Reset category layouts so next open will re-apply stored geometry
            self.category_layouts.clear();
            self.category_drag_states.clear();
        }

        CountdownRenderResult {
            event_dialog_requests,
            go_to_date_requests,
            delete_card_requests,
        }
    }

    /// Render countdown cards as individual windows (original behavior)
    fn render_individual_windows(
        &mut self,
        ctx: &Context,
        service: &mut CountdownService,
    ) -> CountdownRenderResult {
        let cards = service.cards().to_vec();

        if cards.is_empty() {
            return CountdownRenderResult::default();
        }

        // Decrement skip counter at start of frame
        let skip_geometry_updates = self.skip_geometry_frames > 0;
        if self.skip_geometry_frames > 0 {
            self.skip_geometry_frames -= 1;
        }

        let now = Local::now();
        let mut removals = Vec::new();
        let mut event_dialog_requests = Vec::new();
        let mut go_to_date_requests = Vec::new();
        let mut delete_card_requests = Vec::new();

        // Build category list for context menus
        let categories: Vec<(CountdownCategoryId, String)> = service
            .categories()
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();

        // Pre-compute effective visual defaults per category for three-tier inheritance
        let effective_defaults_map = service.effective_visual_defaults_map();

        let mut category_changes: Vec<(CountdownCardId, CountdownCategoryId)> = Vec::new();

        for card in cards {
            let viewport_id = egui::ViewportId::from_hash_of(("countdown_card", card.id.0));
            let target_geometry = self.pending_geometry_target(ctx, viewport_id, card.id);
            let waiting_on_geometry = target_geometry.is_some();
            let snapshot = CountdownRenderSnapshot {
                waiting_on_geometry,
                geometry: card.geometry,
            };
            let should_log = self
                .render_log_state
                .get(&card.id)
                .map(|last| last != &snapshot)
                .unwrap_or(true);
            if should_log {
                log::debug!(
                    "rendering card {:?} title='{}' waiting={} geom={:?}",
                    card.id,
                    card.effective_title(),
                    waiting_on_geometry,
                    card.geometry
                );
                self.render_log_state.insert(card.id, snapshot);
            }

            let backend = self.window_backend;
            let builder = viewport_builder_for_card(&card, waiting_on_geometry, backend);
            let card_clone = card.clone();
            let notification_config = service.notification_config().clone();
            let categories_clone = categories.clone();
            let card_effective_defaults = effective_defaults_map
                .get(&card.category_id)
                .cloned()
                .unwrap_or_else(|| service.visual_defaults().clone());
            let (action, measured) =
                ctx.show_viewport_immediate(viewport_id, builder, move |child_ctx, class| {
                    let measured = backend.measure(child_ctx, Some(card_clone.geometry));
                    let action = render_countdown_card_ui(
                        child_ctx,
                        class,
                        viewport_id,
                        &card_clone,
                        now,
                        target_geometry,
                        &notification_config,
                        &categories_clone,
                        &card_effective_defaults,
                    );
                    (action, measured)
                });

            let viewport_info = viewport_info(ctx, viewport_id);
            let close_via_window = viewport_info
                .as_ref()
                .map(|info| info.close_requested())
                .unwrap_or(false);
            let queued_close = close_via_window;

            match action {
                CountdownCardUiAction::None => {}
                CountdownCardUiAction::Delete => {
                    log::info!(
                        "Delete confirmation requested for card {:?} (event {:?})",
                        card.id,
                        card.event_id
                    );
                    delete_card_requests.push(DeleteCardRequest {
                        card_id: card.id,
                        card_title: card.event_title.clone(),
                    });
                }
                CountdownCardUiAction::OpenSettings => {
                    self.open_settings_dialog(&card, service);
                }
                CountdownCardUiAction::OpenEventDialog => {
                    if let Some(event_id) = card.event_id {
                        event_dialog_requests.push(OpenEventDialogRequest {
                            event_id,
                            card_id: card.id,
                            visuals: card.visuals.clone(),
                        });
                    } else {
                        // Fall back to card settings if no event
                        self.open_settings_dialog(&card, service);
                    }
                }
                CountdownCardUiAction::GeometrySettled => {
                    self.clear_geometry_wait_state(&card.id);
                    log::debug!("card {:?} geometry settled", card.id);
                    ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd_to(viewport_id, egui::ViewportCommand::Focus);
                }
                CountdownCardUiAction::GoToDate => {
                    go_to_date_requests.push(GoToDateRequest {
                        date: card.start_at.date_naive(),
                    });
                }
                CountdownCardUiAction::Refresh => {
                    log::info!("Refresh action triggered for card {:?}", card.id);
                    ctx.request_repaint();
                }
                CountdownCardUiAction::ChangeCategory(cat_id) => {
                    log::info!("Change category for card {:?} to {:?}", card.id, cat_id);
                    category_changes.push((card.id, cat_id));
                }
            }

            if queued_close {
                removals.push(card.id);
                continue;
            }

            // Measure the child itself. On Wayland the parent's viewport map
            // has no global rect, even while the user is resizing the card.
            if !skip_geometry_updates && !waiting_on_geometry {
                if let Some(current) = measured {
                    if self.record_geometry_sample(card.id, current)
                        && geometry_changed(card.geometry, current)
                    {
                        service.queue_geometry_update(card.id, current);
                    }
                }
            }
        }

        for id in removals {
            log::info!("Processing removal for card {:?}", id);
            service.remove_card(id);
            self.open_settings.remove(&id);
            self.settings_geometry.remove(&id);
            self.settings_needs_layout.remove(&id);
            self.settings_snapshots.remove(&id);
            self.clear_geometry_wait_state(&id);
            self.render_log_state.remove(&id);
            self.geometry_samples.remove(&id);
        }

        // Apply deferred category changes
        for (card_id, cat_id) in category_changes {
            service.set_card_category(card_id, cat_id);
        }

        service.flush_geometry_updates();

        CountdownRenderResult {
            event_dialog_requests,
            go_to_date_requests,
            delete_card_requests,
        }
    }

    pub(in super::super) fn drain_pending_event_bodies(&mut self) -> Vec<(i64, Option<String>)> {
        std::mem::take(&mut self.pending_event_body_updates)
    }

    pub(in super::super) fn close_all_viewports(
        &mut self,
        ctx: &Context,
        service: &CountdownService,
    ) {
        for card in service.cards() {
            let card_viewport_id = egui::ViewportId::from_hash_of(("countdown_card", card.id.0));
            ctx.send_viewport_cmd_to(card_viewport_id, egui::ViewportCommand::Close);

            let settings_viewport_id =
                egui::ViewportId::from_hash_of(("countdown_settings", card.id.0));
            ctx.send_viewport_cmd_to(settings_viewport_id, egui::ViewportCommand::Close);
        }

        let container_viewport_id = egui::ViewportId::from_hash_of("countdown_container");
        ctx.send_viewport_cmd_to(container_viewport_id, egui::ViewportCommand::Close);

        for category in service.categories() {
            let category_viewport_id =
                egui::ViewportId::from_hash_of(format!("countdown_category_{}", category.id.0));
            ctx.send_viewport_cmd_to(category_viewport_id, egui::ViewportCommand::Close);
        }

        self.open_settings.clear();
        self.settings_geometry.clear();
        self.settings_needs_layout.clear();
        self.settings_snapshots.clear();
        self.pending_delete_requests.clear();
    }

    pub(in super::super) fn prepare_viewports_for_show(&mut self, service: &CountdownService) {
        self.pending_geometry.clear();
        self.geometry_samples.clear();
        self.render_log_state.clear();
        self.pending_delete_requests.clear();
        self.skip_geometry_frames = 0;

        self.container_layout.initialized = false;
        self.container_drag_state = DragState::default();
        self.category_layouts.clear();
        self.category_drag_states.clear();

        for card in service.cards() {
            self.mark_card_pending(card.id, card.geometry);
        }
    }

    pub(super) fn clear_geometry_wait_state(&mut self, card_id: &CountdownCardId) {
        self.pending_geometry.remove(card_id);
        self.geometry_samples.remove(card_id);
    }
    fn record_geometry_sample(
        &mut self,
        card_id: CountdownCardId,
        sample: CountdownCardGeometry,
    ) -> bool {
        let entry = self
            .geometry_samples
            .entry(card_id)
            .or_insert_with(|| GeometrySampleState::new(sample));

        // Check if we have a target geometry we're trying to enforce
        let target = self.pending_geometry.get(&card_id).map(|p| p.target);

        if geometry_changed(entry.last, sample) {
            log::debug!(
                "card {:?} geometry sample changed {:?} -> {:?}; resetting stability",
                card_id,
                entry.last,
                sample
            );
            entry.last = sample;
            entry.stable_frames = 1;
            entry.delivered = false;
            return false;
        }

        // If we have a target geometry, only accept stability if the sample matches the target
        // This prevents accepting geometry that was forced by the OS/window manager
        if let Some(target_geom) = target {
            let size_matches = (sample.width - target_geom.width).abs() < 5.0
                && (sample.height - target_geom.height).abs() < 5.0;

            if !size_matches {
                log::debug!(
                    "card {:?} geometry stable at {:?} but doesn't match target {:?}; continuing to enforce",
                    card_id,
                    sample,
                    target_geom
                );
                // Keep resetting stability so we don't accept the wrong size
                entry.stable_frames = 1;
                return false;
            }
        }

        if entry.stable_frames < GEOMETRY_STABILITY_FRAMES {
            entry.stable_frames += 1;
            log::debug!(
                "card {:?} geometry holding steady (frame {}/{})",
                card_id,
                entry.stable_frames,
                GEOMETRY_STABILITY_FRAMES
            );
            return false;
        }

        if entry.delivered {
            return false;
        }

        log::debug!(
            "card {:?} geometry considered stable enough to persist {:?}",
            card_id,
            entry.last
        );
        entry.delivered = true;
        true
    }
}

#[derive(Clone, Copy)]
struct GeometrySampleState {
    last: CountdownCardGeometry,
    stable_frames: u32,
    delivered: bool,
}

impl GeometrySampleState {
    fn new(sample: CountdownCardGeometry) -> Self {
        Self {
            last: sample,
            stable_frames: 1,
            delivered: false,
        }
    }
}

#[derive(Clone, Copy)]
struct PendingGeometryState {
    target: CountdownCardGeometry,
    attempts: u32,
}

impl PendingGeometryState {
    fn new(target: CountdownCardGeometry) -> Self {
        Self {
            target,
            attempts: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_is_skipped_on_wayland_and_bounded_on_x11() {
        let mut service = CountdownService::new();
        let id = service.create_card(
            None,
            "Meeting",
            Local::now(),
            None,
            None,
            None,
            None,
            200.0,
            120.0,
        );
        let geometry = service.cards()[0].geometry;
        let mut wayland = CountdownUiState::new(&service, WindowBackend::Wayland);
        assert!(wayland.pending_geometry.is_empty());
        wayland.prepare_viewports_for_show(&service);
        wayland.mark_card_pending(id, geometry);
        assert!(wayland.pending_geometry.is_empty());

        let mut x11 = CountdownUiState::new(&service, WindowBackend::X11);
        let ctx = Context::default();
        let viewport = egui::ViewportId::from_hash_of(("countdown_card", id.0));
        for _ in 1..MAX_PENDING_GEOMETRY_FRAMES {
            assert_eq!(
                x11.pending_geometry_target(&ctx, viewport, id),
                Some(geometry)
            );
        }
        assert_eq!(x11.pending_geometry_target(&ctx, viewport, id), None);
        assert!(x11.pending_geometry.is_empty());
    }
}
