//! Drive the real card labels and drag targets at 125% without a display.
use super::*;
use crate::services::countdown::CountdownService;
use chrono::{Duration, Local};
use egui::{pos2, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

struct Fixture {
    ctx: Context,
    service: CountdownService,
    state: ContainerState,
    presentation: WindowFrame,
    moved_window: bool,
    category: Option<CountdownCategoryId>,
    ids: [CountdownCardId; 3],
    size: Vec2,
    labels: std::collections::HashMap<String, Pos2>,
    shapes: Vec<egui::epaint::ClippedShape>,
}

impl Fixture {
    fn new(mode: Option<ContainerSortMode>, orientation: LayoutOrientation) -> Self {
        let mut service = CountdownService::new();
        let first = service
            .add_category(CountdownCategory {
                orientation,
                ..Default::default()
            })
            .id;
        service.add_category(CountdownCategory {
            name: "Projects".into(),
            ..Default::default()
        });
        let category = mode.map(|sort| {
            service.set_category_sort_mode(first, sort);
            first
        });
        let ids = [1, 2, 3].map(|days| {
            service.create_card_in_category(
                None,
                "Planning",
                Local::now() + Duration::days(days),
                None,
                None,
                None,
                None,
                120.,
                110.,
                first,
            )
        });
        let size = match orientation {
            LayoutOrientation::Landscape => vec2(720., 220.),
            _ => vec2(270., 470.),
        };
        let mut f = Self {
            ctx: Context::default(),
            service,
            state: ContainerState::default(),
            presentation: WindowFrame::Normal,
            moved_window: false,
            category,
            ids,
            size,
            labels: Default::default(),
            shapes: Vec::new(),
        };
        f.frame(vec![]);
        f.frame(vec![]);
        f
    }

    fn frame(&mut self, events: Vec<Event>) -> Vec<ContainerAction> {
        let id = ViewportId::from_hash_of("test_container");
        let mut input = RawInput {
            viewport_id: id,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            events,
            ..Default::default()
        };
        input
            .viewports
            .entry(id)
            .or_default()
            .native_pixels_per_point = Some(1.25);
        let window = ContainerWindow {
            frame: self.presentation,
            toolbar_visible: self.service.category_toolbars_visible(),
            category: self
                .category
                .and_then(|id| self.service.categories().iter().find(|cat| cat.id == id)),
            cards: self.service.ordered_cards(),
            saved: None,
            card_size: vec2(120., 110.),
        };
        let style = CardStyle::new(
            &self.service,
            super::super::scale::CardScale::new(&self.ctx, 100),
        );
        let mut actions = Vec::new();
        let output = self.ctx.run(input, |ctx| {
            window.paint(
                ctx,
                &mut self.state.layout,
                &mut self.state.drag,
                &style,
                &mut actions,
            )
        });
        self.moved_window = output.viewport_output[&id]
            .commands
            .contains(&ViewportCommand::StartDrag);
        self.labels.clear();
        self.shapes = output.shapes;
        for clipped in &self.shapes {
            if let egui::Shape::Text(text) = &clipped.shape {
                self.labels.insert(
                    text.galley.text().into(),
                    text.visual_bounding_rect().center(),
                );
            }
        }
        actions
    }

    fn button(&mut self, pos: Pos2, pressed: bool) -> Vec<ContainerAction> {
        self.frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ])
    }

    fn start(&mut self, index: usize, title: bool) {
        let id = self.ids[index];
        let rect = self.state.layout.get_card_rect(id).unwrap();
        let p = if title {
            rect.center_top() + vec2(0., 14.)
        } else {
            rect.center()
        };
        assert!(self.button(p, true).is_empty());
        assert!(!self.moved_window);
        assert!(self
            .frame(vec![Event::PointerMoved(p + vec2(15., 0.))])
            .is_empty());
        assert!(self.state.drag.active(id));
    }

    fn menu(&mut self, pos: Pos2, label: &str) -> Vec<ContainerAction> {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
            assert!(!self.moved_window);
        }
        self.frame(vec![]);
        let toggle = self.labels[label];
        self.button(toggle, true);
        assert!(!self.moved_window);
        self.button(toggle, false)
    }
}

#[test]
fn callout_follows_the_hovered_card_across_light_and_dark_neighbours() {
    use crate::services::countdown::RgbaColor;
    use egui::{Color32, Shape};

    for mode in [None, Some(ContainerSortMode::Manual)] {
        let mut f = Fixture::new(mode, LayoutOrientation::Landscape);
        f.presentation = WindowFrame::CardsOnly;
        f.ctx
            .style_mut(|style| style.interaction.tooltip_delay = 0.);
        f.service.notification_config_mut().enabled = false;
        let [a, b, _] = f.ids;
        let green = RgbaColor::new(19, 108, 11, 255);
        let navy = RgbaColor::new(20, 44, 70, 255);
        let blue = RgbaColor::new(132, 209, 252, 255);
        let lime = RgbaColor::new(152, 255, 94, 255);
        for (id, top, text, body, days) in
            [(a, green, lime, lime, navy), (b, blue, navy, navy, blue)]
        {
            f.service.set_title_bg_color(id, top);
            f.service.set_title_fg_color(id, text);
            f.service.set_body_bg_color(id, body);
            f.service.set_days_fg_color(id, days);
        }
        f.frame(vec![]);
        for (id, title, details) in [(a, lime, navy), (b, navy, blue), (a, lime, navy)] {
            let point = f.state.layout.get_card_rect(id).unwrap().center();
            f.frame(vec![Event::PointerMoved(point)]);
            f.frame(vec![]);
            let colours: Vec<_> = f
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Text(t)
                        if t.galley.text().contains("Target:")
                            || t.galley.text().contains("remaining") =>
                    {
                        Some(t.galley.job.sections[0].format.color)
                    }
                    _ => None,
                })
                .collect();
            let colour = |c: RgbaColor| Color32::from_rgb(c.r, c.g, c.b);
            assert_eq!(colours, [colour(title), colour(details)]);
        }
    }
}

