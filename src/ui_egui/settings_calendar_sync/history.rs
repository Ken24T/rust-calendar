//! The last successful sync can predate the most recent attempt.
use super::{CalendarSource, SyncJobKind, SyncRunDiagnostics, SyncRunResult};
use chrono::{DateTime, Local, NaiveDateTime};
use egui::Ui;

#[derive(Clone, Copy)]
pub(super) struct Clock {
    use_24h: bool,
}

impl Clock {
    pub(super) fn new(format: &str) -> Self {
        Self {
            use_24h: format == "24h",
        }
    }

    pub(super) fn local(self, value: &str) -> String {
        let time = DateTime::parse_from_rfc3339(value)
            .map(|dt| dt.with_timezone(&Local))
            .or_else(|_| {
                // Older SQLite CURRENT_TIMESTAMP values are UTC.
                NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S")
                    .map(|dt| dt.and_utc().with_timezone(&Local))
            });
        let format = if self.use_24h {
            "%-d %b %Y, %H:%M"
        } else {
            "%-d %b %Y, %-I:%M %P"
        };
        time.map(|dt| dt.format(format).to_string())
            .unwrap_or_else(|_| value.to_owned())
    }
}

fn duration(ms: u128) -> String {
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.1} s", ms as f64 / 1000.0)
    }
}

pub(super) fn completion(name: &str, kind: SyncJobKind, run: &SyncRunResult) -> String {
    let action = match kind {
        SyncJobKind::Preview => "Preview only",
        SyncJobKind::Apply => "Sync complete",
    };
    let skipped = run.skipped_missing_uid + run.skipped_duplicate_uid + run.skipped_filtered;
    let counts = counts(&[
        (run.created as i64, "added"),
        (run.updated as i64, "updated"),
        (run.deleted as i64, "removed"),
        (run.unchanged as i64, "unchanged"),
        (skipped as i64, "skipped"),
        (run.conflicts as i64, "conflict"),
        (run.error_count as i64, "error"),
    ])
    .unwrap_or_else(|| "No changes".into());
    format!(
        "{action} · {name} · {}\n{counts}",
        duration(run.duration_ms)
    )
}

pub(super) fn counts(items: &[(i64, &str)]) -> Option<String> {
    let parts: Vec<_> = items
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|&(n, label)| {
            let plural = if n > 1 && matches!(label, "error" | "conflict") {
                "s"
            } else {
                ""
            };
            format!("{n} {label}{plural}")
        })
        .collect();
    (!parts.is_empty()).then(|| parts.join("  ·  "))
}

fn outcome(status: &str) -> &str {
    match status {
        "success" => "Synced",
        "failed" => "Sync failed",
        "backoff" => "Waiting to retry",
        other => other,
    }
}

pub(super) fn error_text(error: &str) -> &str {
    if error.starts_with("Failed to fetch ICS from ") {
        "Could not download this calendar. Check your internet connection and the calendar link."
    } else {
        error
    }
}

pub(super) fn summary(
    ui: &mut Ui,
    source: &CalendarSource,
    latest: Option<&SyncRunDiagnostics>,
    clock: Clock,
) {
    let status = source
        .last_sync_status
        .as_deref()
        .or_else(|| latest.map(|run| run.status.as_str()));
    let success = source.last_sync_at.as_deref().or_else(|| {
        latest
            .filter(|run| run.status == "success")
            .map(|run| run.finished_at.as_str())
    });
    if let Some(status) = status.filter(|s| *s != "success") {
        ui.colored_label(ui.visuals().warn_fg_color, outcome(status));
    }
    if let Some(error) = &source.last_error {
        ui.colored_label(ui.visuals().error_fg_color, error_text(error));
    }
    if let Some(time) = success {
        let label = if status == Some("success") {
            "Last synced"
        } else {
            "Last successful sync"
        };
        ui.label(format!("{label} {}", clock.local(time)));
    } else if status.is_none() {
        ui.label("No sync yet");
    } else if status == Some("success") {
        ui.label("Synced");
    }
    if let Some(time) = &source.last_push_at {
        ui.label(format!("Last sent edits {}", clock.local(time)));
    }
}

pub(super) fn details(ui: &mut Ui, runs: &[SyncRunDiagnostics], clock: Clock) {
    if runs.is_empty() {
        return;
    }
    super::fields::disclosure(ui, "Sync history", |ui| {
        for (i, run) in runs.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            ui.strong(format!(
                "{}  ·  {}  ·  {}",
                outcome(&run.status),
                clock.local(&run.finished_at),
                duration(run.duration_ms.max(0) as u128)
            ));
            // A single error is explained directly below the result.
            let errors = if run.error_count == 1 && run.error_message.is_some() {
                0
            } else {
                run.error_count
            };
            if let Some(changes) = counts(&[
                (run.created_count, "added"),
                (run.updated_count, "updated"),
                (run.deleted_count, "removed"),
                (run.unchanged_count, "unchanged"),
                (run.skipped_count, "skipped"),
                (errors, "error"),
            ]) {
                ui.label(changes);
            } else if run.status == "success" && run.error_message.is_none() {
                ui.label("No changes");
            }
            if let Some(message) = &run.error_message {
                ui.label(error_text(message));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_times_use_local_clock_preferences_for_new_and_legacy_records() {
        let legacy = "2026-12-30 20:14:01";
        let offset = "2026-12-31T07:14:01.428849+11:00";
        let local = DateTime::parse_from_rfc3339(offset)
            .unwrap()
            .with_timezone(&Local);
        for (preference, format) in [("12h", "%-d %b %Y, %-I:%M %P"), ("24h", "%-d %b %Y, %H:%M")] {
            let clock = Clock::new(preference);
            assert_eq!(clock.local(offset), local.format(format).to_string());
            assert_eq!(clock.local(legacy), clock.local(offset));
            assert_eq!(clock.local("unknown"), "unknown");
        }
    }
}
