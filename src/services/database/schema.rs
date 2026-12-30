use anyhow::{Context, Result};
use rusqlite::Connection;

use super::migrations;

pub fn initialize_schema(conn: &Connection) -> Result<()> {
    create_settings_table(conn)?;
    run_settings_migrations(conn)?;
    create_custom_themes_table(conn)?;
    seed_custom_themes(conn)?;
    insert_default_settings(conn)?;
    create_events_table(conn)?;
    super::schema_countdown::create_countdown_tables(conn)?;
    super::schema_countdown::run_countdown_migrations(conn)?;
    create_event_templates_table(conn)?;
    create_categories_table(conn)?;
    create_calendar_sources_table(conn)?;
    create_google_account_table(conn)?;
    create_event_sync_map_table(conn)?;
    create_event_remote_metadata_table(conn)?;
    create_outbound_sync_operations_table(conn)?;
    super::schema_microsoft::create(conn)?;
    create_sync_conflicts_table(conn)?;
    create_calendar_sync_runs_table(conn)?;
    initialize_default_categories(conn)?;
    normalize_all_day_event_times(conn)?;
    Ok(())
}

fn create_settings_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            theme TEXT NOT NULL DEFAULT 'light',
            first_day_of_week INTEGER NOT NULL DEFAULT 0,
            time_format TEXT NOT NULL DEFAULT '12h',
            date_format TEXT NOT NULL DEFAULT 'MM/DD/YYYY',
            show_my_day INTEGER NOT NULL DEFAULT 0,
            my_day_position_right INTEGER NOT NULL DEFAULT 0,
            show_ribbon INTEGER NOT NULL DEFAULT 0,
            current_view TEXT NOT NULL DEFAULT 'Month',
            time_slot_interval INTEGER NOT NULL DEFAULT 60,
            default_event_duration INTEGER NOT NULL DEFAULT 60,
            first_day_of_work_week INTEGER NOT NULL DEFAULT 1,
            last_day_of_work_week INTEGER NOT NULL DEFAULT 5,
            default_event_start_time TEXT NOT NULL DEFAULT '08:00',
            default_card_width REAL NOT NULL DEFAULT 120.0,
            default_card_height REAL NOT NULL DEFAULT 110.0,
            show_countdown_cards INTEGER NOT NULL DEFAULT 1,
            prefer_xwayland INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )
    .context("Failed to create settings table")?;

    Ok(())
}

