//! Additive migration. Google connections, mappings and pending writes keep
//! their original ids. Each Microsoft sign-in owns one primary calendar.
use anyhow::Result;
use rusqlite::Connection;

pub(super) fn create(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS microsoft_accounts (
            source_id INTEGER PRIMARY KEY REFERENCES calendar_sources(id) ON DELETE RESTRICT,
            tenant_id TEXT NOT NULL,
            client_id TEXT NOT NULL,
            subject TEXT NOT NULL,
            calendar_id TEXT NOT NULL,
            address TEXT NOT NULL,
            credential_ref TEXT UNIQUE CHECK(credential_ref GLOB 'microsoft:*'),
            UNIQUE (tenant_id, client_id, subject)
        );

        CREATE TABLE IF NOT EXISTS microsoft_changes (
            transaction_id TEXT PRIMARY KEY NOT NULL,
            source_id INTEGER NOT NULL REFERENCES microsoft_accounts(source_id) ON DELETE RESTRICT,
            external_uid TEXT NOT NULL,
            local_event_id INTEGER NOT NULL UNIQUE REFERENCES events(id) ON DELETE RESTRICT,
            action TEXT NOT NULL CHECK(action IN ('create','update','delete')),
            expected_tag TEXT,
            original TEXT,
            attempted INTEGER NOT NULL DEFAULT 0,
            review INTEGER NOT NULL DEFAULT 0,
            UNIQUE(source_id,external_uid),
            CHECK((action='create') = (expected_tag IS NULL)),
            CHECK((action='update') = (original IS NOT NULL))
        );

        CREATE VIEW IF NOT EXISTS microsoft_editable_events AS
        SELECT m.local_event_id, m.source_id, m.external_uid, m.external_etag_hash
        FROM event_sync_map m
        JOIN calendar_sources c ON c.id=m.source_id
        JOIN microsoft_accounts a ON a.source_id=c.id
        WHERE c.source_type='microsoft_graph' AND c.enabled=1 AND c.sync_capability='read_write'
          AND a.credential_ref IS NOT NULL AND m.first_missing_at IS NULL
          AND m.external_etag_hash IS NOT NULL
          AND NOT EXISTS (SELECT 1 FROM microsoft_changes p WHERE p.local_event_id=m.local_event_id);

        CREATE TRIGGER IF NOT EXISTS microsoft_source_insert
        BEFORE INSERT ON calendar_sources WHEN NEW.source_type='microsoft_graph'
        AND (NEW.sync_capability<>'read_only' OR NEW.ics_url<>'' OR NEW.api_sync_token IS NOT NULL)
        BEGIN SELECT RAISE(ABORT, 'Invalid Outlook source'); END;

        DROP TRIGGER IF EXISTS calendar_source_provider_guard;
        CREATE TRIGGER calendar_source_provider_guard
        BEFORE UPDATE OF source_type, sync_capability, ics_url, api_sync_token ON calendar_sources
        WHEN OLD.source_type<>NEW.source_type OR (NEW.source_type='microsoft_graph'
        AND (NEW.ics_url<>'' OR NEW.api_sync_token IS NOT NULL
          OR NEW.sync_capability NOT IN ('read_only','read_write')
          OR (NEW.sync_capability='read_write' AND OLD.sync_capability<>'read_write'
              AND (NEW.enabled=0 OR NOT EXISTS (SELECT 1 FROM microsoft_accounts
                   WHERE source_id=NEW.id AND credential_ref IS NOT NULL)))))
        BEGIN SELECT RAISE(ABORT, 'Cannot change calendar provider or Outlook permissions'); END;

        CREATE TRIGGER IF NOT EXISTS microsoft_enable_guard
        BEFORE UPDATE OF enabled ON calendar_sources
        WHEN NEW.source_type='microsoft_graph' AND NEW.enabled=1
        AND NOT EXISTS (SELECT 1 FROM microsoft_accounts
                        WHERE source_id=NEW.id AND credential_ref IS NOT NULL)
        BEGIN SELECT RAISE(ABORT, 'Reconnect Outlook before enabling sync'); END;

        CREATE TRIGGER IF NOT EXISTS microsoft_account_provider_guard
        BEFORE INSERT ON microsoft_accounts
        WHEN NOT EXISTS (SELECT 1 FROM calendar_sources
                         WHERE id=NEW.source_id AND source_type='microsoft_graph')
        BEGIN SELECT RAISE(ABORT, 'Outlook source required'); END;

        CREATE TRIGGER IF NOT EXISTS microsoft_account_identity_guard
        BEFORE UPDATE OF source_id, tenant_id, client_id, subject, calendar_id ON microsoft_accounts
        BEGIN SELECT RAISE(ABORT, 'Cannot reassign an Outlook calendar'); END;

        CREATE TRIGGER IF NOT EXISTS microsoft_grant_changed
        AFTER UPDATE OF credential_ref ON microsoft_accounts
        WHEN OLD.credential_ref IS NOT NEW.credential_ref
        BEGIN
            UPDATE calendar_sources SET enabled=0, sync_capability='read_only' WHERE id=NEW.source_id;
            UPDATE event_sync_map SET external_etag_hash=NULL WHERE source_id=NEW.source_id;
        END;

        CREATE TRIGGER IF NOT EXISTS microsoft_outbound_guard
        BEFORE INSERT ON outbound_sync_operations
        WHEN EXISTS (SELECT 1 FROM calendar_sources
                     WHERE id=NEW.source_id AND source_type='microsoft_graph')
        BEGIN SELECT RAISE(ABORT, 'Google queue cannot accept Outlook changes'); END;",
    )?;
    Ok(())
}
