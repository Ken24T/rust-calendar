use super::{desktop::Window, layout::target, CountdownService, Desktop, Key, Placement};
use crate::services::countdown::CountdownCardGeometry as Geometry;

fn saved(x: f32, y: f32) -> Geometry {
    Geometry {
        x,
        y,
        width: 260.0,
        height: 398.0,
    }
}

fn window(seq: u32, title: &str) -> Window {
    Window {
        seq,
        title: title.to_owned(),
        frame: [830, 321, 260, 433],
        content: [260, 398],
        fixed: false,
        minimized: false,
    }
}

fn desktop(windows: Vec<Window>) -> Desktop {
    Desktop {
        windows,
        areas: vec![[0, 0, 1920, 1040]],
    }
}

fn card(service: &mut CountdownService) -> Key {
    Key::Individual(service.create_card(
        None,
        "Same",
        chrono::Local::now(),
        None,
        None,
        None,
        None,
        260.0,
        398.0,
    ))
}

#[test]
fn frame_uses_the_best_monitor_and_excludes_the_panel() {
    let w = window(1, "General");
    let areas = [[-1920, -200, 1920, 1040], [0, 0, 1920, 1040]];
    for (x, y, result) in [
        (-1700., -140., [-1700, -140]),
        (-230., 0., [-260, 0]),
        (1767., 640., [1660, 607]),
        (45., -2., [45, 0]),
    ] {
        assert_eq!(target(&w, Some(saved(x, y)), &areas), Some((result, false)));
    }
    assert_eq!(target(&w, None, &[]), None);
    let mut unmapped = window(2, "Not mapped");
    unmapped.content = [0, 0];
    assert_eq!(target(&unmapped, Some(saved(45., 30.)), &areas), None);
    assert_eq!(
        target(&w, Some(saved(f32::MAX, f32::MIN)), &areas),
        Some(([830, 321], true))
    );
}

#[test]
fn missing_monitor_keeps_the_original_until_a_deliberate_move() {
    let mut service = CountdownService::new();
    let original = saved(-1400., 80.);
    service.update_container_geometry(original);
    let mut placement = Placement {
        active: vec![Key::Shared],
        ..Default::default()
    };
    let mut d = desktop(vec![window(12, "Countdown Cards")]);
    assert!(placement.bind(&service, &d).is_empty());
    placement.capture(&mut service, &d, |_| true);
    assert_eq!(service.container_geometry(), Some(original));
    d.windows[0].frame[0] = 540;
    placement.capture(&mut service, &d, |_| true);
    assert_eq!(service.container_geometry(), Some(saved(540., 321.)));
}

#[test]
fn maximised_calendar_never_overwrites_normal_bounds() {
    let mut service = CountdownService::new();
    let original = saved(401., 86.);
    service.update_app_window_geometry(original);
    service.set_app_window_maximized(true);
    let mut placement = Placement {
        active: vec![Key::Calendar],
        ..Default::default()
    };
    let mut d = desktop(vec![window(2, "Rust Calendar")]);
    d.windows[0].fixed = true;
    assert!(placement.bind(&service, &d).is_empty());
    assert!(placement.waiting_for_normal);
    service.set_app_window_maximized(false);
    d.windows[0].fixed = false;
    assert_eq!(placement.bind(&service, &d), vec![(2, 401, 86)]);
    d.windows[0].fixed = true;
    placement.capture(&mut service, &d, |_| true);
    assert_eq!(service.app_window_geometry(), Some(original));
}

#[test]
fn equal_titles_use_stable_window_identity_or_skip_ambiguous_matches() {
    let mut service = CountdownService::new();
    let active = vec![card(&mut service), card(&mut service)];
    let mut placement = Placement {
        active,
        card_scale: 120,
        ..Default::default()
    };
    let mut d = desktop(vec![
        window(11, "Same"),
        window(16, "Same"),
        window(18, "Same"),
    ]);
    assert!(placement.bind(&service, &d).is_empty());
    d.windows.pop();
    assert_eq!(
        placement.bind(&service, &d),
        vec![(11, 50, 50), (16, 86, 86)]
    );
    d.windows.reverse();
    d.windows[0].title = "Renamed".to_owned();
    d.windows[0].frame[0] = 1500;
    d.windows[0].content = [300, 192];
    let id = service.cards()[1].id;
    service.queue_geometry_update(id, saved(110., 130.));
    placement.capture(&mut service, &d, |_| true);
    assert_eq!(service.cards()[0].geometry.x, 830.);
    assert_eq!(
        service.cards()[1].geometry,
        Geometry {
            x: 1500.,
            y: 321.,
            width: 250.,
            height: 160.
        }
    );
}