fn run_settings_migrations(conn: &Connection) -> Result<()> {
    migrations::ensure_column(
        conn,
        "settings",
        "time_slot_interval",
        "ALTER TABLE settings ADD COLUMN time_slot_interval INTEGER NOT NULL DEFAULT 60",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "first_day_of_work_week",
        "ALTER TABLE settings ADD COLUMN first_day_of_work_week INTEGER NOT NULL DEFAULT 1",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "last_day_of_work_week",
        "ALTER TABLE settings ADD COLUMN last_day_of_work_week INTEGER NOT NULL DEFAULT 5",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "default_event_start_time",
        "ALTER TABLE settings ADD COLUMN default_event_start_time TEXT NOT NULL DEFAULT '08:00'",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "default_card_width",
        "ALTER TABLE settings ADD COLUMN default_card_width REAL NOT NULL DEFAULT 120.0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "default_card_height",
        "ALTER TABLE settings ADD COLUMN default_card_height REAL NOT NULL DEFAULT 110.0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "auto_create_countdown_on_import",
        "ALTER TABLE settings ADD COLUMN auto_create_countdown_on_import INTEGER NOT NULL DEFAULT 0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "edit_before_import",
        "ALTER TABLE settings ADD COLUMN edit_before_import INTEGER NOT NULL DEFAULT 0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "show_sidebar",
        "ALTER TABLE settings ADD COLUMN show_sidebar INTEGER NOT NULL DEFAULT 1",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "use_system_theme",
        "ALTER TABLE settings ADD COLUMN use_system_theme INTEGER NOT NULL DEFAULT 0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "show_week_numbers",
        "ALTER TABLE settings ADD COLUMN show_week_numbers INTEGER NOT NULL DEFAULT 0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "sidebar_width",
        "ALTER TABLE settings ADD COLUMN sidebar_width REAL NOT NULL DEFAULT 180.0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "sync_startup_delay_minutes",
        "ALTER TABLE settings ADD COLUMN sync_startup_delay_minutes INTEGER NOT NULL DEFAULT 15",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "minimize_to_tray",
        "ALTER TABLE settings ADD COLUMN minimize_to_tray INTEGER NOT NULL DEFAULT 0",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "show_countdown_cards",
        "ALTER TABLE settings ADD COLUMN show_countdown_cards INTEGER NOT NULL DEFAULT 1",
    )?;

    migrations::ensure_column(
        conn,
        "settings",
        "prefer_xwayland",
        "ALTER TABLE settings ADD COLUMN prefer_xwayland INTEGER NOT NULL DEFAULT 0",
    )?;

    // Applied to new calendars, upgrades and restored backups alike.
    migrations::ensure_column(
        conn,
        "settings",
        "ui_scale_percent",
        "ALTER TABLE settings ADD COLUMN ui_scale_percent INTEGER NOT NULL DEFAULT 100",
    )?;
    migrations::ensure_column(
        conn,
        "settings",
        "countdown_scale_percent",
        "ALTER TABLE settings ADD COLUMN countdown_scale_percent INTEGER NOT NULL DEFAULT 100",
    )?;

    let had_time_slot = migrations::column_exists(conn, "settings", "time_slot_interval")?;
    let has_default_duration =
        migrations::column_exists(conn, "settings", "default_event_duration")?;

    if had_time_slot && !has_default_duration {
        conn.execute(
            "ALTER TABLE settings ADD COLUMN default_event_duration INTEGER NOT NULL DEFAULT 60",
            [],
        )
        .context("Failed to add default_event_duration column")?;

        migrations::copy_column(
            conn,
            "settings",
            "time_slot_interval",
            "default_event_duration",
        )?;
    } else if !has_default_duration {
        conn.execute(
            "ALTER TABLE settings ADD COLUMN default_event_duration INTEGER NOT NULL DEFAULT 60",
            [],
        )
        .context("Failed to add default_event_duration column")?;
    }

    Ok(())
}

fn create_custom_themes_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS custom_themes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            is_dark INTEGER NOT NULL DEFAULT 0,
            app_background TEXT NOT NULL,
            calendar_background TEXT NOT NULL,
            weekend_background TEXT NOT NULL,
            today_background TEXT NOT NULL,
            today_border TEXT NOT NULL,
            day_background TEXT NOT NULL,
            day_border TEXT NOT NULL,
            text_primary TEXT NOT NULL,
            text_secondary TEXT NOT NULL,
            header_background TEXT,
            header_text TEXT,
            event_default TEXT,
            event_work TEXT,
            event_personal TEXT,
            event_holiday TEXT,
            event_birthday TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )
    .context("Failed to create custom_themes table")?;

    // Migration for header colors
    migrations::ensure_column(
        conn,
        "custom_themes",
        "header_background",
        "ALTER TABLE custom_themes ADD COLUMN header_background TEXT",
    )?;
    migrations::ensure_column(
        conn,
        "custom_themes",
        "header_text",
        "ALTER TABLE custom_themes ADD COLUMN header_text TEXT",
    )?;
    migrations::ensure_column(
        conn,
        "custom_themes",
        "event_default",
        "ALTER TABLE custom_themes ADD COLUMN event_default TEXT",
    )?;
    migrations::ensure_column(
        conn,
        "custom_themes",
        "event_work",
        "ALTER TABLE custom_themes ADD COLUMN event_work TEXT",
    )?;
    migrations::ensure_column(
        conn,
        "custom_themes",
        "event_personal",
        "ALTER TABLE custom_themes ADD COLUMN event_personal TEXT",
    )?;
    migrations::ensure_column(
        conn,
        "custom_themes",
        "event_holiday",
        "ALTER TABLE custom_themes ADD COLUMN event_holiday TEXT",
    )?;
    migrations::ensure_column(
        conn,
        "custom_themes",
        "event_birthday",
        "ALTER TABLE custom_themes ADD COLUMN event_birthday TEXT",
    )?;

    Ok(())
}

