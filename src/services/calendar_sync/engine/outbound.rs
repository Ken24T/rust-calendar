//! Send a claimed operation outside the SQLite transaction, then accept the
//! provider response only if this worker still owns the same local edit.
use super::{
    CalendarSource, CalendarSourceService, CalendarSyncEngine, EventService, EventSyncMapService,
    GoogleCalendarApiError, GoogleOutboundWriter, GoogleRemoteEvent, OutboundOperationError,
    OutboundSyncOperation, OutboundSyncService, OUTBOUND_OPERATION_CREATE,
    OUTBOUND_OPERATION_DELETE,
};
use crate::models::outbound_sync_operation::OUTBOUND_STATUS_PENDING;
use anyhow::{ensure, Context, Result};

impl CalendarSyncEngine<'_> {
    pub(super) fn process_pending_outbound_operations<W: GoogleOutboundWriter>(
        &self,
        subscription: &CalendarSource,
        writer: &W,
    ) -> Result<CalendarSource> {
        // Keep the stored reference for claim checks and resolve the link
        // just once for the provider's writes and subsequent fetch.
        let source = CalendarSourceService::new(self.conn).for_request(subscription)?;
        let source_id = subscription.id.context("Missing calendar source ID")?;
        let queue = OutboundSyncService::new(self.conn);
        for _ in 0..100 {
            let Some(claim) = queue.claim_next(source_id, &subscription.ics_url)? else {
                break;
            };
            let op = &claim.operation;
            let outcome = self.send_operation(&source, writer, op);
            let backoff = outcome
                .as_ref()
                .err()
                .and_then(GoogleCalendarApiError::backoff);
            let accepted = queue.finish_claim(&claim, |id| match outcome {
                Ok(remote) => {
                    self.accept_response(op, remote)?;
                    queue.mark_operation_completed(id)?;
                    CalendarSourceService::new(self.conn).mark_last_push_now(source_id)
                }
                Err(error) => {
                    if let Some(
                        limit @ GoogleCalendarApiError::RetryAfter {
                            retry_after_minutes,
                            ..
                        },
                    ) = backoff
                    {
                        return queue.mark_operation_retry_after(
                            id,
                            retry_after_minutes,
                            &limit.to_string(),
                        );
                    }
                    let message = super::sanitizer::sanitize_error_message(
                        &error.to_string(),
                        &source.ics_url,
                    );
                    if Self::is_terminal_outbound_error(&error) {
                        queue.mark_operation_failed(id, &message)
                    } else {
                        queue.mark_operation_failed_with_retry(
                            id,
                            op.attempt_count.saturating_add(1),
                            source.poll_interval_minutes,
                            &message,
                        )
                    }
                }
            })?;
            // The queue transition must commit before reporting the delay.
            // Stop this source even if the claimed edit was superseded.
            if let Some(limit) = backoff {
                return Err(limit.into());
            }
            ensure!(
                accepted,
                "Outbound operation changed during sync. A fresh sync is required."
            );
        }
        Ok(source)
    }

    fn send_operation<W: GoogleOutboundWriter>(
        &self,
        source: &CalendarSource,
        writer: &W,
        op: &OutboundSyncOperation,
    ) -> Result<Option<GoogleRemoteEvent>> {
        let uid = op
            .external_uid
            .as_deref()
            .context("Missing outbound identity")?;
        let maps = EventSyncMapService::new(self.conn);
        let deleting = op.operation_type == OUTBOUND_OPERATION_DELETE;
        let retrying = op.status != OUTBOUND_STATUS_PENDING || op.attempt_count > 0;
        let metadata = maps.get_remote_metadata(op.source_id, uid)?;
        let known_id = metadata.as_ref().and_then(|m| m.remote_event_id.as_deref());
        let known_etag = metadata.as_ref().and_then(|m| m.remote_etag.as_deref());

        // A detached occurrence is an update of an existing Google instance.
        // Resolve it before writing, including when the previous worker died.
        let mut current = if op.operation_type == OUTBOUND_OPERATION_CREATE {
            let (parent, _) = uid
                .split_once("::RID::")
                .context("Missing detached occurrence identity")?;
            let parent_id = maps
                .get_remote_metadata(op.source_id, parent)?
                .and_then(|m| m.remote_event_id)
                .ok_or_else(|| OutboundOperationError::MissingParentRemoteEventId {
                    external_uid: parent.into(),
                })?;
            Some(writer.detached_instance(source, &parent_id, uid)?)
        } else if let Some(id) = known_id {
            if retrying {
                let Some(remote) = writer.get_event(source, id)? else {
                    if deleting {
                        return Ok(None);
                    }
                    return Err(OutboundOperationError::RemoteChanged.into());
                };
                Some(remote)
            } else {
                None
            }
        } else if deleting {
            return Ok(None);
        } else {
            return Err(OutboundOperationError::MissingRemoteEventId {
                external_uid: uid.into(),
            }
            .into());
        };

        if let Some(remote) = &current {
            ensure!(
                remote.external_uid.as_deref() == Some(uid),
                "Unexpected Google event identity"
            );
            if retrying {
                let local = op
                    .local_event_id
                    .map(|id| EventService::new(self.conn).get(id))
                    .transpose()?
                    .flatten();
                if Self::remote_matches_local_intent(op, local.as_ref(), remote) {
                    return Ok(if deleting { None } else { current.take() });
                }
                // Repeating a write after a timeout is safe only when the
                // remote version still matches our original base.
                if known_etag.is_none() || known_etag != remote.etag.as_deref() {
                    return Err(OutboundOperationError::RemoteChanged.into());
                }
            }
        }
        let id = current
            .as_ref()
            .map(|r| r.remote_event_id.as_str())
            .or(known_id)
            .context("Missing remote event ID")?;
        let etag = current
            .as_ref()
            .and_then(|r| r.etag.as_deref())
            .or(known_etag);
        if deleting {
            writer.delete_event(source, id, etag)?;
            Ok(None)
        } else {
            let payload = op
                .payload_json
                .as_deref()
                .context("Missing outbound payload")?;
            Ok(Some(writer.update_event(source, id, payload, etag)?))
        }
    }

    fn accept_response(
        &self,
        op: &OutboundSyncOperation,
        remote: Option<GoogleRemoteEvent>,
    ) -> Result<()> {
        let uid = op
            .external_uid
            .as_deref()
            .context("Missing outbound identity")?;
        let maps = EventSyncMapService::new(self.conn);
        if let Some(remote) = remote {
            let local_id = op.local_event_id.context("Missing local event ID")?;
            self.update_remote_tracking(&maps, op.source_id, uid, local_id, &remote)
        } else {
            maps.delete_remote_metadata(op.source_id, uid)?;
            if maps.get_by_source_and_uid(op.source_id, uid)?.is_some() {
                maps.delete_by_source_and_uid(op.source_id, uid)?;
            }
            Ok(())
        }
    }
}
