# Google Calendar Stage 2 Operations

This guide covers the operational behaviour of writable Google Calendar sync in
Stage 2, with emphasis on backoff states, sync history, broken mappings, and
safe recovery steps.

For first-time writable OAuth setup, see
[GOOGLE_OAUTH_SETUP.md](GOOGLE_OAUTH_SETUP.md).

## What Stage 2 Adds

Stage 2 enables writable Google Calendar sync through the Google Calendar API.
In practical terms, this means:

- local edits on writable synced events can be pushed outbound
- remote Google changes can be pulled back inbound
- recurrence exceptions and detached instances are tracked explicitly
- failures are recorded in sync history and the outbound queue

## Health Signals In Settings

In **Settings → Calendar Sync**, each Google calendar shows its access,
sync frequency or paused state, and any sync warnings. Expand its row to
see the last successful sync and any error details. Open **Sync history**
for the three most recent attempts, their local times, durations and results.

Writable calendars show counts for edits waiting, sending, failed or
sent. If an edit is stuck, check the latest outbound error.

## Pause, resume or remove a subscription

In **Settings → Calendar Sync**, wait for any active sync or sign-in to
finish. Choose **Edit calendar**. **Update** applies changes immediately.
The **Save** button at the bottom of Settings applies preferences such as
the wait after startup. Closing Settings does not undo a completed update.

| Goal | Action | Result |
| --- | --- | --- |
| Stop syncing temporarily | Clear **Sync this calendar**, leave **Send edits to Google** unchanged and select **Update**. | The app keeps the links, queued edits and conflicts. Linked events become read-only. Manual sync and previews are disabled. |
| Resume | Tick **Sync this calendar** and select **Update**. | Scheduled sync resumes and may send pending edits. |
| Stop sending edits | Resolve open conflicts and finish pending or failed pushes. Clear **Send edits to Google** and select **Update**. | The source can still download events. The app blocks this change while edits or conflicts remain outstanding. |
| Detach this calendar | Select **Remove…** and check the name. Choose **Cancel** to keep it or **Remove source** to confirm. | Confirmation discards this source's links, unsent edits and conflicts. Local events remain and Google events are unchanged. |

**Preview Sync** and **Sync Now** use the saved settings of an enabled
source. Preview checks incoming changes without applying them or sending
edits. A writable sync processes queued edits before downloading changes.
Adding or enabling a source can start scheduled sync without a preview.

Changing the date range or **Send edits to Google** setting starts a fresh download
on the next API sync. Renaming or pausing a source preserves its sync token.

## Backoff And Quota Behaviour

If Google returns HTTP 429 or 503, the calendar shows **Waiting to retry**.
Scheduled sync rounds a numeric `Retry-After` delay up to whole minutes and starts
the wait when that source finishes. Other calendars keep their own schedules.
After sleep, each overdue source gets one catch-up check. A source still in
backoff waits until its deadline.

If this happens during an upload, the calendar stops the batch. The affected
edit keeps its retry time and the remaining edits stay queued. On retry the
calendar checks the remote event before repeating the write.

### Checking recovery

1. Leave the source enabled.
2. Wait for the next scheduled retry window.
3. Open **Sync history** and check that the latest result is **Synced**.

Normal `backoff` indicates temporary quota or availability pressure. Let the
scheduled retry run before attempting manual recovery.

## Linked countdowns

Closing Settings leaves a manual sync running. When a manual or scheduled
sync finishes, the calendar refreshes linked cards before checking for
automatic dismissal. For a moved single event, a countdown to its start
or end follows that time. A custom target date and card notes are preserved.
Preview leaves the cards untouched.

## Sign-in and private subscriptions

The Google access token grants API access. The separate sync token records
where the next incremental download starts. When sign-in fails, unlock the
desktop credential store. Under **Google account**, choose **Manage Google
account** and select **Refresh Token**. If the grant has expired or been
revoked, select **Reconnect**. Keep the source and its event mappings intact.

### Restore a missing private link

