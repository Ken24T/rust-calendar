//! Wayland toplevels take focus and cannot be positioned by the client.
//! Use a non-interactive subsurface of the pointer's current wl_surface.
mod buffer;
use super::placement::{outside, Request};
use crate::ui_egui::app::cinnamon;
use egui::{Context, Id, Pos2, Vec2};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use std::os::fd::AsFd;
use wayland_client::{
    delegate_noop,
    globals::{registry_queue_init, GlobalListContents},
    protocol::{
        wl_buffer, wl_compositor, wl_pointer, wl_region, wl_registry, wl_seat, wl_shm, wl_shm_pool,
        wl_subcompositor, wl_subsurface, wl_surface,
    },
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
};

use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};

const INSET: f32 = 4.;

#[derive(Default)]
struct Seat {
    pointer: Option<wl_pointer::WlPointer>,
    focus: Option<wl_surface::WlSurface>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Seat {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Seat {
    fn event(
        s: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(bits),
        } = event
        {
            if bits.contains(wl_seat::Capability::Pointer) && s.pointer.is_none() {
                s.pointer = Some(seat.get_pointer(q, ()));
            } else if !bits.contains(wl_seat::Capability::Pointer) {
                if let Some(pointer) = s.pointer.take() {
                    pointer.release();
                }
                s.focus = None;
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Seat {
    fn event(
        s: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { surface, .. } => s.focus = Some(surface),
            wl_pointer::Event::Leave { .. } => s.focus = None,
            _ => (),
        }
    }
}

delegate_noop!(Seat: ignore wl_compositor::WlCompositor);
delegate_noop!(Seat: ignore wl_subcompositor::WlSubcompositor);
delegate_noop!(Seat: ignore wl_subsurface::WlSubsurface);
delegate_noop!(Seat: ignore wl_surface::WlSurface);
delegate_noop!(Seat: ignore wl_shm::WlShm);
delegate_noop!(Seat: ignore wl_shm_pool::WlShmPool);
delegate_noop!(Seat: ignore wl_region::WlRegion);
delegate_noop!(Seat: ignore wl_buffer::WlBuffer);
delegate_noop!(Seat: ignore wp_viewport::WpViewport);
delegate_noop!(Seat: ignore wp_viewporter::WpViewporter);

struct VisibleLayout {
    anchor: Id,
    image: Id,
    position: Pos2,
    size: Vec2,
}

struct Visible {
    layout: VisibleLayout,
    role: wl_subsurface::WlSubsurface,
    surface: wl_surface::WlSurface,
    viewport: Option<wp_viewport::WpViewport>,
    buffer: wl_buffer::WlBuffer,
}

impl Drop for Visible {
    fn drop(&mut self) {
        if let Some(v) = self.viewport.take() {
            v.destroy();
        }
        self.role.destroy();
        self.surface.destroy();
        self.buffer.destroy();
    }
}

pub(in crate::ui_egui::app::countdown) struct Host {
    queue: EventQueue<Seat>,
    state: Seat,
    comp: wl_compositor::WlCompositor,
    sub: wl_subcompositor::WlSubcompositor,
    shm: wl_shm::WlShm,
    seat: wl_seat::WlSeat,
    viewporter: Option<wp_viewporter::WpViewporter>,
    visible: Option<Visible>,
    focus_waits: u8,
    retried_bounds: bool,
}

impl Drop for Host {
    fn drop(&mut self) {
        self.visible.take();
        if let Some(pointer) = self.state.pointer.take() {
            pointer.release();
        }
        self.seat.release();
        if let Some(v) = self.viewporter.take() {
            v.destroy();
        }
        self.sub.destroy();
        let _ = self.queue.flush();
    }
}

impl Host {
    pub(super) fn new(frame: &eframe::Frame) -> Option<Self> {
        let RawDisplayHandle::Wayland(handle) = frame.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: eframe owns the Wayland display for the event loop's lifetime.
        // This guest queue lives only in its App, is dropped with it, and never
        // transfers display ownership or dispatches winit's own event queue.
        let backend = unsafe {
            wayland_backend::client::Backend::from_foreign_display(handle.display.as_ptr().cast())
        };
        let connection = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<Seat>(&connection).ok()?;
        let h = queue.handle();
        let comp = globals.bind(&h, 4..=4, ()).ok()?;
        let sub = globals.bind(&h, 1..=1, ()).ok()?;
        let shm = globals.bind(&h, 1..=1, ()).ok()?;
        let viewporter = globals.bind(&h, 1..=1, ()).ok();
        let seat = globals.bind(&h, 5..=5, ()).ok()?;
        // Let the normal event loop receive seat capabilities and pointer
        // focus instead of blocking the UI on two more round trips.
        queue.flush().ok()?;
        Some(Self {
            queue,
            state: Seat::default(),
            comp,
            sub,
            shm,
            seat,
            viewporter,
            visible: None,
            focus_waits: 0,
            retried_bounds: false,
        })
    }

    pub(super) fn update(&mut self, ctx: &Context, request: Option<&Request>) -> Option<()> {
        // Drop the previous surface even if focus or placement has just
        // become unavailable. Keeping it here also allows reuse on idle frames.
        let previous = self.visible.take();
        self.queue.dispatch_pending(&mut self.state).ok()?;
        let Some(req) = request else {
            self.focus_waits = 0;
            self.retried_bounds = false;
            return Some(());
        };
        let Some(parent) = self.state.focus.as_ref().filter(|p| p.is_alive()) else {
            if self.focus_waits >= 6 {
                return None;
            }
            self.focus_waits += 1;
            self.queue.flush().ok()?;
            ctx.request_repaint_after_secs(0.02);
            return Some(());
        };
        self.focus_waits = 0;
        let c = &req.callout;
        let zoom = ctx.zoom_factor();
        let anchor = Id::new((
            req.owner,
            parent.id(),
            [req.pointer.x.to_bits(), req.pointer.y.to_bits()],
            req.scale.to_bits(),
            zoom.to_bits(),
            [req.client_size.x.to_bits(), req.client_size.y.to_bits()],
            [c.size.x.to_bits(), c.size.y.to_bits()],
        ));
        let image = Id::new((
            c.heading.text(),
            c.content.text(),
            c.title,
            c.body,
            c.title_text,
            c.body_text,
        ));
        let points = c.size + Vec2::splat(2. * INSET);
        let size = (points * zoom).ceil();
        // A ticking timer or a visual warning can change the text or colours
        // without requiring another round trip to the desktop.
        let position = match previous {
            Some(old) if old.layout.anchor == anchor => {
                if old.layout.image == image {
                    self.visible = Some(old);
                    return Some(());
                }
                old.layout.position
            }
            _ => {
                let Some((owner, area, other)) = cinnamon::callout_bounds() else {
                    // A busy compositor may miss a single bounded query.
                    // Retry on a later frame only if the hover is still active.
                    if self.retried_bounds {
                        return None;
                    }
                    self.retried_bounds = true;
                    ctx.request_repaint_after_secs(0.05);
                    return Some(());
                };
                self.retried_bounds = false;
                outside(owner, area, &other, req.pointer * zoom, size, 6.)?
            }
        };
        self.show(
            ctx,
            req,
            parent.clone(),
            VisibleLayout {
                position,
                size,
                anchor,
                image,
            },
        )
    }

    fn show(
        &mut self,
        ctx: &Context,
        req: &Request,
        parent: wl_surface::WlSurface,
        layout: VisibleLayout,
    ) -> Option<()> {
        let VisibleLayout { position, size, .. } = layout;
        let zoom = ctx.zoom_factor();
        let scale = (req.scale / zoom).round().max(1.) as i32;
        let pixels = if self.viewporter.is_some() {
            ((req.callout.size + Vec2::splat(2. * INSET)) * req.scale).ceil()
        } else {
            size * scale as f32
        };
        if !pixels.is_finite()
            || pixels.min_elem() < 1.
            || pixels.max_elem() > 8192.
            || pixels.x * pixels.y > 4_194_304.
        {
            return None;
        }
        let (w, h) = (pixels.x as i32, pixels.y as i32);
        let file = buffer::draw(req, w, h)?;
        let q = self.queue.handle();
        let surface = self.comp.create_surface(&q, ());
        let role = self.sub.get_subsurface(&surface, &parent, &q, ());
        // An empty input region lets clicks pass to the desktop beneath.
        let empty = self.comp.create_region(&q, ());
        surface.set_input_region(Some(&empty));
        empty.destroy();
        role.set_position(position.x.round() as i32, position.y.round() as i32);
        let viewport = self.viewporter.as_ref().map(|v| {
            let vp = v.get_viewport(&surface, &q, ());
            vp.set_destination(size.x as i32, size.y as i32);
            vp
        });
        if viewport.is_none() {
            surface.set_buffer_scale(scale);
        }
        let pool = self.shm.create_pool(file.as_fd(), w * h * 4, &q, ());
        let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, &q, ());
        pool.destroy();
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, w, h);
        surface.commit();
        self.visible = Some(Visible {
            layout,
            role,
            surface,
            viewport,
            buffer,
        });
        // The next regular parent commit latches position and pixels together.
        ctx.request_repaint();
        self.queue.flush().ok()
    }
}
