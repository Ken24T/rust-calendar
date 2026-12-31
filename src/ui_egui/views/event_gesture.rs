//! One pointer gesture for the whole view. Capture what was pressed before
//! egui's drag threshold, then resolve the release after visiting every cell.
use super::event_change::{propose, Action, Target};
use super::event_rendering::parse_color;
use super::time_slots::TimeSlot;
use crate::models::event::Event;
use crate::ui_egui::{commands::UpdateEventCommand, drag::DragView, resize_drawing::draw_interval};
use chrono::{Local, NaiveDate};
use egui::{Color32, Context, CursorIcon, Id, Key, Rect, Response, Stroke, Ui};

#[derive(Clone)]
struct Press {
    widget: Id,
    view: DragView,
    date: NaiveDate,
    event: Event,
    action: Action,
}

/// Only the press survives between frames. In particular a release outside
/// the grid must never reuse the last slot the pointer happened to cross.
pub(super) struct GestureFrame {
    view: DragView,
    date: NaiveDate,
    press: Option<Press>,
    dragging: bool,
    target: Option<Target>,
    visible_slots: Vec<(TimeSlot, Rect)>,
}

pub(super) type DropResult = Result<Box<UpdateEventCommand>, &'static str>;

fn storage() -> Id {
    Id::new("calendar_event_press")
}

impl GestureFrame {
    pub fn begin(ctx: &Context, view: DragView, date: NaiveDate) -> Self {
        let press = ctx
            .data_mut(|data| data.remove_temp::<Option<Press>>(storage()))
            .flatten()
            .filter(|p| p.view == view && p.date == date)
            .filter(|_| {
                ctx.input(|i| {
                    i.focused && !i.key_pressed(Key::Escape) && !i.pointer.primary_pressed()
                })
            });
        let dragging = press.as_ref().is_some_and(|p| {
            ctx.dragged_id() == Some(p.widget) || ctx.drag_stopped_id() == Some(p.widget)
        });
        Self {
            view,
            date,
            press,
            dragging,
            target: None,
            visible_slots: Vec::new(),
        }
    }

    pub fn dragging(&self) -> bool {
        self.dragging
    }

    pub fn press(&mut self, response: &Response, event: &Event, action: Action) {
        if response.is_pointer_button_down_on()
            && response.ctx.input(|i| i.pointer.primary_pressed())
        {
            self.press = Some(Press {
                widget: response.id,
                view: self.view,
                date: self.date,
                event: event.clone(),
                action,
            });
        }
    }

    pub fn ribbon(&mut self, ui: &Ui, rect: Rect, day: NaiveDate) {
        if self.dragging && ui.rect_contains_pointer(rect) {
            self.target = Some(Target::Ribbon(day));
        }
    }

    pub fn slot(&mut self, ui: &Ui, slot: TimeSlot, response: &Response) {
        let rect = response.rect;
        if !self.dragging || !ui.is_rect_visible(rect) {
            return;
        }
        let Some(press) = &self.press else { return };
        if press.event.all_day {
            return;
        }
        if matches!(press.action, Action::Resize(_)) {
            self.visible_slots.push((slot, rect));
        }
        // A small drag within the pressed cell must not round a 10:07
        // appointment to 10:00, or move it onto its own continuation.
        if press.widget != response.id && ui.rect_contains_pointer(rect) {
            self.target = Some(Target::Slot(slot));
            if matches!(press.action, Action::Move) {
                let highlight = rect.shrink2(egui::vec2(3., 2.));
                let color =
                    match propose(&press.event, press.action, Target::Slot(slot), Local::now()) {
                        Ok(_) => Color32::from_rgb(120, 200, 120),
                        Err(_) => Color32::from_rgb(210, 80, 80),
                    };
                ui.painter()
                    .rect_filled(highlight, 2., color.linear_multiply(0.14));
                ui.painter()
                    .rect_stroke(highlight, 2., Stroke::new(1.5_f32, color));
            }
        }
    }

    /// Called inside the grid's scroll area so the preview shares its clip.
    pub fn finish(mut self, ui: &Ui) -> Option<DropResult> {
        let ctx = ui.ctx();
        let press = self.press.take()?;
        if ctx.input(|i| i.pointer.primary_down()) {
            if self.dragging {
                let cursor = match press.action {
                    Action::Move => CursorIcon::Grabbing,
                    Action::Resize(handle) => handle.cursor_icon(),
                };
                ctx.set_cursor_icon(cursor);
                self.preview(ui, &press);
            }
            ctx.data_mut(|data| data.insert_temp(storage(), Some(press)));
            return None;
        }
        if !self.dragging || !ctx.input(|i| i.pointer.primary_released()) {
            return None;
        }
        let next = propose(&press.event, press.action, self.target?, Local::now());
        next.transpose().map(|result| {
            result.map(|changed| Box::new(UpdateEventCommand::new(press.event, changed)))
        })
    }

    fn preview(&self, ui: &Ui, press: &Press) {
        let Some(Target::Slot(slot)) = self.target else {
            return;
        };
        if !matches!(press.action, Action::Resize(_)) {
            return;
        }
        let Ok(Some(next)) = propose(&press.event, press.action, Target::Slot(slot), Local::now())
        else {
            return;
        };
        let color = next
            .color
            .as_deref()
            .and_then(parse_color)
            .unwrap_or(Color32::from_rgb(100, 150, 200));
        let margin = if self.view == DragView::Day { 55. } else { 4. };
        for (slot, rect) in &self.visible_slots {
            draw_interval(
                ui,
                *rect,
                slot.start..slot.end,
                next.start.naive_local()..next.end.naive_local(),
                color,
                margin,
            );
        }
    }
}
