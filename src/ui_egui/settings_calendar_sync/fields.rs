//! Shared fields for adding a calendar and editing a saved subscription.
use super::CalendarSource;
use crate::models::calendar_source::{SYNC_CAPABILITY_READ_ONLY, SYNC_CAPABILITY_READ_WRITE};
use crate::services::calendar_sync::{links, ConfirmOriginalCalendar};
use egui::{Align, CollapsingHeader, DragValue, FontSelection, Response, RichText, TextEdit, Ui};
use zeroize::Zeroize;

/// Stack labels when the window is too narrow for the example text.
fn row<R>(ui: &mut Ui, label: &str, field: impl FnOnce(&mut Ui) -> R) -> R {
    if ui.available_width() < 380.0 {
        ui.label(label);
        ui.scope(field).inner
    } else {
        ui.horizontal(|ui| {
            let width = ui.label(label).rect.width();
            ui.add_space((116.0 - width).max(0.0));
            field(ui)
        })
        .inner
    }
}

/// The calendar theme uses the window fill for text inputs. Give the
/// resting field a visible edge and differentiate hints from saved text.
pub(super) fn text(
    ui: &mut Ui,
    label: &str,
    value: &mut String,
    hint: &str,
    private: bool,
) -> Response {
    row(ui, label, |ui| {
        let stroke = egui::Stroke::new(1.0_f32, ui.visuals().text_color().gamma_multiply(0.45));
        ui.visuals_mut().widgets.inactive.bg_stroke = stroke;
        ui.add(
            TextEdit::singleline(value)
                .desired_width(f32::INFINITY)
                .margin(egui::vec2(6.0, 4.0))
                .password(private)
                .hint_text(
                    egui::RichText::new(hint)
                        .italics()
                        .color(ui.visuals().text_color().gamma_multiply(0.72)),
                ),
        )
    })
}

/// Reveal the contents of a section opened near the bottom of Settings.
pub(super) fn disclosure(ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui)) {
    let panel = ui.collapsing(label, contents);
    if !panel.fully_closed() && !panel.fully_open() {
        ui.scroll_to_cursor(None);
    }
}

/// The caller scopes this header to the saved source ID, so changing the
/// calendar name or its sync status never opens or closes another calendar.
pub(super) fn google_calendar(
    ui: &mut Ui,
    source: &CalendarSource,
    editing: bool,
    contents: impl FnOnce(&mut Ui),
) {
    let access = if source.sync_capability == SYNC_CAPABILITY_READ_WRITE {
        "Read and write"
    } else {
        "Read only"
    };
    let schedule = if source.enabled {
        format!("Every {} min", source.poll_interval_minutes)
    } else {
        "Paused".to_owned()
    };
    let link = link_warning(source);
    let warning = match source.last_sync_status.as_deref() {
        _ if link.is_some() => Some("Check private link"),
        Some("failed") => Some("Sync failed"),
        Some("backoff") => Some("Waiting to retry"),
        _ if source.last_error.is_some() => Some("Check sync"),
        _ => None,
    };

    // Pre-wrap the label as CollapsingHeader otherwise extends past the scrollbar.
    let mut job = egui::text::LayoutJob::default();
    let mut append = |text: RichText| {
        text.append_to(&mut job, ui.style(), FontSelection::Default, Align::Center);
    };
    append(RichText::new(&source.name).strong().size(15.0));
    append(RichText::new(format!("  ·  {access}  ·  {schedule}")));
    if let Some(warning) = warning {
        append(RichText::new(format!("  ·  {warning}")).color(ui.visuals().warn_fg_color));
    }
    if editing {
        append(RichText::new("  ·  Editing").italics());
    }
    job.wrap.max_width =
        (ui.available_width() - ui.spacing().indent - ui.spacing().button_padding.x).max(1.0);
    let label = ui.fonts(|fonts| fonts.layout_job(job));
    let framed = ui.visuals().collapsing_header_frame;
    ui.visuals_mut().collapsing_header_frame = true;
    let panel = CollapsingHeader::new(label)
        .id_source("google_calendar")
        .show(ui, |ui| {
            ui.visuals_mut().collapsing_header_frame = framed;
            if let Some(message) = link {
                ui.colored_label(ui.visuals().warn_fg_color, message);
            }
            contents(ui);
        });
    if !panel.fully_closed() && !panel.fully_open() {
        ui.scroll_to_cursor(None);
    }
}

fn link_warning(source: &CalendarSource) -> Option<&'static str> {
    if links::needs_protection(&source.ics_url) {
        Some("Unlock the desktop credential store, then choose Edit calendar and Update to protect the link.")
    } else if source.ics_url == links::MISSING_FEED {
        Some("Private link missing. Choose Edit calendar and enter the original link to resume sync.")
    } else {
        None
    }
}

