//! The settings list and sync scheduler use opaque references. Only a worker
//! that needs a URL for an actual request has to unlock the credential store.
use super::{CalendarSource, CalendarSourceService};
use crate::services::credentials::Kind;
use anyhow::{ensure, Context, Result};
use rusqlite::params;

pub(crate) const MISSING_FEED: &str = "feed:re-enter";

pub(crate) fn needs_protection(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || url == MISSING_FEED || Kind::Feed.recognises(url) {
        return false;
    }
    // Treat unknown legacy formats as private too. Only the documented
    // public feed without query parameters can safely travel in a backup.
    url.strip_prefix("https://calendar.google.com/calendar/ical/")
        .and_then(|path| path.split_once('/'))
        .is_none_or(|(id, tail)| {
            id.is_empty() || id.contains(['?', '#', '\\']) || tail != "public/basic.ics"
        })
}

impl CalendarSourceService<'_> {
    pub(super) fn with_link<T>(
        &self,
        link: &str,
        old: Option<&str>,
        commit: impl FnOnce(&str) -> Result<T>,
    ) -> Result<T> {
        if needs_protection(link) {
            Kind::Feed.replace(self.conn, old, link.trim(), commit)
        } else {
            let obsolete = old.filter(|s| *s != link && Kind::Feed.recognises(s));
            if let Some(previous) = obsolete {
                Kind::Feed.check_removal(self.conn, previous)?;
            }
            let result = commit(link)?;
            if let Some(previous) = obsolete {
                if Kind::Feed.delete(self.conn, previous).is_err() {
                    log::warn!("Could not remove a superseded calendar subscription credential");
                }
            }
            Ok(result)
        }
    }

    pub(crate) fn protect_legacy_links(&self) -> Result<()> {
        for source in self.list_all()? {
            if needs_protection(&source.ics_url) {
                let id = source.id.context("Missing calendar source ID")?;
                self.with_link(&source.ics_url, None, |handle| {
                    let changed = self.conn.execute(
                        "UPDATE calendar_sources SET ics_url=?1, last_error=NULL WHERE id=?2 AND ics_url=?3",
                        params![handle, id, source.ics_url],
                    )?;
                    ensure!(changed == 1, "Calendar subscription changed during migration");
                    Ok(())
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn for_request(&self, source: &CalendarSource) -> Result<CalendarSource> {
        ensure!(
            source.source_type == crate::models::calendar_source::GOOGLE_ICS_SOURCE_TYPE,
            "Google calendar source required"
        );
        let mut resolved = source.clone();
        if Kind::Feed.recognises(&source.ics_url) {
            let url = Kind::Feed.read(self.conn, &source.ics_url)?;
            ensure!(
                CalendarSource::is_valid_google_ics_url(&url),
                "Invalid saved calendar link"
            );
            resolved.ics_url = url.to_string();
        } else {
            ensure!(
                source.ics_url != MISSING_FEED,
                "Re-enter the private ICS URL in Settings after restoring this backup."
            );
            ensure!(!needs_protection(&source.ics_url), "Unlock the desktop credential store and restart to protect your private calendar link.");
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::{credentials::LOCKED, database::Database};

    const PRIVATE: &str =
        "https://calendar.google.com/calendar/ical/calendar-id/private-fake/basic.ics";

    #[test]
    fn only_explicit_public_feeds_are_stored_in_clear() {
        let public = PRIVATE.replace("private-fake", "public");
        assert!(!needs_protection(&public));
        assert!(!needs_protection(MISSING_FEED));
        assert!(needs_protection(&format!("{public}?key=secret")));
        assert!(needs_protection("https://example.com/legacy-secret.ics"));
        assert!(needs_protection(
            &public.replace("calendar-id", "?token=secret")
        ));
    }

    #[test]
    fn private_links_stay_out_of_sqlite_and_reload_only_for_requests() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let conn = db.connection();
        let service = CalendarSourceService::new(conn);
        let mut source = service
            .create(CalendarSource {
                name: "Test".into(),
                ics_url: PRIVATE.into(),
                ..Default::default()
            })
            .unwrap();
        assert!(Kind::Feed.recognises(&source.ics_url));
        assert_eq!(service.list_all().unwrap(), [source.clone()]);
        assert_eq!(service.for_request(&source).unwrap().ics_url, PRIVATE);
        source.name = "New name".into();
        LOCKED.set(true);
        service.update(&source).unwrap();
        assert!(service.for_request(&source).is_err());
        let mut changed = source.clone();
        changed.ics_url = PRIVATE.replace("private-fake", "private-other");
        assert!(service.update(&changed).is_err());
        assert!(service.delete(source.id.unwrap()).is_err());
        assert_eq!(
            service.get_by_id(source.id.unwrap()).unwrap().as_ref(),
            Some(&source)
        );
        LOCKED.set(false);
        assert_eq!(service.for_request(&source).unwrap().ics_url, PRIVATE);
        service.update(&changed).unwrap();
        assert!(service.for_request(&source).is_err());
        let replacement = service.get_by_id(source.id.unwrap()).unwrap().unwrap();
        assert_eq!(
            service.for_request(&replacement).unwrap().ics_url,
            changed.ics_url
        );
        service.delete(source.id.unwrap()).unwrap();
        assert!(service.for_request(&replacement).is_err());
    }

    #[test]
    fn public_feed_needs_no_credential_and_untrusted_handles_are_rejected() {
        let db = Database::new(":memory:").unwrap();
        db.initialize_schema().unwrap();
        let service = CalendarSourceService::new(db.connection());
        LOCKED.set(true);
        let mut public = service
            .create(CalendarSource {
                name: "Public".into(),
                ics_url: PRIVATE.replace("private-fake", "public"),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(service.for_request(&public).unwrap(), public);
        public.ics_url = "feed:arbitrary".into();
        assert!(service.update(&public).is_err());
        LOCKED.set(false);
    }
}
