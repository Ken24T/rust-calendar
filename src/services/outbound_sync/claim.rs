//! A short database transaction owns each transition. A worker never holds
//! SQLite's write lock while waiting for a provider response.
use super::{write_transaction, OutboundSyncOperation, OutboundSyncService};
use anyhow::{Context, Result};
use chrono::Local;
use rusqlite::{params, OptionalExtension};

// Includes time for instance lookup, a conditional write and slow responses.
pub(super) const LEASE_SECONDS: i64 = 300;

pub(crate) struct Claim {
    pub(crate) operation: OutboundSyncOperation,
    token: String,
}

impl OutboundSyncService<'_> {
    pub(crate) fn claim_next(&self, source_id: i64, expected_link: &str) -> Result<Option<Claim>> {
        write_transaction(self.conn, || {
            // A worker may have been waiting on the network for a previous
            // operation. Check the stored reference, never the resolved secret.
            let writable: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM calendar_sources
                 WHERE id=?1 AND source_type='google_ics' AND ics_url=?2 AND enabled=1 AND sync_capability=?3)",
                params![source_id, expected_link, super::SYNC_CAPABILITY_READ_WRITE],
                |row| row.get(0),
            )?;
            anyhow::ensure!(
                writable,
                "Calendar was paused, removed or changed during sync."
            );
            let Some(operation) = self.list_runnable_for_source(source_id, 1)?.pop() else {
                return Ok(None);
            };
            let token = self
                .conn
                .query_row(
                    "UPDATE outbound_sync_operations
                 SET status = 'processing', claim_token = hex(randomblob(16)),
                     claim_until = unixepoch() + ?1, attempt_count = attempt_count + 1,
                     next_retry_at = NULL, last_error = NULL, updated_at = ?2
                 WHERE id = ?3 AND source_id = ?4 AND status = ?5
                   AND (claim_until IS NULL OR claim_until <= unixepoch())
                 RETURNING claim_token",
                    params![
                        LEASE_SECONDS,
                        Local::now().to_rfc3339(),
                        operation.id,
                        source_id,
                        operation.status
                    ],
                    |row| row.get(0),
                )
                .optional()
                .context("Failed to claim an outbound operation")?;
            Ok(token.map(|token| Claim { operation, token }))
        })
    }

    /// Replacing a queued edit changes its status to pending but keeps the
    /// current lease. Only its owner can release it before the timeout, and
    /// only an unchanged edit can receive the result or remote metadata.
    pub(crate) fn finish_claim(
        &self,
        claim: &Claim,
        apply: impl FnOnce(i64) -> Result<()>,
    ) -> Result<bool> {
        write_transaction(self.conn, || {
            let id = claim.operation.id.context("Missing claimed operation ID")?;
            let owned: Option<String> = self
                .conn
                .query_row(
                    "UPDATE outbound_sync_operations
                 SET claim_token = NULL, claim_until = NULL
                 WHERE id = ?1 AND claim_token = ?2 AND claim_until > unixepoch()
                 RETURNING status",
                    params![id, claim.token],
                    |row| row.get(0),
                )
                .optional()
                .context("Failed to verify outbound operation ownership")?;
            if owned.as_deref() != Some("processing") {
                return Ok(false);
            }
            apply(id)?;
            Ok(true)
        })
    }
}