fn seed_custom_themes(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO custom_themes (name, is_dark, app_background, calendar_background,
            weekend_background, today_background, today_border, day_background, day_border,
            text_primary, text_secondary)
         VALUES ('Light', 0, '0.98,0.98,0.98', '1.0,1.0,1.0', '0.96,0.96,0.96',
                 '0.85,0.92,1.0', '0.3,0.5,0.9', '1.0,1.0,1.0', '0.85,0.85,0.85',
                 '0.1,0.1,0.1', '0.4,0.4,0.4')",
        [],
    )
    .context("Failed to insert light theme")?;

    conn.execute(
        "INSERT OR IGNORE INTO custom_themes (name, is_dark, app_background, calendar_background,
            weekend_background, today_background, today_border, day_background, day_border,
            text_primary, text_secondary)
         VALUES ('Dark', 1, '0.12,0.12,0.12', '0.15,0.15,0.15', '0.18,0.18,0.18',
                 '0.2,0.3,0.5', '0.4,0.6,1.0', '0.15,0.15,0.15', '0.3,0.3,0.3',
                 '0.95,0.95,0.95', '0.7,0.7,0.7')",
        [],
    )
    .context("Failed to insert dark theme")?;

    Ok(())
}

fn insert_default_settings(conn: &Connection) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO settings (
            id, theme, first_day_of_week, time_format, date_format,
            show_my_day, my_day_position_right, show_ribbon, current_view,
            default_event_duration, first_day_of_work_week, last_day_of_work_week,
            default_event_start_time, default_card_width, default_card_height,
            sync_startup_delay_minutes, show_countdown_cards
        )
        VALUES (1, 'light', 0, '12h', 'MM/DD/YYYY', 0, 0, 0, 'Month', 60, 1, 5, '08:00', 120.0, 110.0, 15, 1)",
        [],
    )
    .context("Failed to insert default settings")?;

    Ok(())
}

fn create_events_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            title TEXT NOT NULL,
            description TEXT,
            location TEXT,
            start_datetime TEXT NOT NULL,
            end_datetime TEXT NOT NULL,
            is_all_day INTEGER NOT NULL DEFAULT 0,
            category TEXT,
            color TEXT,
            recurrence_rule TEXT,
            recurrence_exceptions TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )
    .context("Failed to create events table")?;

    Ok(())
}

fn create_event_templates_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS event_templates (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            title TEXT NOT NULL,
            description TEXT,
            location TEXT,
            duration_minutes INTEGER NOT NULL DEFAULT 60,
            all_day INTEGER NOT NULL DEFAULT 0,
            category TEXT,
            color TEXT,
            recurrence_rule TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )
    .context("Failed to create event_templates table")?;

    Ok(())
}

fn create_categories_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS categories (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            color TEXT NOT NULL,
            icon TEXT,
            is_system INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )
    .context("Failed to create categories table")?;

    Ok(())
}

