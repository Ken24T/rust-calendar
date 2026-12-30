use super::{desktop::Window, layout, CountdownService, Desktop, Key, Placement};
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
        let target = layout::target(&w, Some(saved(x, y)), &areas, false).unwrap();
        assert_eq!(target.point, result);
        assert_eq!(target.content_limit, [1920, 1005]);
        assert!(!target.temporary);
    }
    assert_eq!(layout::target(&w, None, &[], false), None);
    let mut unmapped = window(2, "Not mapped");
    unmapped.content = [0, 0];
    assert_eq!(
        layout::target(&unmapped, Some(saved(45., 30.)), &areas, false),
        None
    );
    let fallback = layout::target(&w, Some(saved(f32::MAX, f32::MIN)), &areas, false).unwrap();
    assert!(fallback.temporary);
    assert_eq!(fallback.point, [830, 321]);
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
fn unplug_and_reconnect_only_restore_the_displaced_window() {
    let mut service = CountdownService::new();
    let original = saved(2210., 110.);
    service.update_container_geometry(original);
    service.update_app_window_geometry(saved(70., 100.));
    let mut placement = Placement {
        active: vec![Key::Calendar, Key::Shared],
        ..Default::default()
    };
    let mut d = desktop(vec![
        window(12, "Countdown Cards"),
        window(4, "Rust Calendar"),
    ]);
    let second = [1920, 0, 1920, 1040];
    d.areas.push(second);
    placement.bind(&service, &d);

    // Cinnamon has moved the countdown. The calendar was already on the
    // primary at a different location from its last saved position.
    d.areas.pop();
    d.windows[0].frame[0] = 290;
    placement.capture(&mut service, &d, |k| *k == Key::Shared);
    assert_eq!(service.container_geometry(), Some(original));
    assert!(placement.bind(&service, &d).is_empty());
    placement.capture(&mut service, &d, |k| *k == Key::Shared);
    assert_eq!(service.container_geometry(), Some(original));

    d.areas.push(second);
    d.windows.reverse();
    placement.capture(&mut service, &d, |k| *k == Key::Shared);
    assert_eq!(service.container_geometry(), Some(original));
    assert_eq!(placement.bind(&service, &d), vec![(12, 2210, 110)]);
    d.windows[1].frame[..2].copy_from_slice(&[2210, 110]);
    assert!(placement.bind(&service, &d).is_empty());
    placement.capture(&mut service, &d, |_| true);
    assert_eq!(service.app_window_geometry(), Some(saved(830., 321.)));
}

#[test]
fn calendar_fits_below_title_bar_and_above_panel_then_recovers_normal_size() {
    let mut service = CountdownService::new();
    let normal = Geometry {
        width: 1440.,
        height: 900.,
        ..saved(1320., 50.)
    };
    service.update_app_window_geometry(normal);
    let mut placement = Placement {
        active: vec![Key::Calendar],
        ..Default::default()
    };
    let mut d = desktop(vec![window(7, "Rust Calendar")]);
    let second = [1280, 0, 1920, 1080];
    d.areas = vec![[0, 0, 1280, 760], second];
    d.windows[0].frame = [0, 0, 1440, 935];
    d.windows[0].content = [1440, 900];
    assert_eq!(placement.bind(&service, &d), vec![(7, 1320, 50)]);
    assert_eq!(placement.root_content_limit, Some([1920, 1045]));

    d.areas.pop();
    d.windows[0].frame = [16, 10, 1264, 787];
    d.windows[0].content = [1264, 752];
    assert_eq!(placement.bind(&service, &d), vec![(7, 0, 0)]);
    assert_eq!(placement.root_content_limit, Some([1280, 725]));
    d.windows[0].frame = [0, 0, 1280, 760];
    d.windows[0].content = [1280, 725];
    placement.capture(&mut service, &d, |_| true);
    assert_eq!(service.app_window_geometry(), Some(normal));
    d.areas.push(second);
    assert_eq!(placement.bind(&service, &d), vec![(7, 1320, 50)]);
    assert_eq!(placement.root_content_limit, Some([1920, 1045]));
}