1. Unlock the desktop credential store. For a writable calendar, check the
   account email and [reconnect if necessary](GOOGLE_OAUTH_SETUP.md#recover-a-connection).
2. Choose **Edit calendar** on the existing calendar. To review edits
   before syncing, clear **Sync this calendar** and select **Update**.
   Reopen **Edit calendar** when ready.
3. Paste the original calendar's address into **Private link (ICS)** and
   select **Update**. Leaving the field blank keeps the saved link.
4. If the old link is unavailable, the app may ask you to confirm the
   identity. Select **Reconnect same calendar** only after verifying the
   address. Queued edits can go to that calendar when syncing resumes.
   If in doubt, close Settings to discard the unconfirmed change.
5. When ready, enable the source, select **Update** and check **Preview Sync**.

Use **Add Google calendar** for a different calendar. An existing source with linked
data cannot transfer those links or edits to a different calendar ID.

## Sync Token Recovery

If Google invalidates a sync token, the app fetches the configured date range
again. The previous token stays in the database until the complete refresh,
including the new token, commits. An incomplete response or a database error
leaves the previous events and token together.

If repeated failures persist after token recovery:

1. Check the most recent sync run errors in settings.
2. Confirm the Google account is still connected and authorised.
3. Re-run sync after the transient failure clears.

## Deletions and changes to a series

**Preview Sync** shows pending changes without applying them. A cancellation
can contain just the Google event ID. Rust Calendar matches it within that
source. An unknown ID leaves local events alone. Ambiguous IDs stop the
sync and keep the previous sync token. See Google's
[event status reference](https://developers.google.com/workspace/calendar/api/v3/reference/events#status).

A moved instance replaces the original time slot. A cancelled instance hides
only its original occurrence. Refreshing the series preserves these changes.

## Interrupted Pushes

A worker claims a push for five minutes. If the app exits during a push,
leave the source enabled. The first sync after the claim expires checks
Google for the change. If Google already has the edit or has removed the
deleted event, the app records completion locally.

When Google still has the original version, the app uses that version tag to
guard the retry. If the remote version has changed or cannot be confirmed,
review the latest error and any open conflict in Settings. Compare the copies
before choosing **Retry Local**.

If a local deletion fails and Google still has the same version, the event
stays out of the calendar while the retry is pending. If Google sends a
newer version, Rust Calendar shows it and records a conflict. Bulk retry
leaves that deletion on hold for review.

Choose **Keep Remote** to keep the version from Google and discard the held
local change. **Retry Failed Pushes** will then skip that discarded change.
Choose **Retry Local** only if you want to send that change again, including
a deletion. Rust Calendar saves the decision and the queue change together.
If another edit or sync has changed the conflict, review the latest entry
before trying again.

## Broken Mapping Symptoms

A broken mapping usually appears as an outbound failure mentioning
`missing remote_event_id`.

This means the local event is still present, but the stored remote identity for
that synced event is no longer usable.

Typical symptoms:

- `Retry Failed Pushes` reports that nothing retryable was reset
- the latest outbound error references `missing remote_event_id`
- a writable synced event stops accepting successful outbound updates

## Recovery Actions

### Retry Failed Pushes

Use `Retry Failed Pushes` only for transient failures such as temporary Google
errors or retryable backoff conditions.

A manual retry checks Google for a previous successful write. Broken mappings
and open conflicts require individual review and are skipped by this button.

### Disconnect Broken Mapping

Use `Disconnect Broken Mapping` when the latest outbound failure is a broken
mapping (`missing remote_event_id`).

This action will:

- clear stale remote metadata
- remove the sync mapping for that event identity
- mark the failed outbound queue item complete
- leave the local event intact

This action will not:

- recreate the missing Google event identity
- re-link the event automatically
- push the existing local-only event back to Google

After disconnecting, treat the event as local-only unless you deliberately
recreate or reconcile it manually.

## Delete-Specific Recovery

Broken delete operations are handled more automatically than broken update
operations.

If a delete is already local-only and its remote identity is gone, the engine
clears stale sync tracking and completes the delete path without requiring a
manual recovery step.

## Recommended Operator Workflow

When a writable source shows trouble:

1. Check the calendar summary and open **Sync history**.
2. If you see **Waiting to retry**, allow the scheduled retry to run.
3. If the latest outbound error is transient, use `Retry Failed Pushes`.
4. If the latest outbound error says `missing remote_event_id`, use
   `Disconnect Broken Mapping` only if you want to preserve the local event and
   stop treating it as remotely linked.
5. Verify the event state manually in Google Calendar if the remote copy still
   matters.

## Completion Note

With the runtime hardening shipped through `v2.4.32` and this operations
playbook in place, Stage 2.7 operational hardening is considered complete.