pub(super) struct CalendarSourceDraft {
    name: String,
    ics_url: String,
    poll_interval_minutes: i64,
    sync_past_days: i64,
    sync_future_days: i64,
    sync_capability: String,
    enabled: bool,
    pub(super) error: Option<String>,
    pub(super) reveal: bool,
    pub(super) confirm_remove: bool,
    pub(super) confirm_original: bool,
}

impl Drop for CalendarSourceDraft {
    fn drop(&mut self) {
        self.ics_url.zeroize();
    }
}

impl CalendarSourceDraft {
    pub(super) fn new(source: &CalendarSource) -> Self {
        Self {
            name: source.name.clone(),
            ics_url: String::new(),
            poll_interval_minutes: source.poll_interval_minutes,
            sync_past_days: source.sync_past_days,
            sync_future_days: source.sync_future_days,
            sync_capability: source.sync_capability.clone(),
            enabled: source.enabled,
            error: None,
            reveal: !source.is_outlook(),
            confirm_remove: false,
            confirm_original: false,
        }
    }

    pub(super) fn changed(&self, source: &CalendarSource) -> bool {
        !self.ics_url.trim().is_empty()
            || self.name.trim() != source.name
            || self.poll_interval_minutes != source.poll_interval_minutes
            || self.sync_past_days != source.sync_past_days
            || self.sync_future_days != source.sync_future_days
            || self.sync_capability != source.sync_capability
            || self.enabled != source.enabled
    }

    pub(super) fn values(&self, source: &CalendarSource) -> CalendarSource {
        CalendarSource {
            id: source.id,
            source_type: source.source_type.clone(),
            name: self.name.trim().to_owned(),
            ics_url: if self.ics_url.trim().is_empty() {
                source.ics_url.clone()
            } else {
                self.ics_url.trim().to_owned()
            },
            enabled: self.enabled,
            poll_interval_minutes: self.poll_interval_minutes,
            sync_past_days: self.sync_past_days,
            sync_future_days: self.sync_future_days,
            sync_capability: self.sync_capability.clone(),
            ..Default::default()
        }
    }

    pub(super) fn show_error(&mut self, error: anyhow::Error, adding: bool) {
        self.reveal = true;
        self.confirm_original = error.is::<ConfirmOriginalCalendar>();
        self.error = if self.confirm_original {
            None // The reconnect action has its own warning.
        } else if self.name.trim().is_empty() {
            Some("Enter a calendar name.".into())
        } else if (adding || !self.ics_url.trim().is_empty())
            && !CalendarSource::is_valid_google_ics_url(&self.ics_url)
        {
            Some("Paste the Google Calendar address ending in .ics into Private link (ICS).".into())
        } else {
            Some(error.to_string())
        };
    }

    pub(super) fn render(&mut self, ui: &mut Ui, source: Option<&CalendarSource>) {
        if text(ui, "Calendar name", &mut self.name, "e.g. Work", false).changed() {
            self.error = None;
        }
        let google = !source.is_some_and(CalendarSource::is_outlook);
        if google {
            let hint = if source.is_some_and(|s| s.ics_url != links::MISSING_FEED) {
                "Leave blank to keep the saved link"
            } else {
                "Paste the calendar’s iCal address"
            };
            if text(ui, "Private link (ICS)", &mut self.ics_url, hint, true).changed() {
                self.confirm_original = false;
                self.error = None;
            }
        }
        row(ui, "Check every", |ui| {
            ui.add(
                DragValue::new(&mut self.poll_interval_minutes)
                    .range(1..=1440)
                    .suffix(" min"),
            );
        });
        row(ui, "Include events", |ui| {
            ui.horizontal_wrapped(|ui| {
                let back = if self.sync_past_days == 1 {
                    " day back"
                } else {
                    " days back"
                };
                let ahead = if self.sync_future_days == 1 {
                    " day ahead"
                } else {
                    " days ahead"
                };
                ui.add(
                    DragValue::new(&mut self.sync_past_days)
                        .range(0..=3650)
                        .suffix(back),
                );
                ui.add(
                    DragValue::new(&mut self.sync_future_days)
                        .range(1..=3650)
                        .suffix(ahead),
                );
            });
        });
        if source.is_some() {
            let toggle = if google {
                "Sync this calendar"
            } else {
                "Enabled"
            };
            ui.checkbox(&mut self.enabled, toggle).on_hover_text(
                "Clear this to pause syncing and keep local events and pending edits.",
            );
        }
        if google {
            let mut writable = self.sync_capability == SYNC_CAPABILITY_READ_WRITE;
            if ui.checkbox(&mut writable, "Send edits to Google").changed() {
                self.error = None;
                self.sync_capability = if writable {
                    SYNC_CAPABILITY_READ_WRITE.to_owned()
                } else {
                    SYNC_CAPABILITY_READ_ONLY.to_owned()
                };
            }
            if writable && source.is_none_or(|s| s.sync_capability != SYNC_CAPABILITY_READ_WRITE) {
                ui.label("Connect your Google account first. Sync can send queued edits.");
            }
        }
    }
}
