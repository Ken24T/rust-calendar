//! Exercise countdown viewports and repaint requests without a desktop.
use super::{colors::CardColors, CountdownUiState};
use crate::services::countdown::{CountdownDisplayMode, CountdownService};
use crate::ui_egui::app::{displays::Displays, windowing::WindowBackend};
use chrono::Local;
use egui::{Context, RawInput, ViewportId};
use std::time::Duration;

const MODES: [CountdownDisplayMode; 3] = [
    CountdownDisplayMode::CategoryContainers,
    CountdownDisplayMode::Container,
    CountdownDisplayMode::IndividualWindows,
];

#[test]
fn a_small_individual_card_moves_even_when_the_tooltip_covers_the_pointer() {
    use super::{card_rendering::CardStyle, frame::WindowFrame, render, scale::CardScale};
    use egui::{pos2, vec2, Event, PointerButton, Pos2, Rect, ViewportClass, ViewportCommand};

    let mut service = CountdownService::new();
    let start = Local::now() + chrono::Duration::days(25);
    service.create_card(
        None,
        "Trip",
        start,
        None,
        None,
        None,
        Some("Long notes ".repeat(30)),
        120.,
        110.,
    );
    let card = &service.cards()[0];
    let id = ViewportId::from_hash_of("test_individual");
    let ctx = Context::default();
    let style = CardStyle::new(&service, CardScale::new(&ctx, 100));
    let pointer = pos2(55., 65.);
    let draw = |time, events| {
        let mut input = RawInput {
            viewport_id: id,
            time: Some(time),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(120., 110.))),
            events,
            ..Default::default()
        };
        input.viewports.entry(id).or_default();
        ctx.run(input, |ctx| {
            render::render_countdown_card_ui(
                ctx,
                ViewportClass::Immediate,
                id,
                card,
                None,
                &style,
                WindowFrame::CardsOnly,
            );
        })
    };
    draw(0., vec![]);
    draw(0.1, vec![Event::PointerMoved(pointer)]);
    let hovered = draw(1., vec![]);
    let details = hovered
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().contains("Target:") => Some(t),
            _ => None,
        })
        .expect("the card should show its callout");
    assert!(details.galley.elided);
    assert!(Rect::from_min_size(Pos2::ZERO, vec2(120., 110.))
        .contains_rect(Rect::from_min_size(details.pos, details.galley.size())));
    let pressed = draw(
        1.1,
        vec![Event::PointerButton {
            pos: pointer,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    assert!(pressed.viewport_output[&id]
        .commands
        .contains(&ViewportCommand::StartDrag));
    let held = draw(1.2, vec![Event::PointerMoved(pos2(68., 72.))]);
    assert!(!held.viewport_output[&id]
        .commands
        .contains(&ViewportCommand::StartDrag));
}

#[test]
fn closing_countdowns_minimises_each_window_without_splitting_or_deleting_cards() {
    use egui::{ViewportCommand, ViewportEvent};

    Context::set_immediate_viewport_renderer(|ctx, window| {
        let id = window.ids.this;
        let mut input = RawInput {
            viewport_id: id,
            ..Default::default()
        };
        input
            .viewports
            .entry(id)
            .or_default()
            .events
            .push(ViewportEvent::Close);
        let _ = ctx.run(input, window.viewport_ui_cb);
    });

    for mode in MODES {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        let mut service = CountdownService::new();
        let category = service.add_category(Default::default()).id;
        for title in ["First", "Second"] {
            service.create_card_in_category(
                None,
                title,
                Local::now(),
                None,
                None,
                None,
                None,
                200.,
                120.,
                category,
            );
        }
        service.set_display_mode(mode);
        let mut cards = CountdownUiState::new(&service, WindowBackend::Wayland);
        let frame = ctx.run(RawInput::default(), |ctx| {
            let result =
                cards.render_cards(ctx, &Displays::default(), &mut service, 200., 120., 100);
            assert!(result.delete_card_requests.is_empty());
        });
        // egui emits the commands for every child on the outermost frame.
        for (id, window) in &frame.viewport_output {
            let child = *id != ViewportId::ROOT;
            assert_eq!(
                window.commands.contains(&ViewportCommand::CancelClose),
                child
            );
            assert_eq!(
                window.commands.contains(&ViewportCommand::Minimized(true)),
                child
            );
        }
        let expected = if mode == CountdownDisplayMode::IndividualWindows {
            2
        } else {
            1
        };
        assert_eq!(frame.viewport_output.len(), 1 + expected);
        assert_eq!(service.display_mode(), mode);
        assert_eq!(service.cards().len(), 2);
    }
}

#[test]
fn closing_the_calendar_is_not_a_close_request_for_embedded_cards() {
    let ctx = Context::default();
    let mut input = RawInput::default();
    input
        .viewports
        .get_mut(&ViewportId::ROOT)
        .unwrap()
        .events
        .push(egui::ViewportEvent::Close);
    let frame = ctx.run(input, |ctx| {
        assert!(!super::render::minimize_on_close(
            ctx,
            ViewportId::from_hash_of("card")
        ));
    });
    assert!(frame.viewport_output[&ViewportId::ROOT].commands.is_empty());
}

fn repaint_delay(mode: CountdownDisplayMode, until_start: i64, warnings: bool) -> Duration {
    let mut service = CountdownService::new();
    let category = service.add_category(Default::default()).id;
    let starts = Local::now() + chrono::Duration::seconds(until_start);
    service.create_card_in_category(
        None, "Meeting", starts, None, None, None, None, 200., 120., category,
    );
    service.notification_config_mut().use_visual_warnings = warnings;
    service.set_display_mode(mode);
    let mut cards = CountdownUiState::new(&service, WindowBackend::Wayland);
    let displays = Displays::default();
    let ctx = Context::default();
    let frame = |index| RawInput {
        time: Some(index as f64 * 0.25),
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(600., 400.),
        )),
        ..Default::default()
    };
    let mut draw = |ctx: &Context| {
        // The main application already wakes once per second for timers.
        ctx.request_repaint_after(Duration::from_secs(1));
        cards.render_cards(ctx, &displays, &mut service, 200., 120., 100);
    };
    // Let window placement, text layout and opening animations settle.
    for index in 0..8 {
        let _ = ctx.run(frame(index), &mut draw);
    }
    let output = ctx.run(frame(8), draw);
    assert!(!output.shapes.is_empty());
    output.viewport_output[&ViewportId::ROOT].repaint_delay
}

