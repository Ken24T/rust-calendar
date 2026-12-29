use super::*;

fn screen(x: f32, y: f32) -> MonitorRect {
    MonitorRect {
        x,
        y,
        width: 1920.0,
        height: 1080.0,
    }
}

fn card(x: f32, y: f32) -> Geometry {
    Geometry {
        x,
        y,
        width: 120.0,
        height: 110.0,
    }
}

#[test]
fn restores_secondary_at_each_viewport_scale() {
    let screens = [screen(0.0, 0.0), screen(1920.0, 200.0)];
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let saved = card(2200.0 / scale, 330.0 / scale);
        let recovered = place(&screens[..1], scale, saved, 1);
        assert!(recovered.x >= 0.0 && (recovered.x + recovered.width) * scale <= 1920.0);
        assert_eq!(place(&screens, scale, saved, 1), saved);
    }
}

#[test]
fn respects_negative_vertical_and_wide_desktops() {
    for (x, y) in [(-1920.0, 0.0), (0.0, -1080.0), (11520.0, 600.0)] {
        let screens = [screen(0.0, 0.0), screen(x, y)];
        let saved = card(x + 50.0, y + 80.0);
        assert_eq!(place(&screens, 1.0, saved, 1), saved);
    }
}

#[test]
fn recovers_in_a_gap_or_with_an_unreachable_title_bar() {
    let screens = [screen(0.0, 0.0), screen(2600.0, 400.0)];
    for saved in [card(2500.0, 500.0), card(3000.0, 355.0)] {
        let placed = place(&screens, 1.0, saved, 1);
        assert!(placed.x >= 2600.0 && placed.y >= 400.0);
        assert_eq!(place(&screens, 1.0, placed, 1), placed);
    }
    let small = card(1859.0, 100.0);
    assert_eq!(place(&screens, 1.0, small, 0), small);
}

#[test]
fn fallback_fits_the_monitor_and_handles_invalid_dimensions() {
    let monitor = [screen(-1920.0, 100.0)];
    let saved = Geometry {
        width: f32::NAN,
        height: 2000.0,
        ..card(0.0, 0.0)
    };
    let placed = place(&monitor, 2.0, saved, 0);
    assert!(placed.is_plausible());
    assert!(placed.x >= -960.0 && placed.x + placed.width <= 0.0);
    assert_eq!((placed.y, placed.height), (50.0, 540.0));
}

#[test]
fn unavailable_layout_does_not_imply_a_disconnect() {
    let mut displays = Displays::default();
    let saved = card(2450.0, 100.0);
    assert!(!displays.update(vec![]));
    assert_eq!(place(&displays.monitors, 1.0, saved, 0), saved);
    let known = vec![screen(0.0, 0.0), screen(1920.0, 0.0)];
    assert!(displays.update(known.clone()));
    assert!(!displays.update(vec![]));
    assert_eq!(displays.monitors, known);
    assert!(!displays.update(known));
    assert!(displays.update(vec![screen(0.0, 0.0)]));
    for scale in [f32::NAN, 0.0, -1.0] {
        assert_eq!(place(&displays.monitors, scale, saved, 0), saved);
    }
}

#[test]
fn native_wayland_leaves_placement_to_the_compositor() {
    let mut displays = Displays::default();
    assert!(!displays.refresh(WindowBackend::Wayland));
    assert!(displays.checked.is_none());
    let saved = card(-800.0, 350.0);
    assert_eq!(
        displays.place(&Context::default(), ViewportId::ROOT, saved, 0, 1.0),
        saved
    );
}

#[test]
fn scaled_main_window_fits_inside_the_panel_and_frame_then_restores() {
    let saved = Geometry {
        x: 45.0,
        y: 32.0,
        width: 1200.0,
        height: 975.0,
    };
    let panel = MonitorRect {
        x: 0.0,
        y: 38.0,
        width: 1366.0,
        height: 688.0,
    };
    let frame = egui::vec2(16., 48.);
    for scale in [1., 1.25, 1.5, 2.] {
        let placed = fit_root(&[panel], scale, None, frame, saved);
        assert!(placed.x >= 0. && placed.y * scale >= 37.99);
        assert!((placed.x + placed.width + frame.x) * scale <= 1366.01);
        assert!((placed.y + placed.height + frame.y) * scale <= 726.01);
        assert_eq!(fit_root(&[panel], scale, None, frame, placed), placed);
    }
    assert_eq!(fit_root(&[screen(0., 0.)], 1., None, frame, saved), saved);
}

#[test]
fn native_wayland_fits_size_without_replacing_saved_coordinates() {
    let saved = Geometry {
        x: -1300.0,
        y: 32.0,
        width: 1200.0,
        height: 975.0,
    };
    let frame = egui::vec2(16., 48.);
    let target = fit_root(&[], 2., Some(egui::vec2(960., 540.)), frame, saved);
    assert_eq!(
        target,
        Geometry {
            width: 944.,
            height: 492.,
            ..saved
        }
    );
    assert_eq!(fit_root(&[], 2., None, frame, saved), saved);
}

#[test]
fn root_fit_keeps_the_selected_monitor_and_its_negative_origin() {
    let screens = [
        screen(0., 0.),
        MonitorRect {
            x: -1600.,
            y: 60.,
            width: 1600.,
            height: 840.,
        },
    ];
    let saved = Geometry {
        x: -1200.,
        y: 100.,
        width: 1000.,
        height: 1000.,
    };
    let placed = fit_root(&screens, 1.25, None, egui::vec2(12., 40.), saved);
    assert_eq!(
        placed,
        Geometry {
            y: 48.,
            height: 632.,
            ..saved
        }
    );
}
