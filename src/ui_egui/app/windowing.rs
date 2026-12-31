//! Capabilities of the display that owns the native application windows.
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};

use crate::services::countdown::CountdownCardGeometry;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum WindowBackend {
    Wayland,
    X11,
    #[default]
    Other,
}

#[derive(Clone, Copy)]
struct InitialCorrection {
    reported: egui::Vec2,
    target: egui::Vec2,
    sent_at: Option<f64>,
}

impl WindowBackend {
    /// XWayland has an X11 handle even inside a Wayland session.
    pub(super) fn detect(display: &impl HasDisplayHandle) -> Self {
        match display.display_handle() {
            Ok(handle) => Self::from_raw(handle.as_raw()),
            // If detection fails, keep rendering and leave placement to Linux.
            Err(_) if cfg!(target_os = "linux") => Self::Wayland,
            Err(_) => Self::Other,
        }
    }

    fn from_raw(display: RawDisplayHandle) -> Self {
        match display {
            RawDisplayHandle::Wayland(_) => Self::Wayland,
            RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => Self::X11,
            _ => Self::Other,
        }
    }

    pub(super) fn position(
        self,
        builder: egui::ViewportBuilder,
        geometry: CountdownCardGeometry,
    ) -> egui::ViewportBuilder {
        if self == Self::Wayland {
            builder
        } else {
            builder.with_position(egui::pos2(geometry.x, geometry.y))
        }
    }

