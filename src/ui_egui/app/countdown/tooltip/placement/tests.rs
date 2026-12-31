use super::*;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}

#[test]
fn details_clear_the_entire_group_and_follow_the_hovered_number() {
    let screen = rect(0., 0., 1920., 1040.);
    let group = rect(1230., 230., 376., 156.);
    let size = vec2(260., 96.);
    for x in [1324., 1512.] {
        let pointer = pos2(x, 326.);
        let pos = outside(group, screen, &[], pointer, size, 6.).unwrap();
        assert_eq!(pos, pos2(x - size.x / 2., group.bottom() + 6.));
    }
}

#[test]
fn bottom_edge_flips_above_title_bar_and_clamps_to_the_same_monitor() {
    let screen = rect(-1280., -200., 1280., 760.);
    let frame = rect(-400., 320., 385., 230.);
    let size = vec2(270., 110.);
    let pos = outside(frame, screen, &[], pos2(-50., 445.), size, 8.).unwrap();
    assert_eq!(pos, pos2(-270., 202.));
    assert!(screen.contains_rect(Rect::from_min_size(pos, size)));
}

#[test]
fn adjacent_individual_card_takes_precedence_over_the_closest_edge() {
    let screen = rect(0., 0., 1920., 1040.);
    let solo = rect(1758., 6., 153., 145.);
    let pointer = pos2(1830., 116.);
    let size = vec2(259., 97.);
    let below = outside(solo, screen, &[], pointer, size, 6.).unwrap();
    assert_eq!(below.y, solo.bottom() + 6.);
    let other = rect(1758., 164., 153., 190.);
    let pos = outside(solo, screen, &[other], pointer, size, 6.).unwrap();
    assert_eq!(pos.x + size.x, solo.left() - 6.);
    assert!(!other.intersects(Rect::from_min_size(pos, size)));
}

#[test]
fn too_little_space_falls_back_only_for_the_current_hover() {
    let screen = rect(0., 0., 900., 600.);
    let owner = screen.shrink(30.);
    assert!(outside(owner, screen, &[], owner.center(), vec2(250., 90.), 6.).is_none());
    let id = ViewportId::from_hash_of("group");
    let mut state = Hover {
        inline_owner: Some(id),
        ..Default::default()
    };
    assert!(state.inline(id));
    state.finish_frame();
    assert!(state.inline(id));
    state.finish_frame();
    state.finish_frame(); // pointer left
    assert!(!state.inline(id));
    state.inline_owner = Some(id);
    assert!(!state.inline(ViewportId::from_hash_of("single")));
}

#[test]
fn small_native_card_requests_details_once_and_never_paints_them_over_its_number() {
    use crate::services::countdown::CountdownService;
    use crate::ui_egui::app::countdown::{
        card_rendering::CardStyle, frame::WindowFrame, render, scale::CardScale,
    };
    use chrono::{Duration, Local};
    use egui::{Event, RawInput, ViewportClass};

    let mut service = CountdownService::new();
    service.create_card(
        None,
        "Trip",
        Local::now() + Duration::days(25),
        None,
        None,
        None,
        Some("Boarding at the harbour".to_owned()),
        120.,
        110.,
    );
    let id = ViewportId::from_hash_of("individual");
    let ctx = Context::default();
    ctx.set_embed_viewports(false);
    let style = CardStyle::new(&service, CardScale::new(&ctx, 100));
    let draw = |time, events| {
        let mut input = RawInput {
            viewport_id: id,
            time: Some(time),
            screen_rect: Some(rect(0., 0., 120., 110.)),
            events,
            ..Default::default()
        };
        input.viewports.entry(id).or_default().monitor_size = Some(vec2(1920., 1080.));
        let result = ctx.run(input, |ctx| {
            render::render_countdown_card_ui(
                ctx,
                ViewportClass::Immediate,
                id,
                &service.cards()[0],
                None,
                &style,
                WindowFrame::CardsOnly,
            );
        });
        assert!(!result.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text().contains("Target:"))));
        hover(&ctx, Hover::finish_frame)
    };
    draw(0., vec![]);
    let pointer = pos2(55., 65.);
    draw(0.1, vec![Event::PointerMoved(pointer)]);
    let request = draw(1., vec![]).expect("external callout");
    assert_eq!(request.owner, id);
    assert_eq!(request.pointer, pointer);
    assert!(request.callout.size.x > 120.);
    assert!(request.callout.content.text().contains("Boarding"));
    assert!(!request.callout.content.elided);
    assert!(hover(&ctx, Hover::finish_frame).is_none());
    assert!(draw(1.1, vec![Event::PointerGone]).is_none());
}
