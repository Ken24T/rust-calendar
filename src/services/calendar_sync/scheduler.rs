#![allow(dead_code)]

use std::collections::HashMap;
use std::time::Duration as StdDuration;

use anyhow::Result;
use chrono::{DateTime, Duration, Local};
use rusqlite::Connection;

use super::engine::{CalendarSyncEngine, SyncRunResult};
use super::google_api::GoogleCalendarApiError;
use super::sanitizer;
use super::CalendarSourceService;

#[derive(Debug, Clone, Default)]
struct SourceScheduleState {
    next_run_at: Option<DateTime<Local>>,
    consecutive_failures: u32,
}

#[derive(Debug, Clone, Default)]
pub struct SchedulerTickResult {
    pub attempted_source_ids: Vec<i64>,
    pub successful: Vec<SyncRunResult>,
    pub failed_sources: Vec<(i64, String)>,
    pub next_due_in: Option<StdDuration>,
    /// Keep the deadline if the desktop sleeps before collecting the result.
    pub next_due_at: Option<DateTime<Local>>,
}

impl SchedulerTickResult {
    fn set_due(&mut self, deadline: Option<DateTime<Local>>, now: DateTime<Local>) {
        self.next_due_at = deadline;
        self.next_due_in = deadline.map(|due| (due - now).to_std().unwrap_or_default());
    }

    pub fn attempted_count(&self) -> usize {
        self.attempted_source_ids.len()
    }
}

pub struct CalendarSyncScheduler {
    source_state: HashMap<i64, SourceScheduleState>,
    max_backoff_minutes: i64,
    startup_sync_ready_at: Option<DateTime<Local>>,
}

impl Default for CalendarSyncScheduler {
    fn default() -> Self {
        Self::new()
    }
}

impl CalendarSyncScheduler {
    pub fn new() -> Self {
        Self::with_startup_delay(Duration::seconds(20))
    }

    pub fn with_startup_delay(startup_delay: Duration) -> Self {
        let startup_sync_ready_at = if startup_delay <= Duration::zero() {
            None
        } else {
            Local::now().checked_add_signed(startup_delay)
        };

        Self {
            source_state: HashMap::new(),
            max_backoff_minutes: 60,
            startup_sync_ready_at,
        }
    }

    pub fn tick(&mut self, conn: &Connection) -> Result<SchedulerTickResult> {
        let engine = CalendarSyncEngine::new(conn)?;
        self.tick_with_clock(conn, Local::now, |source_id| engine.sync_source(source_id))
    }

    pub fn tick_with_runner_at<F>(
        &mut self,
        conn: &Connection,
        now: DateTime<Local>,
        runner: F,
    ) -> Result<SchedulerTickResult>
    where
        F: FnMut(i64) -> Result<SyncRunResult>,
    {
        self.tick_with_clock(conn, || now, runner)
    }

    fn tick_with_clock(
        &mut self,
        conn: &Connection,
        clock: impl Fn() -> DateTime<Local>,
        mut runner: impl FnMut(i64) -> Result<SyncRunResult>,
    ) -> Result<SchedulerTickResult> {
        let now = clock();
        let mut result = SchedulerTickResult::default();
        if let Some(ready_at) = self.startup_sync_ready_at {
            if now < ready_at {
                result.set_due(Some(ready_at), now);
                return Ok(result);
            }

            self.startup_sync_ready_at = None;
        }

        let source_service = CalendarSourceService::new(conn);
        let sources = source_service.list_all()?;

        let enabled_sources = sources
            .into_iter()
            .filter(|source| source.enabled)
            .collect::<Vec<_>>();

        self.source_state.retain(|source_id, _| {
            enabled_sources
                .iter()
                .any(|source| source.id == Some(*source_id))
        });

        for source in enabled_sources {
            let Some(source_id) = source.id else {
                continue;
            };

            let now = clock();
            let state = self.source_state.entry(source_id).or_default();
            let is_due = state
                .next_run_at
                .is_none_or(|next_run_at| now >= next_run_at);
            if !is_due {
                continue;
            }

            result.attempted_source_ids.push(source_id);

            // A corrupted interval must not panic the worker, poison the
            // scheduler mutex or prevent other calendars from syncing.
            let interval = source.poll_interval_minutes.max(1);
            if checked_deadline(now, interval).is_none() {
                result
                    .failed_sources
                    .push((source_id, "Invalid calendar poll interval".into()));
                state.next_run_at = checked_deadline(now, self.max_backoff_minutes);
                continue;
            }
            match runner(source_id) {
                Ok(sync_result) => {
                    state.consecutive_failures = 0;
                    state.next_run_at = checked_deadline(clock(), interval);
                    result.successful.push(sync_result);
                }
                Err(err) => {
                    state.consecutive_failures = state.consecutive_failures.saturating_add(1);
                    let backoff_minutes = Self::calculate_backoff_minutes_for_error(
                        source.poll_interval_minutes,
                        state.consecutive_failures,
                        self.max_backoff_minutes,
                        &err,
                    );
                    // Retry-After starts when the response arrives, even for
                    // a slow request or a batch containing multiple sources.
                    let finished = clock();
                    state.next_run_at = checked_deadline(finished, backoff_minutes)
                        .or_else(|| checked_deadline(finished, self.max_backoff_minutes));

                    let redacted_error =
                        sanitizer::sanitize_error_message(&err.to_string(), &source.ics_url);
                    result.failed_sources.push((source_id, redacted_error));
                }
            }
        }

        let next_due_at = self
            .source_state
            .values()
            .filter_map(|state| state.next_run_at)
            .min();

        result.set_due(next_due_at, clock());
        Ok(result)
    }