#[test]
fn transparent_gaps_move_the_window_and_card_faces_still_reorder() {
    for (mode, orientation) in [
        (None, LayoutOrientation::Auto),
        (Some(ContainerSortMode::Manual), LayoutOrientation::Portrait),
        (
            Some(ContainerSortMode::Manual),
            LayoutOrientation::Landscape,
        ),
    ] {
        let mut f = Fixture::new(mode, orientation);
        f.button(pos2(3., 3.), true);
        assert!(!f.moved_window);
        f.button(pos2(3., 3.), false);
        f.presentation = WindowFrame::CardsOnly;
        f.frame(vec![]);
        f.frame(vec![]);
        assert!(!f.labels.contains_key("Manual"));
        let [a, b, c] = f.ids;
        let first = f.state.layout.get_card_rect(a).unwrap();
        let second = f.state.layout.get_card_rect(b).unwrap();
        let gap = first.center().lerp(second.center(), 0.5);
        for point in [gap, pos2(3., 72.)] {
            assert!(f.button(point, true).is_empty());
            assert!(f.moved_window);
            f.frame(vec![Event::PointerMoved(second.center())]);
            assert!(!f.moved_window && !f.state.drag.dragging());
            assert!(f.button(second.center(), false).is_empty());
        }
        f.start(0, false);
        assert_eq!(
            f.button(second.center(), false),
            [ContainerAction::ReorderCards(vec![b, a, c])]
        );
    }
}

#[test]
fn frame_controls_work_from_a_card_without_moving_its_window() {
    for (mode, label, change) in [
        (
            WindowFrame::Normal,
            "Cards only",
            FrameAction::CardsOnly(true),
        ),
        (
            WindowFrame::CardsOnly,
            "Cards only",
            FrameAction::CardsOnly(false),
        ),
        (
            WindowFrame::CardsOnly,
            "Show frame",
            FrameAction::Adjust(true),
        ),
        (
            WindowFrame::Adjusting,
            "Finish adjusting",
            FrameAction::Adjust(false),
        ),
    ] {
        let mut f = Fixture::new(Some(ContainerSortMode::Manual), LayoutOrientation::Portrait);
        f.presentation = mode;
        f.frame(vec![]);
        f.frame(vec![]);
        let pos = f.state.layout.get_card_rect(f.ids[0]).unwrap().center();
        assert_eq!(f.menu(pos, label), [ContainerAction::Frame(change)]);
    }
}

#[test]
fn release_position_drives_one_manual_drop_even_from_text() {
    for (mode, orientation) in [
        (None, LayoutOrientation::Auto),
        (Some(ContainerSortMode::Manual), LayoutOrientation::Portrait),
        (
            Some(ContainerSortMode::Manual),
            LayoutOrientation::Landscape,
        ),
    ] {
        let mut f = Fixture::new(mode, orientation);
        let [a, b, c] = f.ids;
        let target = f.state.layout.get_card_rect(c).unwrap().center() + vec2(20., 20.);
        f.start(0, true);
        assert_eq!(
            f.button(target, false),
            [ContainerAction::ReorderCards(vec![b, c, a])]
        );
        assert!(f.frame(vec![]).is_empty());
        assert!(!f.state.drag.active(a));
        let target = f.state.layout.get_card_rect(a).unwrap().center() - vec2(20., 20.);
        f.start(2, false);
        assert_eq!(
            f.button(target, false),
            [ContainerAction::ReorderCards(vec![c, a, b])]
        );
    }
}

#[test]
fn category_buttons_and_drop_targets_stay_under_the_pointer_at_separate_scales() {
    let mut f = Fixture::new(Some(ContainerSortMode::Date), LayoutOrientation::Portrait);
    f.ctx.options_mut(|options| options.zoom_factor = 1.5);
    f.size /= 1.5;
    for _ in 0..3 {
        f.frame(vec![]);
    }
    let category = f.category.unwrap();
    let collapse = f.labels["▼"];
    f.button(collapse, true);
    assert_eq!(
        f.button(collapse, false),
        [ContainerAction::ToggleCollapse(category)]
    );
    let other = f.service.categories()[1].id;
    f.start(0, false);
    assert_eq!(
        f.button(pos2(130. / 1.5, 450. / 1.5), false),
        [ContainerAction::ChangeCategory(f.ids[0], other)]
    );
}