fn create_calendar_sources_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS calendar_sources (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            source_type TEXT NOT NULL DEFAULT 'google_ics',
            ics_url TEXT NOT NULL,
            enabled INTEGER NOT NULL DEFAULT 1,
            poll_interval_minutes INTEGER NOT NULL DEFAULT 15 CHECK (poll_interval_minutes > 0),
            sync_past_days INTEGER NOT NULL DEFAULT 90 CHECK (sync_past_days >= 0),
            sync_future_days INTEGER NOT NULL DEFAULT 365 CHECK (sync_future_days > 0),
            sync_capability TEXT NOT NULL DEFAULT 'read_only',
            api_sync_token TEXT,
            last_push_at TEXT,
            last_sync_at TEXT,
            last_sync_status TEXT,
            last_error TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(name)
        )",
        [],
    )
    .context("Failed to create calendar_sources table")?;

    migrations::ensure_column(
        conn,
        "calendar_sources",
        "sync_past_days",
        "ALTER TABLE calendar_sources ADD COLUMN sync_past_days INTEGER NOT NULL DEFAULT 90",
    )?;

    migrations::ensure_column(
        conn,
        "calendar_sources",
        "sync_future_days",
        "ALTER TABLE calendar_sources ADD COLUMN sync_future_days INTEGER NOT NULL DEFAULT 365",
    )?;

    migrations::ensure_column(
        conn,
        "calendar_sources",
        "sync_capability",
        "ALTER TABLE calendar_sources ADD COLUMN sync_capability TEXT NOT NULL DEFAULT 'read_only'",
    )?;

    migrations::ensure_column(
        conn,
        "calendar_sources",
        "api_sync_token",
        "ALTER TABLE calendar_sources ADD COLUMN api_sync_token TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "calendar_sources",
        "last_push_at",
        "ALTER TABLE calendar_sources ADD COLUMN last_push_at TEXT",
    )?;

    Ok(())
}

fn create_event_sync_map_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS event_sync_map (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_id INTEGER NOT NULL,
            external_uid TEXT NOT NULL,
            local_event_id INTEGER NOT NULL,
            external_last_modified TEXT,
            external_etag_hash TEXT,
            last_seen_at TEXT,
            first_missing_at TEXT,
            purge_after_at TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(source_id, external_uid),
            FOREIGN KEY (source_id) REFERENCES calendar_sources(id) ON DELETE CASCADE,
            FOREIGN KEY (local_event_id) REFERENCES events(id) ON DELETE CASCADE
        )",
        [],
    )
    .context("Failed to create event_sync_map table")?;

    migrations::ensure_column(
        conn,
        "event_sync_map",
        "first_missing_at",
        "ALTER TABLE event_sync_map ADD COLUMN first_missing_at TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "event_sync_map",
        "purge_after_at",
        "ALTER TABLE event_sync_map ADD COLUMN purge_after_at TEXT",
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_event_sync_map_source_id ON event_sync_map(source_id)",
        [],
    )
    .context("Failed to create event_sync_map source index")?;

    Ok(())
}

fn create_google_account_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS google_account (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            oauth_client_id TEXT,
            account_email TEXT,
            access_token TEXT,
            refresh_token TEXT,
            token_type TEXT,
            scope TEXT,
            expires_at TEXT,
            last_error TEXT,
            connected_at TEXT,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        )",
        [],
    )
    .context("Failed to create google_account table")?;

    migrations::ensure_column(
        conn,
        "google_account",
        "credential_ref",
        "ALTER TABLE google_account ADD COLUMN credential_ref TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "oauth_client_id",
        "ALTER TABLE google_account ADD COLUMN oauth_client_id TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "account_email",
        "ALTER TABLE google_account ADD COLUMN account_email TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "access_token",
        "ALTER TABLE google_account ADD COLUMN access_token TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "refresh_token",
        "ALTER TABLE google_account ADD COLUMN refresh_token TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "token_type",
        "ALTER TABLE google_account ADD COLUMN token_type TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "scope",
        "ALTER TABLE google_account ADD COLUMN scope TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "expires_at",
        "ALTER TABLE google_account ADD COLUMN expires_at TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "last_error",
        "ALTER TABLE google_account ADD COLUMN last_error TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "connected_at",
        "ALTER TABLE google_account ADD COLUMN connected_at TEXT",
    )?;

    migrations::ensure_column(
        conn,
        "google_account",
        "updated_at",
        "ALTER TABLE google_account ADD COLUMN updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP",
    )?;

    Ok(())
}