    fn calculate_backoff_minutes(
        base_poll_minutes: i64,
        failures: u32,
        max_backoff_minutes: i64,
    ) -> i64 {
        let base = base_poll_minutes.max(1);
        if failures == 0 {
            return base;
        }

        let factor = 2_i64.saturating_pow(failures.min(10));
        let backoff = base.saturating_mul(factor);
        backoff.min(max_backoff_minutes.max(base))
    }

    fn calculate_backoff_minutes_for_error(
        base_poll_minutes: i64,
        failures: u32,
        max_backoff_minutes: i64,
        err: &anyhow::Error,
    ) -> i64 {
        if let Some(retry_after_minutes) = err
            .downcast_ref::<GoogleCalendarApiError>()
            .and_then(GoogleCalendarApiError::retry_after_minutes)
        {
            return retry_after_minutes.max(1);
        }

        Self::calculate_backoff_minutes(base_poll_minutes, failures, max_backoff_minutes)
    }
}

fn checked_deadline(now: DateTime<Local>, minutes: i64) -> Option<DateTime<Local>> {
    now.checked_add_signed(Duration::try_minutes(minutes)?)
}

#[cfg(test)]
mod tests {
    use super::CalendarSyncScheduler;
    use crate::services::calendar_sync::engine::SyncRunResult;
    use crate::services::calendar_sync::google_api::GoogleCalendarApiError;
    use crate::services::database::Database;
    use chrono::{Local, TimeZone};
    use rusqlite::params;

    fn create_source(
        conn: &rusqlite::Connection,
        name: &str,
        poll_minutes: i64,
        enabled: bool,
    ) -> i64 {
        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                name,
                "google_ics",
                format!("https://calendar.google.com/calendar/ical/{}%40gmail.com/private-token/basic.ics", name),
                enabled as i32,
                poll_minutes,
            ],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn tick_respects_poll_intervals() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        let s1 = create_source(conn, "source1", 15, true);
        let s2 = create_source(conn, "source2", 30, true);

        let mut scheduler = CalendarSyncScheduler::with_startup_delay(chrono::Duration::zero());
        let now = Local.with_ymd_and_hms(2026, 2, 27, 10, 0, 0).unwrap();

