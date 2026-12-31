#![allow(dead_code)]

use anyhow::{anyhow, Context, Result};
use chrono::Local;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};

use crate::models::calendar_source::{SYNC_CAPABILITY_READ_ONLY, SYNC_CAPABILITY_READ_WRITE};
use crate::models::event_sync_map::EventSyncMap;

pub struct EventSyncMapService<'a> {
    conn: &'a Connection,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteEventMetadata {
    pub source_id: i64,
    pub external_uid: String,
    pub remote_event_id: Option<String>,
    pub remote_etag: Option<String>,
    pub remote_payload_hash: Option<String>,
}

impl<'a> EventSyncMapService<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn create(&self, mut mapping: EventSyncMap) -> Result<EventSyncMap> {
        mapping.validate().map_err(|err| anyhow!(err))?;

        let now = Local::now().to_rfc3339();
        self.conn
            .execute(
                "INSERT INTO event_sync_map (
                    source_id, external_uid, local_event_id,
                    external_last_modified, external_etag_hash,
                    last_seen_at, first_missing_at, purge_after_at,
                    created_at, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    mapping.source_id,
                    mapping.external_uid,
                    mapping.local_event_id,
                    mapping.external_last_modified,
                    mapping.external_etag_hash,
                    mapping.last_seen_at,
                    mapping.first_missing_at,
                    mapping.purge_after_at,
                    now,
                    now,
                ],
            )
            .context("Failed to insert event sync map row")?;

        mapping.id = Some(self.conn.last_insert_rowid());
        Ok(mapping)
    }

    pub fn get_by_source_and_uid(
        &self,
        source_id: i64,
        external_uid: &str,
    ) -> Result<Option<EventSyncMap>> {
        let result = self.conn.query_row(
            "SELECT id, source_id, external_uid, local_event_id,
                    external_last_modified, external_etag_hash, last_seen_at,
                    first_missing_at, purge_after_at
             FROM event_sync_map
             WHERE source_id = ?1 AND external_uid = ?2",
            params![source_id, external_uid],
            Self::row_to_mapping,
        );

        match result {
            Ok(mapping) => Ok(Some(mapping)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err).context("Failed to fetch event sync map row"),
        }
    }

    pub fn touch_last_seen(&self, source_id: i64, external_uid: &str) -> Result<()> {
        let rows_affected = self
            .conn
            .execute(
                "UPDATE event_sync_map
                 SET last_seen_at = ?1,
                     first_missing_at = NULL,
                     purge_after_at = NULL,
                     updated_at = ?2
                 WHERE source_id = ?3 AND external_uid = ?4",
                params![
                    Local::now().to_rfc3339(),
                    Local::now().to_rfc3339(),
                    source_id,
                    external_uid,
                ],
            )
            .context("Failed to update event sync map last_seen_at")?;

        if rows_affected == 0 {
            return Err(anyhow!(
                "Event sync map row not found for source_id={} external_uid={}",
                source_id,
                external_uid
            ));
        }

        Ok(())
    }

    pub fn update_mapping_state(
        &self,
        source_id: i64,
        external_uid: &str,
        local_event_id: i64,
        external_last_modified: Option<&str>,
        external_etag_hash: Option<&str>,
    ) -> Result<()> {
        let rows_affected = self
            .conn
            .execute(
                "UPDATE event_sync_map
                 SET local_event_id = ?1,
                     external_last_modified = ?2,
                     external_etag_hash = ?3,
                     last_seen_at = ?4,
                     first_missing_at = NULL,
                     purge_after_at = NULL,
                     updated_at = ?5
                 WHERE source_id = ?6 AND external_uid = ?7",
                params![
                    local_event_id,
                    external_last_modified,
                    external_etag_hash,
                    Local::now().to_rfc3339(),
                    Local::now().to_rfc3339(),
                    source_id,
                    external_uid,
                ],
            )
            .context("Failed to update event sync map state")?;

        if rows_affected == 0 {
            return Err(anyhow!(
                "Event sync map row not found for source_id={} external_uid={}",
                source_id,
                external_uid
            ));
        }

        Ok(())
    }

    pub fn list_by_source_id(&self, source_id: i64) -> Result<Vec<EventSyncMap>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, source_id, external_uid, local_event_id,
                           external_last_modified, external_etag_hash, last_seen_at,
                           first_missing_at, purge_after_at
                 FROM event_sync_map
                 WHERE source_id = ?1",
            )
            .context("Failed to prepare event_sync_map list query")?;

        let rows = stmt.query_map([source_id], Self::row_to_mapping)?;
        rows.collect::<Result<Vec<_>, _>>()
            .context("Failed to list event sync map rows by source")
    }

    pub fn is_synced_local_event(&self, local_event_id: i64) -> Result<bool> {
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM event_sync_map WHERE local_event_id = ?1",
                [local_event_id],
                |row| row.get(0),
            )
            .context("Failed to check synced status for local event")?;

        Ok(count > 0)
    }

    pub fn sync_capability_for_local_event(&self, local_event_id: i64) -> Result<Option<String>> {
        let result = self.conn.query_row(
            "SELECT CASE WHEN cs.source_type='microsoft_graph' AND esm.local_event_id NOT IN
                     (SELECT local_event_id FROM microsoft_editable_events) THEN 'read_only'
                     ELSE cs.sync_capability END
             FROM event_sync_map esm
             JOIN calendar_sources cs ON cs.id = esm.source_id
             WHERE esm.local_event_id = ?1
             ORDER BY esm.id DESC
             LIMIT 1",
            [local_event_id],
            |row| row.get::<_, String>(0),
        );

        match result {
            Ok(capability) => Ok(Some(capability)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err).context("Failed to fetch sync capability for local event"),
        }
    }

    pub fn is_read_only_synced_local_event(&self, local_event_id: i64) -> Result<bool> {
        Ok(matches!(
            self.sync_capability_for_local_event(local_event_id)?
                .as_deref(),
            Some(SYNC_CAPABILITY_READ_ONLY)
        ))
    }

    pub fn is_writable_synced_local_event(&self, local_event_id: i64) -> Result<bool> {
        Ok(matches!(
            self.sync_capability_for_local_event(local_event_id)?
                .as_deref(),
            Some(SYNC_CAPABILITY_READ_WRITE)
        ))
    }

    pub fn get_source_name_for_local_event(&self, local_event_id: i64) -> Result<Option<String>> {
        let result = self.conn.query_row(
            "SELECT cs.name
             FROM event_sync_map esm
             JOIN calendar_sources cs ON cs.id = esm.source_id
             WHERE esm.local_event_id = ?1
             ORDER BY esm.id DESC
             LIMIT 1",
            [local_event_id],
            |row| row.get::<_, String>(0),
        );

        match result {
            Ok(name) => Ok(Some(name)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err).context("Failed to fetch source name for local event"),
        }
    }

    /// Read the newest source name per requested event, as for a single event,
    /// in one pass even when a search matches thousands of appointments.
    pub(crate) fn source_names_for_events(
        &self,
        requested: &HashSet<i64>,
    ) -> Result<HashMap<i64, String>> {
        let mut names = HashMap::new();
        if requested.is_empty() {
            return Ok(names);
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT esm.local_event_id, cs.name FROM event_sync_map esm
             JOIN calendar_sources cs ON cs.id = esm.source_id ORDER BY esm.id DESC",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let id = row.get(0)?;
            if requested.contains(&id) {
                if let std::collections::hash_map::Entry::Vacant(entry) = names.entry(id) {
                    entry.insert(row.get(1)?);
                }
                if names.len() == requested.len() {
                    break;
                }
            }
        }
        Ok(names)
    }

    pub fn list_synced_local_event_ids(&self) -> Result<HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT local_event_id FROM event_sync_map")
            .context("Failed to prepare synced local event ids query")?;

        let rows = stmt
            .query_map([], |row| row.get::<_, i64>(0))
            .context("Failed to execute synced local event ids query")?;

        let ids = rows
            .collect::<Result<Vec<_>, _>>()
            .context("Failed to collect synced local event ids")?;

        Ok(ids.into_iter().collect())
    }

    pub fn list_synced_local_event_ids_for_enabled_sources(&self) -> Result<HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT esm.local_event_id
                 FROM event_sync_map esm
                 JOIN calendar_sources cs ON cs.id = esm.source_id
                 WHERE cs.enabled = 1",
            )
            .context("Failed to prepare synced local event ids query for enabled sources")?;

        let rows = stmt
            .query_map([], |row| row.get::<_, i64>(0))
            .context("Failed to execute synced local event ids query for enabled sources")?;

        let ids = rows
            .collect::<Result<Vec<_>, _>>()
            .context("Failed to collect synced local event ids for enabled sources")?;

        Ok(ids.into_iter().collect())
    }

    /// Pausing or disconnecting a provider does not turn cached events
    /// into editable local events. Match the user-edit guard in EventService.
    pub(crate) fn list_non_editable_event_ids(&self) -> Result<HashSet<i64>> {
        let mut query = self.conn.prepare(
            "SELECT esm.local_event_id FROM event_sync_map esm
             JOIN calendar_sources cs ON cs.id = esm.source_id
             WHERE cs.enabled=0 OR cs.sync_capability<>?1 OR (cs.source_type<>'google_ics'
                AND esm.local_event_id NOT IN (SELECT local_event_id FROM microsoft_editable_events))",
        )?;
        let rows = query.query_map([SYNC_CAPABILITY_READ_WRITE], |row| row.get(0))?;
        rows.collect::<rusqlite::Result<_>>()
            .context("Failed to load non-editable event IDs")
    }

    pub fn list_read_only_synced_local_event_ids_for_enabled_sources(
        &self,
    ) -> Result<HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT esm.local_event_id
                 FROM event_sync_map esm
                 JOIN calendar_sources cs ON cs.id = esm.source_id
                 WHERE cs.enabled = 1 AND (cs.sync_capability = ?1 OR
                 (cs.source_type='microsoft_graph' AND esm.local_event_id NOT IN
                    (SELECT local_event_id FROM microsoft_editable_events)))",
            )
            .context("Failed to prepare read-only synced local event ids query")?;

        let rows = stmt
            .query_map([SYNC_CAPABILITY_READ_ONLY], |row| row.get::<_, i64>(0))
            .context("Failed to execute read-only synced local event ids query")?;

        let ids = rows
            .collect::<Result<Vec<_>, _>>()
            .context("Failed to collect read-only synced local event ids")?;

        Ok(ids.into_iter().collect())
    }

    pub fn list_synced_local_event_ids_for_enabled_source(
        &self,
        source_id: i64,
    ) -> Result<HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT esm.local_event_id
                 FROM event_sync_map esm
                 JOIN calendar_sources cs ON cs.id = esm.source_id
                 WHERE cs.enabled = 1 AND esm.source_id = ?1",
            )
            .context("Failed to prepare synced local event ids query for enabled source")?;

        let rows = stmt
            .query_map([source_id], |row| row.get::<_, i64>(0))
            .context("Failed to execute synced local event ids query for enabled source")?;

        let ids = rows
            .collect::<Result<Vec<_>, _>>()
            .context("Failed to collect synced local event ids for enabled source")?;

        Ok(ids.into_iter().collect())
    }

    pub fn list_read_only_synced_local_event_ids_for_enabled_source(
        &self,
        source_id: i64,
    ) -> Result<HashSet<i64>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT DISTINCT esm.local_event_id
                 FROM event_sync_map esm
                 JOIN calendar_sources cs ON cs.id = esm.source_id
                 WHERE cs.enabled = 1
                   AND esm.source_id = ?1
                   AND (cs.sync_capability = ?2 OR
                     (cs.source_type='microsoft_graph' AND esm.local_event_id NOT IN
                        (SELECT local_event_id FROM microsoft_editable_events)))",
            )
            .context(
                "Failed to prepare read-only synced local event ids query for enabled source",
            )?;

        let rows = stmt
            .query_map(params![source_id, SYNC_CAPABILITY_READ_ONLY], |row| {
                row.get::<_, i64>(0)
            })
            .context(
                "Failed to execute read-only synced local event ids query for enabled source",
            )?;

        let ids = rows
            .collect::<Result<Vec<_>, _>>()
            .context("Failed to collect read-only synced local event ids for enabled source")?;

        Ok(ids.into_iter().collect())
    }

    pub fn delete_by_source_and_uid(&self, source_id: i64, external_uid: &str) -> Result<()> {
        let rows_affected = self
            .conn
            .execute(
                "DELETE FROM event_sync_map WHERE source_id = ?1 AND external_uid = ?2",
                params![source_id, external_uid],
            )
            .context("Failed to delete event sync map row")?;

        if rows_affected == 0 {
            return Err(anyhow!(
                "Event sync map row not found for source_id={} external_uid={}",
                source_id,
                external_uid
            ));
        }

        Ok(())
    }

    pub fn mark_missing(
        &self,
        source_id: i64,
        external_uid: &str,
        first_missing_at: &str,
        purge_after_at: &str,
    ) -> Result<()> {
        let rows_affected = self
            .conn
            .execute(
                "UPDATE event_sync_map
                 SET first_missing_at = COALESCE(first_missing_at, ?1),
                     purge_after_at = COALESCE(purge_after_at, ?2),
                     updated_at = ?3
                 WHERE source_id = ?4 AND external_uid = ?5",
                params![
                    first_missing_at,
                    purge_after_at,
                    Local::now().to_rfc3339(),
                    source_id,
                    external_uid,
                ],
            )
            .context("Failed to mark event sync map row as missing")?;

        if rows_affected == 0 {
            return Err(anyhow!(
                "Event sync map row not found for source_id={} external_uid={} when marking missing",
                source_id,
                external_uid
            ));
        }

        Ok(())
    }

    pub fn upsert_remote_metadata(&self, metadata: &RemoteEventMetadata) -> Result<()> {
        self.conn
            .execute(
                "INSERT INTO event_remote_metadata (
                    source_id, external_uid, remote_event_id, remote_etag, remote_payload_hash, updated_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(source_id, external_uid) DO UPDATE SET
                   remote_event_id = excluded.remote_event_id,
                   remote_etag = excluded.remote_etag,
                   remote_payload_hash = excluded.remote_payload_hash,
                   updated_at = excluded.updated_at",
                params![
                    metadata.source_id,
                    metadata.external_uid,
                    metadata.remote_event_id,
                    metadata.remote_etag,
                    metadata.remote_payload_hash,
                    Local::now().to_rfc3339(),
                ],
            )
            .context("Failed to upsert remote event metadata")?;

        Ok(())
    }

    pub fn get_remote_metadata(
        &self,
        source_id: i64,
        external_uid: &str,
    ) -> Result<Option<RemoteEventMetadata>> {
        let result = self.conn.query_row(
            "SELECT source_id, external_uid, remote_event_id, remote_etag, remote_payload_hash
             FROM event_remote_metadata
             WHERE source_id = ?1 AND external_uid = ?2",
            params![source_id, external_uid],
            |row| {
                Ok(RemoteEventMetadata {
                    source_id: row.get(0)?,
                    external_uid: row.get(1)?,
                    remote_event_id: row.get(2)?,
                    remote_etag: row.get(3)?,
                    remote_payload_hash: row.get(4)?,
                })
            },
        );

        match result {
            Ok(metadata) => Ok(Some(metadata)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err).context("Failed to fetch remote event metadata"),
        }
    }

    pub fn delete_remote_metadata(&self, source_id: i64, external_uid: &str) -> Result<()> {
        self.conn
            .execute(
                "DELETE FROM event_remote_metadata WHERE source_id = ?1 AND external_uid = ?2",
                params![source_id, external_uid],
            )
            .context("Failed to delete remote event metadata")?;

        Ok(())
    }

    fn row_to_mapping(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventSyncMap> {
        Ok(EventSyncMap {
            id: Some(row.get(0)?),
            source_id: row.get(1)?,
            external_uid: row.get(2)?,
            local_event_id: row.get(3)?,
            external_last_modified: row.get(4)?,
            external_etag_hash: row.get(5)?,
            last_seen_at: row.get(6)?,
            first_missing_at: row.get(7)?,
            purge_after_at: row.get(8)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{EventSyncMapService, RemoteEventMetadata};
    use crate::models::calendar_source::{SYNC_CAPABILITY_READ_ONLY, SYNC_CAPABILITY_READ_WRITE};
    use crate::models::event_sync_map::EventSyncMap;
    use crate::services::database::Database;
    use rusqlite::{params, Connection};

    fn create_source(conn: &Connection) -> i64 {
        create_source_named(conn, "Test Source")
    }

    fn create_source_named(conn: &Connection, name: &str) -> i64 {
        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes)
             VALUES (?1, ?2, ?3, 1, 15)",
            params![
                name,
                "google_ics",
                "https://calendar.google.com/calendar/ical/test%40gmail.com/private-token/basic.ics"
            ],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    fn create_event(conn: &Connection) -> i64 {
        conn.execute(
            "INSERT INTO events (title, start_datetime, end_datetime, is_all_day)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                "Mapped event",
                "2026-02-27T09:00:00+10:00",
                "2026-02-27T10:00:00+10:00",
                0
            ],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn test_create_and_get_mapping() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source_id = create_source(conn);
        let local_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        let mapping = EventSyncMap {
            id: None,
            source_id,
            external_uid: "uid-1".to_string(),
            local_event_id,
            external_last_modified: Some("20260227T010000Z".to_string()),
            external_etag_hash: None,
            last_seen_at: Some("2026-02-27T01:00:00Z".to_string()),
            first_missing_at: None,
            purge_after_at: None,
        };

        let created = service.create(mapping).unwrap();
        assert!(created.id.is_some());

        let fetched = service
            .get_by_source_and_uid(source_id, "uid-1")
            .unwrap()
            .unwrap();
        assert_eq!(fetched.local_event_id, local_event_id);
    }

    #[test]
    fn test_unique_source_uid_constraint() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source_id = create_source(conn);
        let local_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        let first = EventSyncMap {
            id: None,
            source_id,
            external_uid: "uid-dupe".to_string(),
            local_event_id,
            external_last_modified: None,
            external_etag_hash: None,
            last_seen_at: None,
            first_missing_at: None,
            purge_after_at: None,
        };
        service.create(first).unwrap();

        let second_event_id = create_event(conn);
        let duplicate = EventSyncMap {
            id: None,
            source_id,
            external_uid: "uid-dupe".to_string(),
            local_event_id: second_event_id,
            external_last_modified: None,
            external_etag_hash: None,
            last_seen_at: None,
            first_missing_at: None,
            purge_after_at: None,
        };

        assert!(service.create(duplicate).is_err());
    }

    #[test]
    fn test_touch_last_seen_updates_value() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source_id = create_source(conn);
        let local_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        let mapping = EventSyncMap {
            id: None,
            source_id,
            external_uid: "uid-touch".to_string(),
            local_event_id,
            external_last_modified: None,
            external_etag_hash: None,
            last_seen_at: None,
            first_missing_at: None,
            purge_after_at: None,
        };
        service.create(mapping).unwrap();

        service.touch_last_seen(source_id, "uid-touch").unwrap();

        let fetched = service
            .get_by_source_and_uid(source_id, "uid-touch")
            .unwrap()
            .unwrap();
        assert!(fetched.last_seen_at.is_some());
    }

    #[test]
    fn test_get_source_name_for_local_event() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        let source_id = create_source_named(conn, "Google Work");
        let local_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        service
            .create(EventSyncMap {
                id: None,
                source_id,
                external_uid: "uid-source-name".to_string(),
                local_event_id,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })
            .unwrap();

        let source_name = service
            .get_source_name_for_local_event(local_event_id)
            .unwrap();
        assert_eq!(source_name.as_deref(), Some("Google Work"));

        let missing = service.get_source_name_for_local_event(9999).unwrap();
        assert!(missing.is_none());
    }

    #[test]
    fn test_delete_by_source_and_uid() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source_id = create_source(conn);
        let local_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        let mapping = EventSyncMap {
            id: None,
            source_id,
            external_uid: "uid-del".to_string(),
            local_event_id,
            external_last_modified: None,
            external_etag_hash: None,
            last_seen_at: None,
            first_missing_at: None,
            purge_after_at: None,
        };
        service.create(mapping).unwrap();

        service
            .delete_by_source_and_uid(source_id, "uid-del")
            .unwrap();
        assert!(service
            .get_by_source_and_uid(source_id, "uid-del")
            .unwrap()
            .is_none());
    }

    #[test]
    fn test_list_by_source_id() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source_id = create_source(conn);
        let local_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        let mapping = EventSyncMap {
            id: None,
            source_id,
            external_uid: "uid-list".to_string(),
            local_event_id,
            external_last_modified: None,
            external_etag_hash: None,
            last_seen_at: None,
            first_missing_at: None,
            purge_after_at: None,
        };
        service.create(mapping).unwrap();

        let listed = service.list_by_source_id(source_id).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].external_uid, "uid-list");
    }

    #[test]
    fn test_is_synced_local_event_and_list_ids() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source_id = create_source(conn);
        let local_event_id = create_event(conn);
        let other_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        let mapping = EventSyncMap {
            id: None,
            source_id,
            external_uid: "uid-synced".to_string(),
            local_event_id,
            external_last_modified: None,
            external_etag_hash: None,
            last_seen_at: None,
            first_missing_at: None,
            purge_after_at: None,
        };
        service.create(mapping).unwrap();

        assert!(service.is_synced_local_event(local_event_id).unwrap());
        assert!(!service.is_synced_local_event(other_event_id).unwrap());

        let ids = service.list_synced_local_event_ids().unwrap();
        assert!(ids.contains(&local_event_id));
        assert!(!ids.contains(&other_event_id));
    }

    #[test]
    fn test_list_synced_ids_for_enabled_sources_only() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        let enabled_source_id = create_source_named(conn, "Enabled Source");
        let disabled_source_id = create_source_named(conn, "Disabled Source");

        conn.execute(
            "UPDATE calendar_sources SET enabled = 0 WHERE id = ?1",
            [disabled_source_id],
        )
        .unwrap();

        let enabled_event_id = create_event(conn);
        let disabled_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        service
            .create(EventSyncMap {
                id: None,
                source_id: enabled_source_id,
                external_uid: "uid-enabled".to_string(),
                local_event_id: enabled_event_id,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })
            .unwrap();

        service
            .create(EventSyncMap {
                id: None,
                source_id: disabled_source_id,
                external_uid: "uid-disabled".to_string(),
                local_event_id: disabled_event_id,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })
            .unwrap();

        let enabled_ids = service
            .list_synced_local_event_ids_for_enabled_sources()
            .unwrap();

        assert!(enabled_ids.contains(&enabled_event_id));
        assert!(!enabled_ids.contains(&disabled_event_id));
    }

    #[test]
    fn test_list_synced_ids_for_single_enabled_source_only() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        let source_a = create_source_named(conn, "Source A");
        let source_b = create_source_named(conn, "Source B");

        let event_a = create_event(conn);
        let event_b = create_event(conn);

        let service = EventSyncMapService::new(conn);

        service
            .create(EventSyncMap {
                id: None,
                source_id: source_a,
                external_uid: "uid-source-a".to_string(),
                local_event_id: event_a,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })
            .unwrap();

        service
            .create(EventSyncMap {
                id: None,
                source_id: source_b,
                external_uid: "uid-source-b".to_string(),
                local_event_id: event_b,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })
            .unwrap();

        let source_a_ids = service
            .list_synced_local_event_ids_for_enabled_source(source_a)
            .unwrap();

        assert!(source_a_ids.contains(&event_a));
        assert!(!source_a_ids.contains(&event_b));
    }

    #[test]
    fn test_list_read_only_synced_ids_only_returns_read_only_mappings() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes, sync_capability)
             VALUES (?1, 'google_ics', ?2, 1, 15, ?3)",
            params![
                "Read Only",
                "https://calendar.google.com/calendar/ical/readonly/basic.ics",
                SYNC_CAPABILITY_READ_ONLY,
            ],
        )
        .unwrap();
        let read_only_source_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes, sync_capability)
             VALUES (?1, 'google_ics', ?2, 1, 15, ?3)",
            params![
                "Writable",
                "https://calendar.google.com/calendar/ical/writable/basic.ics",
                SYNC_CAPABILITY_READ_WRITE,
            ],
        )
        .unwrap();
        let writable_source_id = conn.last_insert_rowid();

        let read_only_event_id = create_event(conn);
        let writable_event_id = create_event(conn);
        let service = EventSyncMapService::new(conn);

        service
            .create(EventSyncMap {
                id: None,
                source_id: read_only_source_id,
                external_uid: "uid-ro".to_string(),
                local_event_id: read_only_event_id,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })
            .unwrap();

        service
            .create(EventSyncMap {
                id: None,
                source_id: writable_source_id,
                external_uid: "uid-rw".to_string(),
                local_event_id: writable_event_id,
                external_last_modified: None,
                external_etag_hash: None,
                last_seen_at: None,
                first_missing_at: None,
                purge_after_at: None,
            })
            .unwrap();

        let read_only_ids = service
            .list_read_only_synced_local_event_ids_for_enabled_sources()
            .unwrap();
        assert!(read_only_ids.contains(&read_only_event_id));
        assert!(!read_only_ids.contains(&writable_event_id));

        let scoped_ids = service
            .list_read_only_synced_local_event_ids_for_enabled_source(read_only_source_id)
            .unwrap();
        assert!(scoped_ids.contains(&read_only_event_id));
    }

    #[test]
    fn test_remote_metadata_upsert_and_get() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let source_id = create_source(conn);
        let service = EventSyncMapService::new(conn);

        let metadata = RemoteEventMetadata {
            source_id,
            external_uid: "uid-remote-1".to_string(),
            remote_event_id: Some("google-event-123".to_string()),
            remote_etag: Some("etag-1".to_string()),
            remote_payload_hash: Some("hash-1".to_string()),
        };

        service.upsert_remote_metadata(&metadata).unwrap();

        let fetched = service
            .get_remote_metadata(source_id, "uid-remote-1")
            .unwrap()
            .unwrap();
        assert_eq!(fetched.remote_event_id.as_deref(), Some("google-event-123"));

        let updated = RemoteEventMetadata {
            remote_etag: Some("etag-2".to_string()),
            ..metadata
        };

        service.upsert_remote_metadata(&updated).unwrap();

        let fetched_updated = service
            .get_remote_metadata(source_id, "uid-remote-1")
            .unwrap()
            .unwrap();
        assert_eq!(fetched_updated.remote_etag.as_deref(), Some("etag-2"));
    }
    #[test]
    fn test_sync_capability_helpers_for_local_event() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();

        conn.execute(
            "INSERT INTO calendar_sources (name, source_type, ics_url, enabled, poll_interval_minutes, sync_capability)
             VALUES (?1, 'google_ics', ?2, 1, 15, ?3)",
            params![
                "Writable",
                "https://calendar.google.com/calendar/ical/test%40gmail.com/private-token/basic.ics",
                crate::models::calendar_source::SYNC_CAPABILITY_READ_WRITE,
            ],
        )
        .unwrap();
        let source_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO events (title, start_datetime, end_datetime, is_all_day)
             VALUES ('Mapped', '2026-03-10T09:00:00+00:00', '2026-03-10T10:00:00+00:00', 0)",
            [],
        )
        .unwrap();
        let event_id = conn.last_insert_rowid();

        conn.execute(
            "INSERT INTO event_sync_map (source_id, external_uid, local_event_id)
             VALUES (?1, ?2, ?3)",
            params![source_id, "uid-capability", event_id],
        )
        .unwrap();

        let service = EventSyncMapService::new(conn);
        assert_eq!(
            service
                .sync_capability_for_local_event(event_id)
                .unwrap()
                .as_deref(),
            Some(crate::models::calendar_source::SYNC_CAPABILITY_READ_WRITE)
        );
        assert!(!service.is_read_only_synced_local_event(event_id).unwrap());
        assert!(service.is_writable_synced_local_event(event_id).unwrap());
    }
}