fn create_calendar_sync_runs_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS calendar_sync_runs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_id INTEGER NOT NULL,
            started_at TEXT NOT NULL,
            finished_at TEXT NOT NULL,
            status TEXT NOT NULL,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            created_count INTEGER NOT NULL DEFAULT 0,
            updated_count INTEGER NOT NULL DEFAULT 0,
            deleted_count INTEGER NOT NULL DEFAULT 0,
            unchanged_count INTEGER NOT NULL DEFAULT 0,
            skipped_count INTEGER NOT NULL DEFAULT 0,
            error_count INTEGER NOT NULL DEFAULT 0,
            error_message TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (source_id) REFERENCES calendar_sources(id) ON DELETE CASCADE
        )",
        [],
    )
    .context("Failed to create calendar_sync_runs table")?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_calendar_sync_runs_source_id ON calendar_sync_runs(source_id)",
        [],
    )
    .context("Failed to create calendar_sync_runs source index")?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_calendar_sync_runs_started_at ON calendar_sync_runs(started_at)",
        [],
    )
    .context("Failed to create calendar_sync_runs started_at index")?;

    Ok(())
}

fn create_event_remote_metadata_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS event_remote_metadata (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_id INTEGER NOT NULL,
            external_uid TEXT NOT NULL,
            remote_event_id TEXT,
            remote_etag TEXT,
            remote_payload_hash TEXT,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(source_id, external_uid),
            FOREIGN KEY (source_id) REFERENCES calendar_sources(id) ON DELETE CASCADE
        )",
        [],
    )
    .context("Failed to create event_remote_metadata table")?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_event_remote_metadata_source_id ON event_remote_metadata(source_id)",
        [],
    )
    .context("Failed to create event_remote_metadata source index")?;

    // Provider exceptions can arrive before the series and need to survive
    // subsequent refreshes of the master without editing its local EXDATEs.
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_event_remote_identity
            ON event_remote_metadata(source_id, remote_event_id);
         CREATE TABLE IF NOT EXISTS google_occurrence_overrides (
            source_id INTEGER NOT NULL REFERENCES calendar_sources(id) ON DELETE CASCADE,
            parent_remote_id TEXT NOT NULL,
            original_start TEXT NOT NULL,
            PRIMARY KEY (source_id, parent_remote_id, original_start)
         ) WITHOUT ROWID;",
    )
    .context("Failed to initialise Google occurrence tracking")?;

    Ok(())
}

fn create_outbound_sync_operations_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS outbound_sync_operations (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_id INTEGER NOT NULL,
            local_event_id INTEGER,
            external_uid TEXT NOT NULL,
            operation_type TEXT NOT NULL,
            payload_json TEXT,
            status TEXT NOT NULL DEFAULT 'pending',
            attempt_count INTEGER NOT NULL DEFAULT 0,
            next_retry_at TEXT,
            last_error TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(source_id, external_uid),
            FOREIGN KEY (source_id) REFERENCES calendar_sources(id) ON DELETE CASCADE,
            FOREIGN KEY (local_event_id) REFERENCES events(id) ON DELETE SET NULL
        )",
        [],
    )
    .context("Failed to create outbound_sync_operations table")?;

    // Existing queues can contain processing rows from an interrupted run.
    migrations::ensure_column(
        conn,
        "outbound_sync_operations",
        "claim_token",
        "ALTER TABLE outbound_sync_operations ADD COLUMN claim_token TEXT",
    )?;
    migrations::ensure_column(
        conn,
        "outbound_sync_operations",
        "claim_until",
        "ALTER TABLE outbound_sync_operations ADD COLUMN claim_until INTEGER",
    )?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_outbound_sync_operations_source_status
         ON outbound_sync_operations(source_id, status)",
        [],
    )
    .context("Failed to create outbound sync source/status index")?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_outbound_sync_operations_next_retry_at
         ON outbound_sync_operations(next_retry_at)",
        [],
    )
    .context("Failed to create outbound sync next_retry index")?;

    Ok(())
}

