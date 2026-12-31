// Service module exports
// This file will be populated as services are implemented

pub mod backup;
pub mod calendar_sync;
pub mod category;
pub mod countdown;
pub(crate) mod credentials;
pub mod database;
pub mod event;
pub mod google_account;
pub mod icalendar;
pub mod notification;
mod oauth_callback;
pub mod outbound_sync;
pub mod pdf;
pub mod reminder;
pub mod settings;
pub mod sync_conflict;
pub mod template;
pub mod theme; // Theme service - adapted for egui