        let first = scheduler
            .tick_with_runner_at(conn, now, |source_id| {
                Ok(SyncRunResult {
                    source_id,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();

        assert_eq!(first.attempted_count(), 2);

        let second = scheduler
            .tick_with_runner_at(conn, now + chrono::Duration::minutes(5), |source_id| {
                Ok(SyncRunResult {
                    source_id,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();

        assert_eq!(second.attempted_count(), 0);

        let third = scheduler
            .tick_with_runner_at(conn, now + chrono::Duration::minutes(16), |source_id| {
                Ok(SyncRunResult {
                    source_id,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();

        assert_eq!(third.attempted_source_ids, vec![s1]);
        assert!(!third.attempted_source_ids.contains(&s2));
    }

    #[test]
    fn tick_isolates_failures_with_backoff() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        let failing = create_source(conn, "failing", 10, true);
        let healthy = create_source(conn, "healthy", 10, true);

        let mut scheduler = CalendarSyncScheduler::with_startup_delay(chrono::Duration::zero());
        let now = Local.with_ymd_and_hms(2026, 2, 27, 11, 0, 0).unwrap();

        let first = scheduler
            .tick_with_runner_at(conn, now, |source_id| {
                if source_id == failing {
                    anyhow::bail!("fetch failed for source {}", source_id);
                }
                Ok(SyncRunResult {
                    source_id,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();

        assert_eq!(first.attempted_count(), 2);
        assert_eq!(first.failed_sources.len(), 1);

        let second = scheduler
            .tick_with_runner_at(conn, now + chrono::Duration::minutes(11), |source_id| {
                Ok(SyncRunResult {
                    source_id,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();

        assert_eq!(second.attempted_source_ids, vec![healthy]);

        let third = scheduler
            .tick_with_runner_at(conn, now + chrono::Duration::minutes(21), |source_id| {
                Ok(SyncRunResult {
                    source_id,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();

        assert!(third.attempted_source_ids.contains(&failing));
    }

    #[test]
    fn tick_uses_retry_after_minutes_for_rate_limited_errors() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        let source_id = create_source(conn, "rate-limited", 10, true);

        let mut scheduler = CalendarSyncScheduler::with_startup_delay(chrono::Duration::zero());
        let now = Local.with_ymd_and_hms(2026, 2, 27, 13, 0, 0).unwrap();

        let first = scheduler
            .tick_with_runner_at(conn, now, |_source_id| {
                Err(anyhow::anyhow!(GoogleCalendarApiError::RetryAfter {
                    status_code: 429,
                    retry_after_minutes: 25,
                }))
            })
            .unwrap();

        assert_eq!(first.attempted_source_ids, vec![source_id]);
        assert_eq!(first.failed_sources.len(), 1);
        assert!(first.failed_sources[0].1.contains("retry after 25 minute"));

        let before_retry = scheduler
            .tick_with_runner_at(conn, now + chrono::Duration::minutes(24), |_source_id| {
                Ok(SyncRunResult::default())
            })
            .unwrap();
        assert_eq!(before_retry.attempted_count(), 0);

        let at_retry = scheduler
            .tick_with_runner_at(conn, now + chrono::Duration::minutes(25), |sid| {
                Ok(SyncRunResult {
                    source_id: sid,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();
        assert_eq!(at_retry.attempted_source_ids, vec![source_id]);
    }

    #[test]
    fn redact_error_hides_source_url() {
        let message = "Failed to fetch https://calendar.google.com/calendar/ical/a%40gmail.com/private-token/basic.ics";
        let source_url =
            "https://calendar.google.com/calendar/ical/a%40gmail.com/private-token/basic.ics";
        let redacted = super::sanitizer::sanitize_error_message(message, source_url);

        assert!(!redacted.contains(source_url));
        assert!(redacted.contains("***redacted-url***"));
    }

    #[test]
    fn tick_defers_initial_sync_until_startup_delay_elapses() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        let source_id = create_source(conn, "source1", 15, true);

        let mut scheduler =
            CalendarSyncScheduler::with_startup_delay(chrono::Duration::seconds(20));
        let now = Local.with_ymd_and_hms(2026, 2, 27, 12, 0, 0).unwrap();

        scheduler.startup_sync_ready_at = Some(now + chrono::Duration::seconds(20));

        let before_ready = scheduler
            .tick_with_runner_at(conn, now, |_source_id| Ok(SyncRunResult::default()))
            .unwrap();

        assert_eq!(before_ready.attempted_count(), 0);
        assert!(before_ready.next_due_in.is_some());

        let after_ready = scheduler
            .tick_with_runner_at(conn, now + chrono::Duration::seconds(21), |sid| {
                Ok(SyncRunResult {
                    source_id: sid,
                    ..SyncRunResult::default()
                })
            })
            .unwrap();

        assert_eq!(after_ready.attempted_source_ids, vec![source_id]);
    }

    #[test]
    fn invalid_poll_period_cannot_stop_a_healthy_source() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let invalid = create_source(conn, "bad", i64::MAX, true);
        let healthy = create_source(conn, "ok", 10, true);
        let mut scheduler = CalendarSyncScheduler::with_startup_delay(chrono::Duration::zero());
        let result = scheduler
            .tick_with_runner_at(conn, Local::now(), |source_id| {
                Ok(SyncRunResult {
                    source_id,
                    ..Default::default()
                })
            })
            .unwrap();
        assert_eq!(result.successful.len(), 1);
        assert_eq!(result.successful[0].source_id, healthy);
        assert_eq!(result.failed_sources[0].0, invalid);
    }

    #[test]
    fn slow_polls_keep_distinct_deadlines_and_do_not_repeat_missed_polls() {
        use chrono::Duration;
        use std::cell::Cell;
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let first = create_source(conn, "first", 10, true);
        let second = create_source(conn, "second", 60, true);
        let mut scheduler = CalendarSyncScheduler::with_startup_delay(Duration::zero());
        let start = Local::now();
        let clock = Cell::new(start);
        let result = scheduler
            .tick_with_clock(
                conn,
                || clock.get(),
                |id| {
                    if id == first {
                        clock.set(start + Duration::minutes(3));
                        return Err(GoogleCalendarApiError::RetryAfter {
                            status_code: 503,
                            retry_after_minutes: 45,
                        }
                        .into());
                    }
                    assert_eq!(id, second);
                    clock.set(start + Duration::minutes(10));
                    Ok(SyncRunResult {
                        source_id: id,
                        ..Default::default()
                    })
                },
            )
            .unwrap();
        assert_eq!(result.next_due_at, Some(start + Duration::minutes(48)));
        assert_eq!(
            result.next_due_in,
            Some(std::time::Duration::from_secs(38 * 60))
        );
        let resume = start + Duration::hours(12);
        let catch_up = scheduler
            .tick_with_runner_at(conn, resume, |source_id| {
                Ok(SyncRunResult {
                    source_id,
                    ..Default::default()
                })
            })
            .unwrap();
        assert_eq!(catch_up.attempted_source_ids, [first, second]);
        assert_eq!(catch_up.next_due_at, Some(resume + Duration::minutes(10)));
        let next = scheduler
            .tick_with_runner_at(conn, resume, |_| panic!("duplicate retry"))
            .unwrap();
        assert_eq!(next.attempted_count(), 0);
    }
}