#[test]
fn normal_calendar_size_drives_placement_during_a_transient_configure() {
    let mut w = window(1, "Rust Calendar");
    w.frame = [0, 0, 1280, 800];
    w.content = [1280, 765];
    let normal = Geometry {
        width: 884.,
        height: 668.,
        ..saved(1948., 42.)
    };
    let plan = layout::target(&w, Some(normal), &[[1920, 0, 1280, 800]], true).unwrap();
    assert_eq!(plan.point, [1948, 42]);
    assert_eq!(plan.content_limit, [1280, 765]);
    assert!(!plan.temporary);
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

#[test]
fn late_desktop_restores_both_groups_without_moving_a_confirmed_window_twice() {
    use crate::services::countdown::CountdownCategory;
    use std::time::Duration;

    let mut service = CountdownService::new();
    let mut group = |name: &str, x, y| {
        Key::Category(
            service
                .add_category(CountdownCategory {
                    name: name.into(),
                    container_geometry: Some(saved(x, y)),
                    cards_only: true,
                    ..Default::default()
                })
                .id,
        )
    };
    let first = group("Trips", 1100., 4.);
    let second = group("Work", 1630., 510.);
    let mut placement = Placement {
        active: vec![first, second],
        ..Default::default()
    };
    let mut elapsed = Duration::ZERO;
    while elapsed < Duration::from_secs(3) {
        elapsed += placement
            .try_place(&service, None, |_| unreachable!())
            .unwrap();
    }
    let mut d = desktop(vec![window(11, "Trips"), window(12, "Work")]);
    let retry = placement.try_place(&service, Some(&d), |moves| {
        assert!(moves.contains(&(11, 1100, 4)));
        assert!(moves.contains(&(12, 1630, 510)));
        vec![11] // Only the first move took effect.
    });
    assert!(retry.is_some());
    // Even if we quit now, never save the second window's default position.
    d.windows[0].frame[..2].copy_from_slice(&[1100, 4]);
    service.mark_clean();
    placement.capture(&mut service, &d, |_| true);
    assert!(!service.is_dirty());

    d.windows[0].frame[0] = 925; // User moved the first group during the retry.
    assert_eq!(
        placement.try_place(&service, Some(&d), |moves| {
            assert_eq!(moves, &[(12, 1630, 510)]);
            vec![12]
        }),
        None
    );
    d.windows[1].frame[..2].copy_from_slice(&[1630, 510]);
    placement.capture(&mut service, &d, |_| true);
    assert_eq!(first.info(&service).unwrap().1, Some(saved(925., 4.)));
    assert_eq!(second.info(&service).unwrap().1, Some(saved(1630., 510.)));
}

#[test]
fn unavailable_desktop_stops_retrying_until_a_notification() {
    let mut service = CountdownService::new();
    service.update_container_geometry(saved(50., 110.));
    let mut placement = Placement {
        active: vec![Key::Shared],
        ..Default::default()
    };
    let empty = desktop(Vec::new());
    for _ in 0..super::RETRY_MS.len() {
        assert!(placement
            .try_place(&service, Some(&empty), |_| unreachable!())
            .is_some());
    }
    assert_eq!(
        placement.try_place(&service, None, |_| unreachable!()),
        None
    );
    placement.schedule_reflow();
    assert!(placement
        .try_place(&service, None, |_| unreachable!())
        .is_some());
    let d = desktop(vec![window(8, "Countdown Cards")]);
    assert_eq!(
        placement.try_place(&service, Some(&d), |moves| {
            assert_eq!(moves, &[(8, 50, 110)]);
            vec![8]
        }),
        None
    );
    assert_eq!(placement.bound[&Key::Shared].sequence, 8);
}
