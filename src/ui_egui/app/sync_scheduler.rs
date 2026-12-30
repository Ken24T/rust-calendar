use chrono::{DateTime, Duration, Local};
use std::time::Duration as StdDuration;
use std::{sync::mpsc, thread};

use super::CalendarApp;
use crate::services::calendar_sync::scheduler::SchedulerTickResult;
use crate::services::database::Database;

impl CalendarApp {
    /// Manual sync can finish after Settings closes or while the app is hidden.
    pub(super) fn poll_manual_sync(&mut self, ctx: &egui::Context) {
        if crate::ui_egui::settings_calendar_sync::poll_sync_result(
            ctx,
            &mut self.state.settings_dialog_state.sync,
        ) {
            self.refresh_linked_countdowns(ctx);
        }
    }

    pub(super) fn run_calendar_sync_scheduler(&mut self, ctx: &egui::Context) {
        self.run_calendar_sync_scheduler_at(ctx, Local::now());
    }

    // Use the scheduler's wall clock. Linux monotonic timers can pause
    // during suspend even when the source's next poll is already overdue.
    pub(super) fn run_calendar_sync_scheduler_at(
        &mut self,
        ctx: &egui::Context,
        now: DateTime<Local>,
    ) {
        if let Some(rx) = &self.calendar_sync_result_rx {
            match rx.try_recv() {
                Ok(Ok(result)) => {
                    self.calendar_sync_in_progress = false;
                    self.calendar_sync_result_rx = None;
                    self.apply_scheduler_result(result, ctx, now);
                    return;
                }
                Ok(Err(err)) => {
                    log::error!("Scheduled calendar sync tick failed: {}", err);
                    self.calendar_sync_in_progress = false;
                    self.calendar_sync_result_rx = None;
                    self.calendar_sync_status_is_error = true;
                    self.calendar_sync_status_message =
                        Some("⚠ Calendar sync scheduler error".to_string());
                    self.calendar_sync_next_due_in = Some(StdDuration::from_secs(60));
                    self.calendar_sync_poll_due_at = Some(now + Duration::minutes(1));
                    ctx.request_repaint_after(StdDuration::from_secs(60));
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.calendar_sync_in_progress = true;
                    self.calendar_sync_status_is_error = false;
                    if self.calendar_sync_status_message.is_none() {
                        self.calendar_sync_status_message =
                            Some("↻ Calendar sync running…".to_string());
                    }
                    ctx.request_repaint_after(StdDuration::from_millis(500));
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.calendar_sync_in_progress = false;
                    self.calendar_sync_result_rx = None;
                    self.calendar_sync_status_is_error = true;
                    self.calendar_sync_status_message =
                        Some("⚠ Calendar sync scheduler worker disconnected".to_string());
                    self.calendar_sync_next_due_in = Some(StdDuration::from_secs(60));
                    self.calendar_sync_poll_due_at = Some(now + Duration::minutes(1));
                    ctx.request_repaint_after(StdDuration::from_secs(60));
                    return;
                }
            }
        }

        if self.calendar_sync_in_progress {
            ctx.request_repaint_after(StdDuration::from_millis(500));
            return;
        }

        let sync = &mut self.state.settings_dialog_state.sync;
        if sync.has_active_worker() {
            // poll_manual_sync collects the worker even when Settings closes.
            ctx.request_repaint_after(StdDuration::from_millis(500));
            return;
        }
        if std::mem::take(&mut sync.sources_changed) {
            self.calendar_sync_idle = false;
            self.calendar_sync_poll_due_at = None;
        }
        if self.calendar_sync_idle {
            return;
        }
        if let Some(due_at) = self.calendar_sync_poll_due_at {
            if now < due_at {
                let remaining = (due_at - now).to_std().unwrap_or_default();
                self.calendar_sync_next_due_in = Some(remaining);
                ctx.request_repaint_after(remaining.min(StdDuration::from_secs(1)));
                return;
            }
        }

        let scheduler = self.calendar_sync_scheduler.clone();
        let db_path = self.context.database().path().to_string();
        let (tx, rx) = mpsc::channel::<Result<SchedulerTickResult, String>>();
        self.calendar_sync_result_rx = Some(rx);
        self.calendar_sync_in_progress = true;
        self.calendar_sync_next_due_in = None;
        self.calendar_sync_poll_due_at = None;
        self.calendar_sync_status_is_error = false;
        self.calendar_sync_status_message = Some("↻ Calendar sync running…".to_string());

        thread::spawn(move || {
            let result = (|| -> Result<SchedulerTickResult, String> {
                let db = Database::new(&db_path).map_err(|err| err.to_string())?;
                let mut scheduler = scheduler
                    .lock()
                    .map_err(|_| "Calendar sync scheduler lock poisoned".to_string())?;
                scheduler
                    .tick(db.connection())
                    .map_err(|err| err.to_string())
            })();

            let _ = tx.send(result);
        });

        ctx.request_repaint_after(StdDuration::from_millis(500));
    }

    fn apply_scheduler_result(
        &mut self,
        result: SchedulerTickResult,
        ctx: &egui::Context,
        now: DateTime<Local>,
    ) {
        if result.attempted_count() == 0 {
            self.calendar_sync_status_message = None;
            self.calendar_sync_status_is_error = false;
            if result.next_due_at.is_none() {
                self.calendar_sync_idle = true;
                self.calendar_sync_next_due_in = None;
                self.calendar_sync_poll_due_at = None;
                return;
            }
        }
        // A result can sit in the channel while the laptop sleeps. Keep the
        // original deadline and run a single overdue poll on the next frame.
        let due_at = result
            .next_due_at
            .unwrap_or_else(|| now + Duration::minutes(1));
        let wait = (due_at - now).to_std().unwrap_or_default();
        self.calendar_sync_next_due_in = Some(wait);
        self.calendar_sync_poll_due_at = Some(due_at);

        if result.failed_after_possible_writes
            || result
                .successful
                .iter()
                .any(|run| run.affects_linked_events())
        {
            self.refresh_linked_countdowns(ctx);
        }
        if result.attempted_count() > 0 {
            log::info!(
                "Scheduled calendar sync tick: attempted={}, successful={}, failed={}",
                result.attempted_count(),
                result.successful.len(),
                result.failed_sources.len()
            );

            if !result.failed_sources.is_empty() {
                self.calendar_sync_status_is_error = true;
                self.calendar_sync_status_message = Some(format!(
                    "⚠ Calendar sync: {} succeeded, {} failed",
                    result.successful.len(),
                    result.failed_sources.len()
                ));

                for (source_id, error) in &result.failed_sources {
                    log::warn!(
                        "Scheduled calendar sync failed for source {}: {}",
                        source_id,
                        error
                    );
                }
            } else {
                let created: usize = result.successful.iter().map(|item| item.created).sum();
                let updated: usize = result.successful.iter().map(|item| item.updated).sum();
                let deleted: usize = result.successful.iter().map(|item| item.deleted).sum();
                self.calendar_sync_status_is_error = false;
                self.calendar_sync_status_message = Some(format!(
                    "✔ Calendar sync: {} source(s) (+{} ~{} -{})",
                    result.successful.len(),
                    created,
                    updated,
                    deleted
                ));
            }

            ctx.request_repaint();
        }

        ctx.request_repaint_after(wait.min(StdDuration::from_secs(1)));
    }
}