#[test]
fn past_cards_and_disabled_warnings_allow_the_calendar_to_idle() {
    for mode in MODES {
        for (until_start, warnings) in [(-86400, true), (60, false), (86400, true)] {
            let delay = repaint_delay(mode, until_start, warnings);
            assert!(
                delay >= Duration::from_millis(900),
                "{mode:?}, {until_start}s: {delay:?}"
            );
        }
    }
}

#[test]
fn active_warnings_schedule_a_timed_pulse_without_a_busy_loop() {
    for mode in MODES {
        for until_start in [60, -1] {
            let delay = repaint_delay(mode, until_start, true);
            assert!(
                (50..=200).contains(&delay.as_millis()),
                "{mode:?}, {until_start}s: {delay:?}"
            );
        }
    }
}

#[test]
fn a_retained_card_stays_green_after_the_start_pulse() {
    let mut service = CountdownService::new();
    let target = Local::now();
    service.create_card(None, "Meeting", target, None, None, None, None, 200., 120.);
    let ctx = Context::default();
    let input = RawInput {
        time: Some(0.25),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        let color_at = |millis| {
            CardColors::for_card(
                ctx,
                &service.cards()[0],
                service.visual_defaults(),
                target + chrono::Duration::milliseconds(millis),
                service.notification_config(),
            )
            .body_bg
        };
        let steady = egui::Color32::from_rgb(0, 255, 100);
        assert!(color_at(9_999).a() < 255);
        assert_eq!(color_at(10_000), steady);
        assert_eq!(color_at(86_400_000), steady);
        assert_eq!(service.cards().len(), 1);
    });
}