    /// Existing child windows need a new physical size when their contents
    /// scale. Ignore the compositor's old measurements during that resize.
    pub(super) fn measure_countdown(
        self,
        ctx: &egui::Context,
        target: CountdownCardGeometry,
        content_zoom: f32,
    ) -> Option<CountdownCardGeometry> {
        let zoom = (ctx.zoom_factor(), content_zoom);
        let frame = ctx.frame_nr();
        let key = ctx.viewport_id().0.with("countdown_zoom");
        let (previous, resume) = ctx
            .data(|data| data.get_temp::<((f32, f32), u64)>(key))
            .filter(|_| frame != 0)
            .unwrap_or((zoom, 0));
        if previous != zoom {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                target.width,
                target.height,
            )));
            ctx.data_mut(|data| data.insert_temp(key, (zoom, frame + 3)));
            ctx.request_repaint();
            return None;
        }
        if frame == 0 {
            ctx.data_mut(|data| data.insert_temp(key, (zoom, 0_u64)));
        } else if frame < resume {
            ctx.request_repaint();
            return None;
        }
        self.measure(ctx, Some(target))
    }

    /// Wayland supplies a client size, but no global origin. Retain the last
    /// coordinates from a desktop where window placement was supported.
    pub(super) fn measure(
        self,
        ctx: &egui::Context,
        previous: Option<CountdownCardGeometry>,
    ) -> Option<CountdownCardGeometry> {
        let current = ctx.input(|input| {
            let info = input.viewport();
            if info.minimized == Some(true) || info.maximized == Some(true) {
                return None;
            }
            if self == Self::Wayland {
                let size = input.screen_rect.size();
                return Self::with_size(previous.unwrap_or_default(), size);
            }
            super::geometry::geometry_from_viewport_info(info)
        })?;

        if self == Self::Wayland {
            return Self::after_initial_layout(ctx, previous, current);
        }
        Some(current)
    }

    fn after_initial_layout(
        ctx: &egui::Context,
        previous: Option<CountdownCardGeometry>,
        current: CountdownCardGeometry,
    ) -> Option<CountdownCardGeometry> {
        // The first Wayland configure can include the client-side title bar
        // in the requested inner size. Let the frame settle before correcting
        // it, then allow one retry if the same configure is replayed.
        const INITIAL_LAYOUT_FRAME: u64 = 3;
        let frame = ctx.frame_nr();
        let key = ctx.viewport_id().0.with("initial_window_size");
        let pending = key.with("decoration_delay");
        if frame == 0 {
            ctx.data_mut(|data| {
                data.remove::<InitialCorrection>(key);
                data.remove::<(egui::Vec2, f64)>(pending);
            });
        }
        if frame < INITIAL_LAYOUT_FRAME {
            ctx.request_repaint();
            return None;
        }
        let Some(saved) = previous.filter(|g| g.is_plausible()) else {
            return Some(current);
        };
        let target = egui::vec2(saved.width, saved.height);
        if !super::geometry::geometry_changed(saved, current) {
            // Cinnamon sometimes configures the title bar a few frames after
            // the window first reports its requested size.
            if frame == INITIAL_LAYOUT_FRAME {
                let until = ctx.input(|input| input.time) + 0.35;
                ctx.data_mut(|data| data.insert_temp(pending, (target, until)));
            }
            return Some(current);
        }

        let size = egui::vec2(current.width, current.height);
        // Allow one late height correction for the same startup size. A new
        // zoom, a width change or a later manual resize ends that allowance.
        let late_decoration = ctx
            .data_mut(|data| data.remove_temp::<(egui::Vec2, f64)>(pending))
            .is_some_and(|(original, until)| {
                original == target
                    && (size.x - target.x).abs() <= 1.
                    && size.y < target.y
                    && ctx.input(|input| input.time) <= until
            });
        if frame == INITIAL_LAYOUT_FRAME || late_decoration {
            let correction = InitialCorrection {
                reported: size,
                target,
                sent_at: Some(ctx.input(|input| input.time)),
            };
            ctx.data_mut(|data| data.insert_temp(key, correction));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
            ctx.request_repaint();
            return None;
        }
        // On a minimised launch Cinnamon can replay the original configure
        // when focus returns. Reissue the client size only for that exact
        // pair of sizes during startup. A user resize or zoom cancels it.
        if let Some(mut correction) = ctx.data(|data| data.get_temp::<InitialCorrection>(key)) {
            if correction.reported == size && correction.target == target {
                if let Some(start) = correction.sent_at {
                    let elapsed = ctx.input(|input| input.time) - start;
                    if elapsed < 0.2 {
                        ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    } else if elapsed < 1.5 {
                        correction.sent_at = None;
                        ctx.data_mut(|data| data.insert_temp(key, correction));
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                        ctx.request_repaint();
                    }
                }
                return None;
            }
            ctx.data_mut(|data| data.remove::<InitialCorrection>(key));
        }
        Some(current)
    }

    fn with_size(
        previous: CountdownCardGeometry,
        size: egui::Vec2,
    ) -> Option<CountdownCardGeometry> {
        (size.is_finite() && size.x > 1.0 && size.y > 1.0).then_some(CountdownCardGeometry {
            width: size.x,
            height: size.y,
            ..previous
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Context, RawInput, Rect, ViewportBuilder, ViewportCommand, ViewportId};
    use raw_window_handle::{WaylandDisplayHandle, XcbDisplayHandle, XlibDisplayHandle};

    #[test]
    fn placement_depends_on_the_actual_display() {
        let saved = CountdownCardGeometry {
            x: -1200.0,
            y: 70.0,
            width: 210.0,
            height: 170.0,
        };
        for display in [
            RawDisplayHandle::Xlib(XlibDisplayHandle::new(None, 0)),
            RawDisplayHandle::Xcb(XcbDisplayHandle::new(None, 0)),
        ] {
            let backend = WindowBackend::from_raw(display);
            assert_eq!(backend, WindowBackend::X11);
            assert_eq!(
                backend.position(ViewportBuilder::default(), saved).position,
                Some(pos2(saved.x, saved.y))
            );
        }
        let handle = WaylandDisplayHandle::new(std::ptr::NonNull::dangling());
        let backend = WindowBackend::from_raw(RawDisplayHandle::Wayland(handle));
        assert_eq!(backend, WindowBackend::Wayland);
        assert!(backend
            .position(ViewportBuilder::default(), saved)
            .position
            .is_none());
    }

    #[test]
    fn late_wayland_title_bar_does_not_shrink_a_saved_countdown_on_restart() {
        let saved = CountdownCardGeometry {
            width: 247.,
            height: 373.,
            ..Default::default()
        };
        let ctx = Context::default();
        let mut commands = Vec::new();
        let mut measurement = None;
        for frame in 0..10 {
            let height = match frame {
                5 | 6 => 338.,
                9 => 301.,
                _ => 373.,
            };
            let input = RawInput {
                time: Some(frame as f64 * 0.04),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(247., height))),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                measurement = WindowBackend::Wayland.measure(ctx, Some(saved));
            });
            if matches!(frame, 5 | 6) {
                assert!(measurement.is_none());
            }
            commands.extend(output.viewport_output[&ViewportId::ROOT].commands.clone());
        }
        assert_eq!(commands, [ViewportCommand::InnerSize(vec2(247., 373.))]);
        assert_eq!(measurement.unwrap().height, 301.);
    }

    #[test]
    fn wayland_retries_a_replayed_startup_size_only_once() {
        let saved = CountdownCardGeometry {
            width: 340.,
            height: 465.,
            ..Default::default()
        };
        let ctx = Context::default();
        let mut requests = Vec::new();
        for frame in 0..10 {
            let size = match frame {
                4 => vec2(340., 465.),
                9 => vec2(350., 405.),
                _ => vec2(340., 430.),
            };
            let input = RawInput {
                time: Some(frame as f64 * 0.12),
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), size)),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                let measured = WindowBackend::Wayland.measure(ctx, Some(saved));
                if frame == 9 {
                    assert_eq!(measured.unwrap().height, 405.);
                } else if frame != 4 {
                    assert_eq!(measured, None);
                }
            });
            requests.extend(output.viewport_output[&ViewportId::ROOT].commands.clone());
        }
        assert_eq!(
            requests,
            vec![ViewportCommand::InnerSize(vec2(340., 465.)); 2]
        );
    }

    #[test]
    fn wayland_accepts_the_first_manual_resize_after_startup() {
        let saved = CountdownCardGeometry {
            width: 247.,
            height: 373.,
            ..Default::default()
        };
        for (time, size) in [(1., vec2(247., 338.)), (0.1, vec2(268., 338.))] {
            let ctx = Context::default();
            for frame in 0..5 {
                let initial = frame < 4;
                let input = RawInput {
                    time: Some(if initial { frame as f64 * 0.01 } else { time }),
                    screen_rect: Some(Rect::from_min_size(
                        pos2(0., 0.),
                        if initial { vec2(247., 373.) } else { size },
                    )),
                    ..Default::default()
                };
                let output = ctx.run(input, |ctx| {
                    let measured = WindowBackend::Wayland.measure(ctx, Some(saved));
                    if !initial {
                        let rect = measured.unwrap();
                        assert_eq!(vec2(rect.width, rect.height), size);
                    }
                });
                assert!(output.viewport_output[&ViewportId::ROOT]
                    .commands
                    .is_empty());
            }
        }
    }

    #[test]
    fn wayland_corrects_initial_decoration_size_once_then_accepts_user_resize() {
        let saved = CountdownCardGeometry {
            x: -1200.0,
            y: 70.0,
            width: 210.0,
            height: 170.0,
        };
        let ctx = Context::default();
        let mut requests = Vec::new();
        let mut measurement = None;
        for frame in 0..9 {
            let size = match frame {
                4 => vec2(210.0, 170.0),
                7.. => vec2(220.0, 190.0),
                _ => vec2(210.0, 135.0),
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), size)),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                measurement = WindowBackend::Wayland.measure(ctx, Some(saved));
            });
            if matches!(frame, 3 | 5 | 6) {
                assert_eq!(measurement, None);
            }
            requests.extend(
                output.viewport_output[&ViewportId::ROOT]
                    .commands
                    .iter()
                    .filter_map(|command| match command {
                        ViewportCommand::InnerSize(size) => Some(*size),
                        ViewportCommand::OuterPosition(_) => panic!("unexpected global placement"),
                        _ => None,
                    }),
            );
        }
        assert_eq!(requests, [vec2(210.0, 170.0)]);
        assert_eq!(
            measurement,
            Some(CountdownCardGeometry {
                width: 220.0,
                height: 190.0,
                ..saved
            })
        );
        assert!(WindowBackend::with_size(saved, vec2(f32::NAN, 140.0)).is_none());
    }
}