#[test]
fn date_sort_allows_moving_to_another_category_but_keeps_date_order() {
    let mut f = Fixture::new(Some(ContainerSortMode::Date), LayoutOrientation::Portrait);
    let other = f.service.categories()[1].id;
    f.start(0, false);
    assert!(f.button(pos2(130., 410.), false).is_empty());
    f.start(0, false);
    assert_eq!(
        f.button(pos2(130., 450.), false),
        [ContainerAction::ChangeCategory(f.ids[0], other)]
    );
}

#[test]
fn cancelled_outside_and_unchanged_drops_do_nothing() {
    let mut f = Fixture::new(None, LayoutOrientation::Auto);
    for target in [pos2(140., 90.), pos2(290., 410.)] {
        f.start(0, false);
        f.frame(vec![Event::PointerMoved(pos2(130., 430.))]);
        assert!(f.button(target, false).is_empty());
    }
    f.start(0, true);
    f.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    assert!(f.button(pos2(135., 435.), false).is_empty());
}

#[test]
fn moving_the_pointer_after_release_in_the_same_frame_cannot_redirect_a_drop() {
    let mut f = Fixture::new(Some(ContainerSortMode::Manual), LayoutOrientation::Portrait);
    let [a, b, c] = f.ids;
    let dest = f.state.layout.get_card_rect(b).unwrap().center();
    let outside = pos2(320., 240.);
    let release_then_move = |pos, after| {
        vec![
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
            Event::PointerMoved(after),
        ]
    };
    f.start(0, true);
    assert_eq!(
        f.frame(release_then_move(dest, outside)),
        [ContainerAction::ReorderCards(vec![b, a, c])]
    );
    f.start(0, true);
    assert!(f.frame(release_then_move(outside, dest)).is_empty());
}

#[test]
fn cards_reclaim_the_toolbar_space_and_offer_a_way_to_restore_it() {
    let mut f = Fixture::new(Some(ContainerSortMode::Manual), LayoutOrientation::Portrait);
    let first = f.ids[0];
    let original = f.state.layout.get_card_rect(first).unwrap();
    for (visible, label) in [(true, "Hide toolbars"), (false, "Show toolbars")] {
        f.service.set_category_toolbars_visible(visible);
        f.frame(vec![]);
        f.frame(vec![]);
        let rect = f.state.layout.get_card_rect(first).unwrap();
        assert_eq!(f.labels.contains_key("Manual"), visible);
        if !visible {
            assert!(rect.top() < original.top() && rect.height() > original.height());
        }
        assert_eq!(
            f.menu(rect.center(), label),
            [ContainerAction::SetToolbarsVisible(!visible)]
        );
    }
    // The hidden toolbar must not interfere with manual ordering.
    let [a, b, c] = f.ids;
    let last = f.state.layout.get_card_rect(c).unwrap().center() + vec2(0., 20.);
    f.start(0, true);
    assert_eq!(
        f.button(last, false),
        [ContainerAction::ReorderCards(vec![b, c, a])]
    );
}

#[test]
fn category_toolbar_exposes_both_modes_and_explains_a_date_sorted_drag() {
    use ContainerSortMode::{Date, Manual};
    for (mode, label, next) in [(Date, "Manual", Manual), (Manual, "Date", Date)] {
        let mut f = Fixture::new(Some(mode), LayoutOrientation::Portrait);
        f.size.x = 310.;
        f.frame(vec![]);
        f.frame(vec![]);
        let p = f.labels[label];
        assert!(f.button(p, true).is_empty());
        assert_eq!(
            f.button(p, false),
            [ContainerAction::SetSortMode(f.category.unwrap(), next)]
        );
        f.start(0, true);
        f.frame(vec![]);
        assert_eq!(
            f.labels.contains_key("Choose Manual to reorder"),
            mode == Date
        );
    }
}

#[test]
fn either_card_can_take_the_other_slot_without_crossing_its_midpoint() {
    for orientation in [LayoutOrientation::Portrait, LayoutOrientation::Landscape] {
        let mut f = Fixture::new(Some(ContainerSortMode::Manual), orientation);
        let [a, b, removed] = f.ids;
        f.service.remove_card(removed);
        f.frame(vec![]);
        f.frame(vec![]);
        let first = f.state.layout.get_card_rect(a).unwrap();
        let second = f.state.layout.get_card_rect(b).unwrap();
        let (up, down) = if orientation == LayoutOrientation::Portrait {
            (
                first.center_bottom() - vec2(0., 12.),
                second.center_top() + vec2(0., 12.),
            )
        } else {
            (
                first.right_center() - vec2(12., 0.),
                second.left_center() + vec2(12., 0.),
            )
        };
        f.start(0, true);
        assert_eq!(
            f.button(down, false),
            [ContainerAction::ReorderCards(vec![b, a])]
        );
        f.start(1, false);
        assert_eq!(
            f.button(up, false),
            [ContainerAction::ReorderCards(vec![b, a])]
        );
    }
}