fn create_sync_conflicts_table(conn: &Connection) -> Result<()> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS sync_conflicts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source_id INTEGER NOT NULL,
            local_event_id INTEGER,
            external_uid TEXT NOT NULL,
            outbound_operation_id INTEGER,
            local_operation_type TEXT,
            remote_change_type TEXT NOT NULL,
            reason TEXT NOT NULL,
            resolution TEXT,
            status TEXT NOT NULL DEFAULT 'open',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            resolved_at TEXT,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY (source_id) REFERENCES calendar_sources(id) ON DELETE CASCADE,
            FOREIGN KEY (local_event_id) REFERENCES events(id) ON DELETE SET NULL,
            FOREIGN KEY (outbound_operation_id) REFERENCES outbound_sync_operations(id) ON DELETE SET NULL
        )",
        [],
    )
    .context("Failed to create sync_conflicts table")?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_sync_conflicts_source_status
         ON sync_conflicts(source_id, status)",
        [],
    )
    .context("Failed to create sync conflicts source/status index")?;

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_sync_conflicts_identity_open
         ON sync_conflicts(source_id, external_uid, status)",
        [],
    )
    .context("Failed to create sync conflicts identity index")?;

    Ok(())
}

fn initialize_default_categories(conn: &Connection) -> Result<()> {
    use crate::services::category::CategoryService;

    let service = CategoryService::new(conn);
    service.initialize_defaults()?;

    Ok(())
}

/// One-shot migration: normalise all-day events so start/end times are midnight
/// and the end date uses the iCal exclusive-end convention (one day past the last
/// visible day).  Events that already have midnight times are left untouched.
fn normalize_all_day_event_times(conn: &Connection) -> Result<()> {
    use chrono::{DateTime, Local, NaiveTime};

    let midnight = NaiveTime::from_hms_opt(0, 0, 0).unwrap();

    let mut stmt = conn
        .prepare(
            "SELECT id, start_datetime, end_datetime
             FROM events
             WHERE is_all_day = 1",
        )
        .context("Failed to query all-day events for normalisation")?;

    let rows: Vec<(i64, String, String)> = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .context("Failed to read all-day event rows")?
        .filter_map(|r| r.ok())
        .collect();

    let mut update_stmt = conn
        .prepare(
            "UPDATE events SET start_datetime = ?1, end_datetime = ?2
             WHERE id = ?3",
        )
        .context("Failed to prepare all-day event update")?;

    for (id, start_str, end_str) in &rows {
        let Ok(start_dt) = DateTime::parse_from_rfc3339(start_str) else {
            continue;
        };
        let Ok(end_dt) = DateTime::parse_from_rfc3339(end_str) else {
            continue;
        };

        // All-day values are calendar dates in their stored offset. Converting
        // them to instants in the current zone would shift the dates and cause
        // repeated migrations when the user travels.
        if start_dt.time() == midnight && end_dt.time() == midnight {
            continue;
        }

        // Only a legacy non-midnight end represents an inclusive last day.
        let end_date = if end_dt.time() == midnight && end_dt.date_naive() > start_dt.date_naive() {
            end_dt.date_naive()
        } else {
            end_dt
                .date_naive()
                .succ_opt()
                .context("Invalid all-day end date")?
        };
        let to_midnight =
            |date: chrono::NaiveDate| date.and_time(midnight).and_local_timezone(Local).earliest();
        let (Some(new_start), Some(new_end)) =
            (to_midnight(start_dt.date_naive()), to_midnight(end_date))
        else {
            // Leave the original intact where the zone has no local midnight.
            continue;
        };

        update_stmt
            .execute(rusqlite::params![
                new_start.to_rfc3339(),
                new_end.to_rfc3339(),
                id,
            ])
            .with_context(|| format!("Failed to normalise all-day event id={}", id))?;

        log::info!(
            "Normalised all-day event id={}: start {} → {}, end {} → {}",
            id,
            start_str,
            new_start.to_rfc3339(),
            end_str,
            new_end.to_rfc3339()
        );
    }

    Ok(())
}
