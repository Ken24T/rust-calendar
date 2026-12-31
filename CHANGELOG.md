# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [2.4.43] - 2026-12-31

### Added

- Choose light and dark themes in red, orange, yellow, green, teal,
  blue, purple and pink.
- The [Microsoft 365 pilot](docs/OUTLOOK_SETUP.md) shows each connected
  work account’s primary calendar alongside Google. Preview seven days
  before enabling sync. Outlook starts read-only. The pilot has passed
  offline checks and awaits a live Microsoft sign-in.
- Enable Outlook editing per account to create, change and delete your own
  standalone appointments. New events default to local storage. Meetings,
  private events and recurring appointments stay read-only.
- Review or discard pending Outlook changes in Settings. Reconnecting an
  account or restoring a backup switches Outlook editing off.
- Calendar exports ask for confirmation when a work account is present.
  Private Outlook appointments use a generic title and hide the location.

### Changed

- Labels, controls and values now line up in card and category editors,
  settings, event forms, date pickers, search and export. Countdown sliders
  use the theme colour so both ends of each track are easy to see.
- **Settings → Calendar Sync** gives each saved Google calendar a
  compact row showing access, schedule and sync warnings. Expand the row
  to see the last successful sync, run a sync, edit the calendar or open
  **Sync history**. Google sign-in has its own form.
- Calendar controls, the sidebar and date highlights now follow the selected
  theme. The mini-calendar marks the selected date and outlines today when
  you look at another date.
- **View → Show Event Ribbon** now includes timed bookings covering a full
  calendar day. The whole booking appears above the grid with its original
  times. Short overnight appointments stay in the grid.
- Countdown callouts now follow each card’s colours, with a matching
  header for the time remaining and a contrasting panel for details.
  Where the desktop allows, the callout appears outside the whole
  countdown window so the numbers stay visible.
- Right-click a countdown and choose **Cards only** to hide its window
  frame, background and toolbar. Drag a standalone card or the gaps
  between grouped cards to move the window. Each window remembers its
  own choice. Use **Show frame** to resize it temporarily.
- Added space around dialog headings, warnings and buttons. New Event,
  Settings, Search and other forms keep their actions visible as you zoom
  in or shrink the calendar window.
- Cinnamon on native Wayland restores positions for the calendar,
  individual countdowns, the shared window and each category window.
  Resizing an individual card immediately before exiting saves its new
  size even when the normal resize delay has yet to expire.
- Right-click a card and choose **Hide toolbars** or **Show toolbars**
  for all category windows. Rust Calendar remembers the choice on restart.
- Calendar headings show the month and year. The selected view stays
  highlighted in the navigation bar.
- Sidebar event titles, dates and times match the larger status bar text
  and follow the calendar zoom. Upcoming Events uses the space below the
  agenda. The status bar shows the zoom percentage during live previews.
- Removed the permanent shortcut list from the status bar. The keyboard
  shortcuts still work, and open dialogs keep their Escape hint.
- **Settings → View** has separate **Calendar scale** and **Countdown scale**
  controls. Preview and save each percentage from 80% to 150%. Countdowns
  start at 100% and keep their own scale when you zoom the calendar.
- The calendar reopens maximised if you quit while maximised. Restore
  returns to the previous window size.
- On Cinnamon Wayland, quitting with the calendar minimised starts the next
  session with the calendar on the taskbar and enabled countdowns visible.
  Bringing the calendar back restores its previous size or maximised state.
- Calendar subscriptions can be paused and resumed without losing queued
  edits. Removing a source now asks for confirmation, keeps local events
  and discards that source's unsent edits and conflicts.
- Preview and manual sync use saved settings. Select **Update** after
  editing a source. Adding or enabling a source wakes the scheduler.
- On Wayland desktops, a calendar can use XWayland for window placement
  and tray hiding after restart. Native Wayland remains the default.
- The Linux installer stages and checks each build, keeps the previous
  executable and supports `--validate` and `--rollback`.
- Help → About identifies the build and active calendar file. Windows
  executable versions follow Cargo. GitHub Actions checks Linux and Windows.
- The status bar, sidebar, ribbons and calendar grids reuse expanded events
  within each frame. Distant dates use separate queries. Long-running weekly,
  monthly and yearly series without an occurrence count skip earlier periods
  while keeping events in progress at the start of the view.
- Day, Week and Work Week skip drawing rows far outside the visible area.
  Month loads saved templates only when the event creation menu is open.

### Security

- Google sign-in opens the system browser and uses the desktop OAuth flow
  with PKCE. New connections request access to calendar events and email.
- Google tokens, client secrets and private feed links use the desktop
  credential store. New backups exclude these secrets, including during
  upgrades. Older backups may still contain them.
- On Unix the calendar database, journal files and new backups have
  owner-only permissions.

### Fixed

- On Cinnamon with XWayland, **Show frame** now reveals the countdown
  title bar and toolbar immediately. Showing or hiding the frame keeps
  the card area the same size and the window in place.
- On XWayland, covering a countdown window no longer makes the calendar
  pause between clicks, scrolling and date changes.
- On X11 and XWayland, closing the calendar to the tray with **×** now
  leaves countdown cards visible without keeping a taskbar button.
  **Show Calendar** returns the window to the position you left it in.
  **−** still minimises normally.
- Linked countdowns keep the event name or your custom card title after
  a restart or sync. Cards that automatically picked up a location now
  show the event name again.
- On Cinnamon Wayland, Rust Calendar retries window placement if the
  desktop is still starting at sign-in. It checks each move before
  accepting the window's position for future launches.
- On Cinnamon Wayland, reconnecting a monitor returns the calendar and
  countdown windows to their saved positions. Quitting while the monitor
  is disconnected preserves those positions if you leave the windows in
  place. The calendar fits above the panel on a smaller screen and recovers
  its usual size when the monitor returns.
- Countdown windows keep their saved height when Cinnamon on Wayland
  adds the title bar late during startup.
- Clicking **×** on a countdown window minimises just that window. Grouped
  cards stay together and individual cards stay saved. Use **Delete card**
  and confirm to remove a countdown.
- On Cinnamon Wayland with window grouping enabled, the calendar and
  countdown windows share the pinned Rust Calendar icon. Opening the
  calendar no longer adds a separate cog to the taskbar.
- Countdown cards no longer keep the calendar redrawing continuously after
  reaching zero. The green alert pulses for ten seconds, then stays solid
  in individual windows, the combined window and category windows.
- Google Calendar sync can read times given with a named time zone and
  no numeric offset. It also recognises timed recurrence exclusions marked
  `VALUE=DATE-TIME`. An unknown exclusion zone stops the incoming batch.
  A malformed exclusion in a queued edit stops that edit from being sent.
- Work Week keeps the time grid in place when all-day events fall entirely
  on hidden days. Events that overlap only on hidden days can share a row.
- Countdown windows show a stopwatch beside the card count and highlight
  the active sort mode. Choose **Manual** to drag a card by its title or
  number onto another card. The new order survives a restart and leaves
  other categories in place.
- Expanding a countdown category restores its full size. A temporary
  monitor change preserves the saved window position.
- Day, Week and Work Week now keep a change received during a drag
  instead of overwriting it on release. Drag the middle of a short
  appointment to move it or either edge to resize it. Press Esc to cancel.
- **Keep Remote** discards the conflicting change so a bulk retry cannot
  resend it. **Retry Local** now saves the decision and the queue change
  together. An outdated conflict cannot discard a newer edit.
- Narrow calendar windows keep all seven days and the calendar selector
  visible. Week view shortens weekday names to keep the dates aligned.
  Long calendar names and sync messages no longer push the grid off screen
  or overlap other status text.
- Pending edits and open conflicts block switching a calendar to read-only.
  A different calendar cannot inherit linked events or queued writes.
  Restoring a missing private link may require confirmation of the original
  calendar before sync resumes.
- Scheduled sync waits for a manual sync, preview or sign-in to finish.
  Changing a source's date range refreshes the full range on the next API sync.
- Undo and Redo preserve local event links and countdowns across deletion,
  restoration and single-occurrence edits. Failed changes can be retried.
- Renaming a series keeps its recurrence rule and excluded dates. An older
  edit or delete confirmation can no longer overwrite a newer event.
- Synced deletions no longer offer an Undo that would create an unlinked
  local copy. Changes respect the current calendar write permissions.
- The calendar temporarily fits a smaller or scaled display when the saved
  window is too large. Event and Settings buttons stay visible as you scroll.
- Month view keeps the last week in view on short screens. Extra events are
  counted beside the date, and clicking the count opens Day view. Weekend
  shading follows Saturday and Sunday for any first day of the week.
- Delete in the event editor opens a confirmation. Renaming an event keeps
  custom countdown labels, notes and targets, including countdowns to its end.
- Fast keyboard shortcuts use the keys held down at the time of the press.
- Scheduled sync catches up once after sleep and honours Google's retry
  delay even when other calendars take longer to finish syncing. A rate
  limit during upload leaves the remaining edits queued.
- Linked countdowns pick up completed sync changes before checking whether
  to dismiss a card. A moved event keeps its start or end countdown, and
  a custom countdown date stays where you set it.
- Moving a window leaves unrelated countdown records alone. Legacy countdown
  imports keep the original file on failure, and separate calendars no
  longer claim the installed calendar's countdown file.
- Google sync handles deletions identified only by their Google event ID.
  Moved and cancelled occurrences no longer reappear at their original time.
  A remote edit after a failed local deletion requires conflict review.
- Cancelling Settings discards unsaved preferences. Failed saves keep the
  draft open for correction. Changes made through the View menu are preserved.
- Switching from Wayland to X11 no longer prevents startup when a previous
  session leaves an unused Wayland socket behind.
- Linux setup includes the X11 keyboard library needed for desktop startup.
  The calendar falls back to native Wayland when XWayland lacks that library.
- Calendar and countdown windows recover when a monitor is disconnected
  on X11, XWayland and Windows. Reconnecting restores the saved layout.
  Reset Card Positions includes category containers. Opening several
  individual cards no longer leaves a card hidden while waiting for placement.
- Fixed numeric type inference and Clippy failures on Rust 1.101.
- Long event titles containing multibyte characters display safely in the
  status bar. Events in the last fraction of a second of a day are included.
- Incomplete or invalid ICS subscriptions leave existing events intact. The
  5 MiB limit also applies to downloads with no advertised size.
- Sync saves related changes together. Retrying an interrupted Google push
  checks for a previous success, and concurrent workers cannot claim the same
  edit. Bulk retries leave open conflicts for individual review.
- Excluding a date no longer extends a counted series. Monthly and yearly
  series retain their original dates across short months and leap years.
- Overnight events appear on both days and end exclusively at midnight.
  Timed searches compare instants across offsets. All-day dates survive time
  zone changes, restarts and daylight-saving transitions.
- On Wayland, closing to the tray requests normal minimisation and keeps
  the calendar drawable. Countdown windows no longer wait for unsupported
  position changes or block the main window when covered.
- Scheduled sync continues while the calendar is hidden. If the Linux tray
  disappears on X11, the calendar returns to the desktop.
- Backups include committed SQLite journal changes. Automatic snapshots run
  before schema updates and rotate separately from manual and safety copies.
- Restore validates a working copy, keeps the previous calendar and reloads
  the open window. A failed reload rolls back to the safety copy.
- Launching the same calendar twice requests the existing window. Countdown
  saves reject stale revisions and roll back partial writes.
- Upgraded bundled SQLite to 3.55.0. Building now requires Rust 1.89 or later.
- Day view now shows all-day events in the optional ribbon above the time grid.
- Empty days no longer shift all-day events into earlier columns in Week or Work Week.
- All-day events dim consistently after their final local day. Recurring multi-day
  events remain visible when the displayed period starts partway through an occurrence.

## [2.4.42] - 2026-08-10

### Changed

- Release scripts handle package and workspace versions and update matching
  Cargo lockfile entries. The scripts directory declares CommonJS explicitly.

## [2.4.41] - 2026-08-10

### Fixed

- The release workflow updates and stages Cargo.lock alongside Cargo.toml
  when changing the package version.

## [2.4.40] - 2026-08-10

### Changed

- Updated the package version and workflow source metadata. The release tag
  still contained the preceding package version in Cargo.lock.

## [2.4.39] - 2026-08-10

### Changed

- Added shared workflow scripts, branch and release checks, and the adviser
  inspection schema. The calendar code was unchanged from 2.4.38.

## [2.4.38] - 2026-06-23

### Fixed

- Countdown container viewport now physically shrinks and expands when collapsing, matching the visual state to the actual layout footprint.
- Test helper sync window widened in the calendar sync engine to avoid spurious date-dependent test failures.

## [2.4.37] - 2026-04-14

### Added

- Windows deploy scaffolding for TCTBP:
  - `packaging/install-windows.ps1` now installs Rust Calendar into the current user's profile with validation, rollback, and uninstall commands
  - `.github/TCTBP.json` now defines a `windows-work-user` deploy target so `deploy` has a concrete Windows install profile
- System tray implementation planning documentation under `docs/` for the cross-platform tray rollout.

### Changed

- Deploy documentation now describes the Windows current-user target instead of treating deploy as unconfigured.
- TCTBP workflow documentation, machine-readable profile, and prompt/runtime support are reconciled around the guarded publish, handover, resume, status, abort, branch, and deploy flows.
- Shared calendar-view utilities are now centralised across week, month, and quarter views to reduce duplication and keep display formatting consistent.

### Fixed

- Week and work-week column headers now stay aligned with the scroll area, including layouts without week numbers and cases where scrollbar width changes.

## [2.4.36] - 2026-03-26

### Added

- Linux build dependency bootstrap helper for Debian/Ubuntu/Mint development and SHIP verification setup.

### Changed

- README and contributing guidance now direct Linux developers to `./scripts/install-linux-build-deps.sh`, including a dry-run preview mode for the apt install plan.

## [2.4.35] - 2026-03-26

### Added

- Repository TCTBP runtime support files for explicit trigger routing, safety hooks, and installation/export of the workflow into other repositories.

### Changed

- Reconciled the Rust Calendar TCTBP workflow documentation and machine-readable profile around the guarded `publish`, `handover`, `resume`, `status`, `abort`, and `branch` flows.
- Refreshed Copilot repo instructions so the runtime, workflow profile, and operator guidance stay aligned.

## [2.4.34] - 2026-03-25

### Changed

- Synced `Cargo.lock` with the current application release version so local and published build metadata stay aligned after deployment.

## [2.4.33] - 2026-03-22

### Added

- Writable Google Calendar Stage 2 operator documentation:
  - setup and operational guides now document OAuth connection flow, writable sync behaviour, conflict handling, and recovery paths
  - countdown cards can now be shown or hidden from the View menu while preserving their saved positions when restored

### Changed

- TCTBP workflow governance is now aligned with the newer guarded SHIP, handover, status, and branch workflows used for this repository.
- Countdown card visibility now persists across restart and restores cards to their stored geometry when re-enabled.

## [2.4.32] - 2026-03-06

### Added

- Stage 2 Google Sync S2.7 recent sync-run audit history:
  - calendar sync settings now show the latest recorded sync runs with status, duration, counters, and any recorded error
  - diagnostics service now exposes recent sync run history in newest-first order

### Changed

- Sync health visibility now includes short recent-run history instead of only the latest status summary.

## [2.4.31] - 2026-03-06

### Added

- Stage 2 Google Sync S2.7 manual broken-mapping recovery:
  - calendar sync settings now offer a manual action to disconnect a broken sync mapping from a failed outbound operation
  - regression coverage now protects clearing stale sync tracking while preserving the local event

### Changed

- Applying manual broken-mapping recovery now completes the failed queue entry and removes stale remote tracking so the event remains local-only.

## [2.4.30] - 2026-03-06

### Added

- Stage 2 Google Sync S2.7 bulk-retry hygiene for broken mappings:
  - source-level failed-push resets now leave broken remote-metadata failures in place instead of requeueing them
  - regression coverage now protects bulk retry from reviving doomed broken-mapping operations

### Changed

- Calendar sync settings now report when failed pushes require manual broken-mapping recovery rather than a normal retry.

## [2.4.29] - 2026-03-06

### Added

- Stage 2 Google Sync S2.7 broken-delete recovery hardening:
  - outbound deletes now complete cleanly when remote metadata has already lost its remote event id
  - regression coverage now protects stale delete cleanup when the local event has already been removed

### Changed

- Broken delete operations now clear stale sync tracking instead of remaining stuck in a failed terminal state.

## [2.4.28] - 2026-03-06

### Added

- Stage 2 Google Sync S2.7 broken-mapping recovery hardening:
  - outbound operations with missing remote identifiers now fail terminally instead of retrying forever
  - regression coverage now distinguishes terminal broken-mapping failures from retriable transient failures

### Changed

- Failed outbound operations only re-enter the runnable queue when they have an explicit retry schedule.

## [2.4.27] - 2026-03-06

### Added

- Stage 2 Google Sync S2.7 operational status observability:
  - sync source status and sync-run audit history now distinguish temporary backoff from generic failure
  - regression coverage verifies backoff status persistence in both source metadata and diagnostics history

### Changed

- Google retry-after errors are now recorded as `backoff` instead of plain `failed` in sync health surfaces.

## [2.4.26] - 2026-03-06

### Added

- Stage 2 Google Sync S2.7 rate-limit backoff hardening:
  - Google Calendar API errors now preserve explicit retry-after backoff windows for rate-limit and temporary-unavailable responses
  - scheduler coverage now verifies server-directed retry windows override generic exponential backoff

### Changed

- Sync token recovery now applies only to expired Google sync tokens, not to rate-limited API responses.

## [2.4.25] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 recurrence-exception round-trip coverage:
  - timed recurring series now have end-to-end exception round-trip tests across local edit, outbound push, and inbound Google reconciliation
  - all-day recurring series now have the same round-trip coverage plus explicit outbound `EXDATE;VALUE=DATE` request-body validation

### Changed

- Recurrence exception lifecycle is now proven across both timed and all-day Google series update flows.

## [2.4.24] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 detached delete convergence coverage:
  - regression coverage for inbound cancellation of detached instances
  - convergence coverage when a local detached delete is already queued and Google returns the matching cancelled instance

### Changed

- Detached recurring-instance deletion is now proven stable across inbound cancellation and outbound delete convergence paths.

## [2.4.23] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 detached create convergence coverage:
  - matching inbound detached instances now have regression coverage while a local detached create is still pending outbound
  - detached instance create now has round-trip sync coverage after outbound patch completion

### Changed

- Detached recurring-instance creation is now proven stable across outbound/inbound race and post-patch reconciliation paths.

## [2.4.22] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 detached instance lifecycle hardening:
  - regression coverage for detached instance outbound update and delete after remote metadata exists
  - round-trip sync coverage for detached instance identities after outbound update completion

### Changed

- Detached recurring-instance lifecycle behaviour is now covered across outbound update/delete and subsequent inbound Google reconciliation on the same `RID` identity.

## [2.4.21] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 outbound retry scheduling:
  - failed outbound Google operations now record `next_retry_at` using exponential backoff based on the source poll interval
  - due failed operations automatically re-enter execution during later RW sync runs

### Changed

- Transient outbound recurrence push failures no longer stall permanently after the first error; the queue now tracks retry timing and reprocesses eligible failures automatically.

## [2.4.20] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 outbound recurrence execution:
  - pending Google read/write queue items now execute during RW source syncs for series updates, mapped deletes, and detached occurrence instance patching
  - regression coverage for parent-series update pushes and detached occurrence create pushes

### Changed

- Successful Google outbound recurrence pushes now refresh remote metadata and source `last_push_at` instead of leaving queue items pending indefinitely.

## [2.4.19] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 recurrence exception integrity hardening:
  - Google API recurrence parsing now preserves `EXDATE` entries for timed and all-day recurring events
  - regression coverage for inbound Google payloads with recurrence exceptions

### Changed

- Inbound Google sync no longer drops master-series recurrence exceptions when the API returns `EXDATE` rules alongside `RRULE`.

## [2.4.18] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 recurrence timezone hardening:
  - deterministic regression tests for DST spring-forward gap resolution and fall-back ambiguity handling
  - shared recurrence helper for resolving recurring local datetimes through DST transitions

### Changed

- Daily recurring series now advance by local calendar day instead of fixed 24-hour jumps, preserving wall-clock intent across DST boundaries.
- Weekly, monthly, and yearly recurrence generation now keep occurrences on the first valid local time when a scheduled wall-clock time falls inside a DST gap.

## [2.4.17] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 month-view recurrence parity:
  - month-view context menus now distinguish single-occurrence edit/delete from whole-series actions
  - month-view recurring instances can open the detached occurrence edit flow used by timed views

### Changed

- Recurring events in month view no longer collapse to a generic series-only context menu path.
- Month-view delete requests now preserve occurrence dates so writable recurring instances can delete just one occurrence.

## [2.4.16] - 2026-03-06

### Added

- Stage 2 Google Sync S2.6 single-occurrence edit groundwork:
  - detachable occurrence edit flow for recurring events in timed view context menus
  - standalone detached-instance creation that preserves the parent series as an exception
  - outbound queue + mapping coverage for writable recurring-instance edits

### Changed

- Writable synced recurring events can now be edited as either the whole series or a single occurrence from timed view context menus.
- Saving a single-occurrence edit now creates a detached local event, queues an instance create for the writable source, and updates the parent series exceptions in the same flow.

## [2.4.15] - 2026-03-06

### Added

- Stage 2 Google Sync S2.5 conflict policy and review groundwork:
  - persistent `sync_conflicts` audit table with model/service coverage tests
  - remote-wins conflict detection for inbound Google API reconciliation
  - sync settings review controls for keeping the remote version or retrying the queued local change

### Changed

- Inbound Google sync now detects queued local write conflicts, applies a deterministic
  remote-wins policy, and marks the queued outbound operation for manual follow-up.
- Matching inbound state now auto-completes stale outbound queue entries when the
  remote event already reflects the intended local change.
- Sync completion messages now include conflict counts for read/write sources.

## [2.4.14] - 2026-03-06

### Added

- Stage 2 Google Sync S2.4 inbound incremental Google API sync:
  - Google Calendar API incremental pull client with sync-token support
  - calendar ID extraction from existing Google ICS source URLs
  - account service helper for retrieving/refreshing a valid access token
  - reconciliation tests for API-driven create/delete flows and token persistence

### Changed

- Read/write sources now use the Google Calendar API for inbound sync and preview
  instead of the ICS fetch path.
- Incremental sync updates local events, mappings, and remote metadata from API
  responses and clears expired sync tokens automatically before retrying.
- Sync settings heading now reflects mixed read-only/read-write operation.

## [2.4.13] - 2026-03-06

### Added

- Stage 2 Google Sync S2.3 outbound write foundation:
  - new `outbound_sync_operations` queue table with retry/error metadata
  - `OutboundSyncService` for enqueue, queue stats, and failed-operation reset
  - outbound operation model and coverage tests

### Changed

- Added local-only event CRUD entry points (`create_local`, `update_local`,
  `delete_local`) to enqueue outbound writes only for mapped `read_write`
  sources, avoiding inbound sync feedback loops.
- Updated user-driven event edit/delete/create paths (dialog, drag/resize,
  imports, countdown text sync, undo/redo) to use local-aware CRUD methods.
- Sync settings now allow toggling source capability (`read_only`/`read_write`)
  and display outbound queue state with a retry action for failed pushes.

## [2.4.12] - 2026-03-06

### Added

- Stage 2 Google Sync S2.2 remote identity metadata groundwork:
  - per-source sync capability + API sync token metadata
  - remote event metadata store (`remote_event_id`, `remote_etag`, payload hash)
  - service APIs for metadata upsert/read and source sync-state updates

### Changed

- Calendar source schema/model/service now track read-only vs read-write
  capability and last outbound push timestamp.
- Settings sync section now surfaces source capability and last push state.
- Added schema/service tests for new S2.2 metadata tables and helpers.

## [2.4.11] - 2026-03-06

### Added

- Stage 2 Google Sync S2.1 account-linking foundation:
  - persisted Google account state model/service
  - device-code OAuth connect/reconnect flow
  - token refresh and disconnect actions in Settings

### Changed

- Added a dedicated `google_account` database table and schema coverage tests.
- Extended calendar sync settings UI with a new "Google Account (Read/Write
  Preview)" section showing link state, token expiry, and auth errors.

## [2.4.10] - 2026-03-06

### Added

- Stage 1 Google Sync S1.7 sanitization module for centralized redaction of
  sync error details (URLs and bearer-style secrets).

### Changed

- Calendar sync engine, scheduler, and fetcher now share one sanitization path
  to prevent raw source URLs or token-like values leaking into logs and stored
  sync failure messages.
- Fetch retry logging now sanitizes propagated network errors before emission.

## [2.4.9] - 2026-03-06

### Added

- Stage 1 Google Sync S1.6 read-only UX hardening with synced source labels in
  Search and view context menus.

### Changed

- Sync guard toasts now clearly explain that synced events must be edited or
  deleted in Google Calendar and then re-synced, with source-aware messaging
  when available.
- Event dialog save validation now returns source-aware read-only messages for
  synced events.

## [2.4.8] - 2026-03-06

### Added

- Stage 1 Google Sync S1.5 recurrence-instance identity support by parsing
  `RECURRENCE-ID` from ICS imports.

### Changed

- Sync mapping now derives a stable effective external identity for recurring
  overrides using `UID + RECURRENCE-ID`, preventing legitimate modified
  instances from being treated as duplicate UIDs and skipped.
- Added regression coverage for recurring series overrides that share a UID.

## [2.4.7] - 2026-03-06

### Added

- Stage 1 Google Sync S1.4 staged deletion reconciliation with a grace window
  before purging missing mapped events.
- New `event_sync_map` staged deletion metadata fields (`first_missing_at`,
  `purge_after_at`) with migration support.

### Changed

- Sync reconciliation now marks first-missing entries and delays destructive
  delete until the grace threshold is reached, reducing risk from transient
  feed inconsistencies.
- Seeing a UID again clears staged-deletion markers automatically.

## [2.4.6] - 2026-03-06

### Added

- Stage 1 Google Sync S1.3 per-source sync window controls:
  - past days horizon
  - future days horizon

### Changed

- Sync and preview runs now filter imported events by each source's configured
  date window before change detection/apply.
- Skipped counts in sync summaries now include date-window filtered events.
- Calendar source model and persistence now store source-specific sync horizons.

## [2.4.5] - 2026-03-06

### Added

- Stage 1 Google Sync S1.2 preview flow with a non-destructive "Preview Sync"
  action per source in settings.
- Dry-run sync engine path that calculates pending create/update/delete and
  unchanged/skipped counts without mutating local events or mappings.

### Changed

- Calendar sync status messaging now distinguishes preview vs apply runs while
  keeping detailed count output.

## [2.4.4] - 2026-03-06

### Added

- Stage 1 Google Sync S1.1 diagnostics foundation with persisted per-source sync
  run summaries (`calendar_sync_runs`) including duration and counters.

### Changed

- Enhanced Google Sync settings status output to show richer run details:
  created/updated/deleted/unchanged/skipped/errors and run duration.
- Sync engine now distinguishes unchanged mapped events from true updates in
  run summaries.

## [2.4.3] - 2026-03-06

### Fixed

- Expanded monthly `BYDAY` RRULE support to correctly handle mixed and multi-token
  forms, including both positional entries (for example `1FR`, `-1SU`) and
  non-positional weekday lists (for example `MO,WE`) within monthly recurrence
  generation.
- Improved monthly recurrence date candidate generation by deduplicating and
  sorting expanded `BYDAY` matches, ensuring deterministic output across mixed
  rule combinations.

## [2.4.2] - 2026-03-06

### Fixed

- Hardened recurrence expansion to avoid malformed RRULE interval lockups by
  clamping `INTERVAL` to positive values and corrected weekly `COUNT` handling
  to limit total occurrences rather than weeks.
- Improved yearly recurrence date advancement for invalid day-of-month rollover
  scenarios (for example leap-year edges) to avoid 365-day drift fallbacks.
- Added ICS line unfolding support and guarded sync reconciliation from
  accidental deletions when VEVENT markers are present but parsing yields zero
  events.
- Reduced SQLite lock contention during concurrent UI/scheduler writes by
  configuring busy timeout and enabling WAL mode for file-backed databases.
- Implemented an explicit post-backup-restore restart flow with confirmation,
  relaunching the app and closing the current process when confirmed.
- Implemented countdown auto-dismiss on event end when end timestamps are
  available and enabled.
- Persisted and restored theme event category colours for custom themes.
- Hardened runtime safety by removing panic-prone icon/date/monitor edge-paths
  and adding monitor-empty fallbacks.

## [2.4.1] - 2026-03-02

### Fixed

- Consolidated all import/export options into the File menu for discoverability
  (Import Events, Import Countdown Layout, Export Events, Export to PDF, Export
  Countdown Layout).
- Simplified Events menu to New Event, Templates, and Search only.
- Renamed "Manage Templates" to "Manage Event Templates" for clarity.

### Added

- **Countdown layout JSON export/import** — export the current category
  structure, card templates, visual defaults, and display mode to a portable
  `.json` file; import on another machine with merge-on-import strategy
  (match by name → update; new → add). Container geometry is excluded for
  cross-screen portability.

## [2.4.0] - 2026-03-02

### Added

- **Card template system** — reusable visual templates (colours, fonts, default
  card dimensions) that can be shared across countdown categories, separating
  container geometry from card visuals.
- **Template manager dialog** (Edit → Manage Card Templates) for creating,
  editing, and deleting card templates with colour pickers, font sliders, and
  default dimension controls.
- **Template dropdown** in the category manager — categories select a template
  instead of defining inline colours/fonts; "Global defaults" option retained.
- **Layout orientation** per category — Auto (detect from container shape),
  Portrait (vertical), and Landscape (horizontal) options in the category
  manager.
- **Template preview** in the category manager showing resolved colours, fonts,
  and default dimensions from the selected template.
- Database migration: `countdown_card_templates` table with seeded Default
  template; existing categories with custom visuals are auto-migrated to
  templates.
- Template resolution chain: template → legacy category visuals → global
  defaults.

### Fixed

- Markdown lint issue in USER_GUIDE.md (list surrounded by blank lines).

## [2.3.4] - 2026-03-02

### Fixed

- System tray menu items (Show Calendar, Exit) and left-click restore now work
  reliably across multiple hide/show cycles on Windows. Previously, the second
  cycle would fail because destroying and re-creating the tray icon produced
  event handlers whose `ctx.request_repaint()` could no longer wake the winit
  event loop.
- Tray icon is now kept alive across hide/show cycles; only destroyed when the
  setting is disabled or the application exits.
- Added self-sustaining `request_repaint_after(200ms)` loop while hidden to tray,
  ensuring `poll_tray_events()` always runs even when the window is off-screen.
- Fixed `sync_tray_to_settings` missing `Visible(true)` on Linux when the tray
  setting is disabled while the window is hidden.

## [2.3.2] - 2026-03-01

### Fixed

- Edit Event and Go to Date context menu actions on countdown cards now restore
  the main window from tray and bring it to focus, matching the behaviour
  already implemented for Delete Card confirmation.

## [2.3.1] - 2026-03-01

### Fixed

- Pump GTK events in `poll_tray_events()` so libappindicator completes D-Bus
  registration and the tray icon becomes visible on Cinnamon/GNOME.
- Added `gtk 0.18` as a Linux-only dependency for `gtk::init()` / iteration.
- Save window outer position before hiding to tray; restore to same position
  on show.
- Bring main window to focus when countdown card delete confirmation is
  triggered, so the dialog is visible above card viewports.

## [2.3.0] - 2026-03-01

### Added

- System tray integration: "Minimise to system tray on close" setting
  (default off).
- Closing the main window hides to tray; countdown cards remain visible as
  independent desktop widgets.
- Tray context menu with Show Calendar and Exit actions.
- Left-click on tray icon restores the main window.
- File > Exit always truly exits regardless of tray setting.
- Tray icon created/destroyed dynamically when the setting is toggled.
- Graceful fallback if tray host is unavailable (e.g. GNOME without
  AppIndicator).
- Database migration for `minimize_to_tray` column.
- Updated build dependencies: `libayatana-appindicator3-dev`, `libxdo-dev`.

## [2.2.1] - 2026-03-01

### Changed

- Template category field is now a dropdown (ComboBox) with colour swatches,
  matching the event dialog's category picker.
- "Manage Templates..." moved from Events > Templates submenu to the Edit menu
  for consistency with other management dialogs.
- Replaced all `→` (U+2192) characters in UI text with ASCII-safe alternatives
  to fix missing-glyph rendering (□) on systems without arrow glyphs.

## [2.2.0] - 2026-03-01

### Added

- Apply/Cancel semantics for countdown card settings: changes preview live on
  the card but must be confirmed with "Apply" to persist. "Cancel" or closing
  the window reverts to the pre-edit state.
- `CardSettingsSnapshot` struct captures card visuals, title, comment, and date
  when the settings dialog opens, enabling clean revert on cancel.
- Bundled NotoSansSymbols2 fallback font subset (1.6 KB) for UI triangle/arrow
  glyphs (⏵ ⏷ ▶ ▼ etc.) that were missing on some Linux systems.

### Changed

- Renamed "Save" button to "Apply" in card settings to clarify commit semantics.
- Container management moved to Edit menu; removed from View > Countdown Cards
  submenu.
- Added separator in Edit menu between Settings and theme/category management.

### Fixed

- Container default settings (colours, fonts, dimensions) are now honoured when
  creating new cards. Previously, `create_card_in_category()` always used global
  defaults instead of the category's own defaults when `use_global_defaults` was
  disabled.

## [2.1.8] - 2026-03-01

### Added

- Container card defaults editor in the Category Manager dialog. When editing a
  category, expanding the "Card Defaults" section allows configuring:
  - "Inherit global defaults" toggle (uses global visual settings when enabled)
  - Default card width and height sliders (60–400 px)
  - Per-container colour defaults: title background, title text, body background,
    and days text — each with an egui colour picker
  - Per-container font size defaults: title size (10–48 pt) and days number size
    (32–220 pt)
- Visual settings are disabled when "Inherit global defaults" is enabled,
  providing clear feedback about the three-tier inheritance model.
- All container defaults are persisted to the SQLite database on save.

## [2.1.7] - 2026-03-01

### Added

- Category submenu on context-menu "Create Countdown" items across all calendar
  views (day, week, work-week, month). When multiple countdown categories
  exist, right-clicking an event and choosing "⏱ Create Countdown" now shows a
  submenu listing every category so the user can pick the target container.
  Single-category setups retain the simple one-click button.
- `CountdownCategoriesCache` per-frame cache stored via egui temp data, avoiding
  the need to thread categories through multiple rendering layers.
- `render_countdown_menu_items` shared helper for rendering the countdown
  context menu item(s) consistently.

## [2.1.6] - 2026-03-01

### Added

- Category/container selector when creating countdown cards from the event dialog.
  When "Create countdown card after saving" is checked and multiple categories
  exist, a "Container" dropdown appears letting the user choose which category
  the new card is assigned to (defaults to General).
- `category_id` field on `CountdownRequest` so the creation flow can target a
  specific category instead of always using the default.
- `countdown_category_id` field on `EventDialogState` to track the user's
  container selection.

## [2.1.5] - 2026-03-01

### Added

- Container collapse/expand: click the ▶/▼ toggle in the category container
  header to collapse or expand, hiding all cards and leaving just the header bar.
  Collapse state persists in the database.
- Sort mode per category: toggle between Date (📅, cards sorted by start date)
  and Manual (✋, user-defined drag order) via the header toolbar. Sort mode
  persists in the database.
- Quick-add button (➕) in category container headers: creates a new standalone
  countdown card seven days from now, assigned to that category.
- Card count badge in collapsed and expanded container headers.
- `ContainerSortMode` enum (`Date`, `Manual`) on `CountdownCategory` model.
- `is_collapsed` and `sort_mode` database columns with safe migrations.
- `toggle_category_collapsed()`, `set_category_sort_mode()` service methods.

## [2.1.4] - 2026-03-01

### Added

- Cross-category drag-and-drop in Category Containers mode.
  - When dragging a card, a drop-zone strip appears at the bottom of the container
    showing other categories as coloured targets.
  - Dropping on a target button moves the card to that category.
  - Highlighted feedback when the pointer hovers over a drop-zone target.
  - `drop_zone_hit_test()` helper for deterministic hit detection, shared between
    drag-end processing and visual rendering.
  - Single-container mode unaffected (drop zones only appear in CategoryContainers mode).

## [2.1.3] - 2026-03-01

### Added

- Three-tier visual inheritance: Global → Category → Card.
  - Cards with `use_default_*` flags now inherit from their category's visual defaults
    (or the global defaults when the category has `use_global_defaults = true`).
  - `effective_visual_defaults_for(category_id)` and `effective_visual_defaults_map()`
    service methods resolve the inheritance chain.
  - All three display modes (Individual Windows, Container, Category Containers) now
    honour the three-tier defaults.
  - Individual windows mode now correctly resolves `use_default_*` flags (previously
    bypassed defaults entirely).
- Three new unit tests covering the visual inheritance resolution.

## [2.1.2] - 2026-03-01

### Added

- Category Containers display mode — renders one container window per countdown category.
  - Each category gets its own resizable, draggable container with independent geometry persistence.
  - Per-category layout and drag state tracked independently.
  - Closing any category container switches back to Individual Windows mode.
  - Container window titles show the category name (e.g. "⏱ General").
- `render_container_window` now accepts custom `window_title` and `viewport_id_suffix` parameters for reuse across display modes.
- `update_category_container_geometry` service method for persisting per-category container geometry.

## [2.1.1] - 2026-03-01

### Added

- "Move to category" context menu on countdown cards (individual windows and container modes).
  - Submenu lists all categories; current category shown with checkmark.
  - Only appears when more than one category exists.
  - Card's category is updated immediately and persisted on next save cycle.

## [2.1.0] - 2026-02-28

### Added

- Countdown category manager dialog for creating, editing, and deleting countdown card categories.
  - Two-column layout: scrollable category list (with card counts) and editor panel.
  - Create/rename/reorder categories with duplicate name validation.
  - Delete with confirmation; cards reassigned to the default "General" category.
  - Accessible from View → Countdown Cards → Manage Categories menu.
- Data layer for countdown card categories (from prior commit):
  - `CountdownCategory` model with visual defaults, container geometry, and display ordering.
  - `countdown_categories` database table with "General" seed row.
  - `category_id` column on `countdown_cards` table.
  - Full repository CRUD (`repository_categories.rs`) and service methods.
  - `CategoryContainers` display mode variant.

## [2.0.17] - 2026-02-28

### Refactored

- Extracted single time cell rendering from `views/time_grid.rs` into `views/time_grid_cell.rs` (~490 lines), reducing `time_grid.rs` from 672 to 191 lines.
  - Moved `render_time_cell` and `TimeCellConfig` with all drag/drop, resize, tooltip, and context menu logic.
- Extracted individual view rendering methods from `app/views/mod.rs` into `app/views/view_rendering.rs` (~310 lines), reducing `mod.rs` from 574 to 270 lines.
  - Moved `render_day_view`, `render_week_view`, `render_workweek_view`, `render_month_view`, `handle_timed_view_result`, and `handle_delete_confirm_request`.

## [2.0.16] - 2026-02-28

### Refactored

- Extracted time slot rendering from `views/day_view.rs` into `views/day_time_slot.rs` (~490 lines), reducing `day_view.rs` from 733 to 305 lines.
  - Moved `render_time_slot` with all drag/drop, resize handle, context menu, tooltip, and event interaction logic.
- Extracted event helper functions from `views/mod.rs` into `views/event_helpers.rs` (~520 lines), reducing `mod.rs` from 651 to 83 lines.
  - Moved `event_time_segment_for_date`, `countdown_menu_state`, `filter_events_by_category`, `is_ribbon_event`, `event_display_end_date`, `event_covers_date`, `build_ribbon_lanes`, `load_synced_event_ids`, `is_synced_event`, `filter_events_by_sync_scope`, `CountdownRequest::from_event` impl, and all associated tests.

## [2.0.15] - 2026-02-28

### Refactored

- Extracted validation and persistence methods from `event_dialog/state.rs` into `event_dialog/state_persistence.rs` (234 lines), reducing `state.rs` from 681 to 385 lines.
  - Moved `save`, `start_end_datetimes`, `build_rrule`, `validate`, `check_warnings`, and `to_event` methods.
- Extracted day cell rendering from `views/month_view.rs` into `views/month_day_cell.rs` (404 lines), reducing `month_view.rs` from 770 to 323 lines.
  - Moved `render_day_cell` and `truncate_single_line_to_width` methods.

## [2.0.14] - 2026-02-28

### Refactored

- Extracted countdown schema functions from `database/schema.rs` into `database/schema_countdown.rs` (253 lines), reducing `schema.rs` from 723 to 475 lines.
  - Moved `create_countdown_tables`, `run_countdown_migrations`, and `migrate_use_default_flags`.
- Extracted global settings operations from `countdown/repository.rs` into `countdown/repository_settings.rs` (291 lines), reducing `repository.rs` from 702 to 425 lines.
  - Moved `CountdownGlobalSettings` struct + `Default` impl, `get_global_settings`, `update_global_settings`, and `update_next_card_id`.

## [2.0.13] - 2026-02-28

### Refactored

- Extracted 8 built-in theme preset constructors from `theme.rs` into `theme_presets.rs` (193 lines), reducing `theme.rs` from 674 to 411 lines.
  - Moved `light()`, `dark()`, `solarized_light()`, `solarized_dark()`, `nord()`, `dracula()`, `high_contrast()`, `sepia()`.
- Extracted theme dialog and creator handling from `app/dialogs/mod.rs` into `dialogs/theme_handling.rs` (206 lines), reducing `dialogs/mod.rs` from 585 to 352 lines.
  - Moved `render_theme_dialog` (all `ThemeDialogAction` variants) and `render_theme_creator`.

## [2.0.12] - 2026-02-28

### Refactored

- Extracted drawing functions from `resize.rs` into `resize_drawing.rs` (227 lines), reducing `resize.rs` from 673 to 470 lines.
  - Moved `draw_handles` and `draw_resize_preview` with re-exports for transparent consumer access.
- Extracted settings-related methods from countdown `state.rs` into `state_settings.rs` (258 lines), reducing `state.rs` from 845 to 544 lines.
  - Moved `render_settings_dialogs`, `apply_settings_command`, and `default_settings_geometry_for`.

## [2.0.11] - 2026-02-28

### Refactored

- Extracted time grid context menu into `time_grid_context_menu.rs` (277 lines), reducing `time_grid.rs` from 783 to 620 lines.
  - Split popup body into focused helpers: `render_event_menu`, `render_delete_buttons`, `render_export_button`, `render_empty_slot_menu`.
- Extracted date picker popup into `views/date_picker.rs` (173 lines), reducing `app/views/mod.rs` from 782 to 526 lines.
  - Split into `render_date_picker_header` and `render_date_picker_grid` helper methods.
  - Moved `shift_month` and `days_in_month` helper functions.
- DRYed triplicated view-result handling in day/week/workweek views into a single `handle_timed_view_result` helper method (~90 lines eliminated).

## [2.0.10] - 2026-02-28

### Removed

- Deleted dead test infrastructure (4 files, 364 lines):
  - `tests/fixtures/mod.rs` — mock types never imported by any test.
  - `tests/property/recurrence_properties.rs` — placeholder testing mock functions, not real code.
  - `tests/unit/models/recurrence_frequency_tests.rs` — testing a local `Frequency` copy, not the real model.
  - None of these files were compiled or executed by `cargo test` (test count unchanged at 298+3+1).

## [2.0.9] - 2026-02-28

### Removed

- Deleted legacy `src/ui/` directory (29 files, 5,332 lines of dead code).
  - Module was commented out in `lib.rs`, not compiled, and not referenced by any active code.
  - Removed stale reference from copilot instructions.

## [2.0.8] - 2026-02-28

### Refactored

- Extracted menu bar into focused modules, reducing `menu.rs` from 858 to 524 lines:
  - `menu_export.rs` (237 lines) — PDF and ICS export functions (month, week, all events, filtered, date range).
  - `menu_help.rs` (106 lines) — Help menu and About dialog.
- Removed unused imports from menu.rs after extraction.

## [2.0.7] - 2026-02-28

### Refactored

- Extracted event dialog rendering into focused modules, reducing `render.rs` from 872 to 437 lines:
  - `render_date_time.rs` (202 lines) — date/time pickers, all-day toggle, quick date buttons.
  - `render_recurrence.rs` (234 lines) — frequency, interval, pattern, BYDAY toggles, weekday shortcuts, end condition.
- Added shared layout helpers to `widgets.rs`: `labeled_row`, `indented_row`, `render_form_label`, `FORM_LABEL_WIDTH`.
- Replaced `hex_to_color32` with existing `parse_hex_color` from widgets module.

## [2.0.6] - 2026-02-28

### Refactored

- Extracted calendar sync settings into focused module, reducing `settings_dialog.rs` from 880 to 560 lines:
  - `settings_calendar_sync.rs` (364 lines) — Google Calendar ICS source management (add/edit/delete/sync).
- Moved `CalendarSourceDraft`, sync polling, and sync section rendering to dedicated module.

## [2.0.5] - 2026-02-28

### Refactored

- Extracted month view context menu into focused module, reducing `month_view.rs` from 992 to 769 lines:
  - `month_context_menu.rs` (303 lines) — day-cell context menu popup (edit, delete, countdown, templates).
- Replaced duplicate `parse_color` in month view with shared version from `week_shared`.
- Removed duplicate `countdown_request_for_month_event` method.

## [2.0.4] - 2026-02-28

### Refactored

- Extracted day view UI into focused modules, reducing `day_view.rs` from 1103 to 733 lines:
  - `day_event_rendering.rs` (144 lines) — event block and continuation bar painting in day-view time slots.
  - `day_context_menu.rs` (235 lines) — slot context menu popup (edit, delete, countdown, export, templates).

## [2.0.3] - 2026-02-28

### Refactored

- Extracted week-shared UI into focused modules, reducing `week_shared.rs` from 1499 to 432 lines:
  - `event_rendering.rs` (222 lines) — parse_color, individual event block painting, continuation bars, tooltips.
  - `time_grid.rs` (783 lines) — interactive time-slot grid, cell rendering, drag/drop, resize, context menus.
- All items re-exported from `week_shared` for API compatibility.

## [2.0.2] - 2026-02-28

### Refactored

- Extracted container UI into focused modules, reducing `container.rs` from 1305 to 462 lines:
  - `card_rendering.rs` (302 lines) — individual card rendering, tooltip formatting, colour calculations.
  - `container_layout.rs` (427 lines) — layout computation, drag-and-drop state, insertion indicators, 11 unit tests.

## [2.0.1] - 2026-02-28

### Refactored

- Extracted countdown service into focused modules, reducing `service.rs` from 1472 to 346 lines:
  - `palette.rs` (159 lines) — event-derived colour palette for countdown cards.
  - `visuals.rs` (266 lines) — per-card and default visual setters.
  - `storage.rs` (234 lines) — JSON snapshot and SQLite persistence.
  - `sync.rs` (177 lines) — event synchronisation to countdown cards.
  - `notifications.rs` (129 lines) — notification triggers and auto-dismiss logic.
  - `layout.rs` (270 lines) — geometry, display mode, ordering, and position management.

## [2.0.0] - 2026-02-28

### Summary

- Major release consolidating all bug fixes from the fix/bug-fixes branch.

### Fixed

- All fixes from v1.5.0 and v1.5.1 (ribbon event rendering, month view duplicates, all-day event normalisation).

## [1.5.1] - 2026-02-28

### Fixed

- Fixed ribbon events not filling full column cell width in week and workweek views — changed column alignment to left-aligned and made inner margins directional so multi-day ribbons extend edge-to-edge across adjacent day columns.
- Fixed month view showing all-day events on an extra day due to using raw end date instead of `event_display_end_date()` exclusive-end convention.

## [1.5.0] - 2026-02-28

### Fixed

- Fixed ribbon event span bug where single-day all-day events appeared to span across extra days in week and workweek views.
- Added directional corner rounding to ribbon events: first day rounds left, last day rounds right, middle days flat — making multi-day spans visually distinct from adjacent single-day events.
- Normalised all-day event storage to use midnight times and iCal exclusive-end convention, ensuring consistent span calculation across locally created and synced events.
- Fixed event dialog round-trip: loading an all-day event and re-saving no longer adds an extra day to the end date.
- Fixed ribbon resize for all-day events to correctly apply exclusive-end convention.
- Added one-shot database migration to normalise existing all-day events with non-midnight times.

## [1.4.14] - 2026-02-28

### Fixed

- Removed redundant `source_status_message` assignment in settings dialog that triggered a clippy `unused_assignments` warning.
- Fixed CHANGELOG markdown formatting (blank lines around headings and lists) to satisfy MD022/MD032 lint rules.

### Added

- Added `.markdownlint.json` configuration with `siblings_only` for MD024 to support Keep a Changelog duplicate headings.

## [1.4.13] - 2026-02-27

### Changed

- Constrained month-view event chip titles to a single line with width-aware truncation to prevent text overflow across cells.
- Improved month-view right-click interaction so event context menus reliably target the clicked event chip.
- Normalised countdown creation timing for non-recurring multi-day events by resolving canonical event start/end from persistence at countdown-consumption time, ensuring countdowns begin from the first day regardless of where the event was clicked in month/week/workweek views.

## [1.4.12] - 2026-02-27

### Added

- Added a configurable Google sync startup delay setting (default 15 minutes) in Settings, persisted in the database and applied when creating the sync scheduler on app launch.

### Changed

- Extended synced-event filtering to support source-scoped behaviour across day/week/workweek/month views.
- Updated filtering semantics so selecting a source with synced-only disabled shows that source's synced events plus local non-synced events (for example, Den + local).
- Added source-scoped synced ID lookup support in sync mapping services to back view-level filtering and lock/read-only guard behaviour.

## [1.4.11] - 2026-02-27

### Changed

- Unified countdown creation behaviour across day/week/workweek/month/search event surfaces via shared countdown menu-state logic and request handling.
- Added synced-event metadata enrichment for countdown cards by composing description, location, and synced source labels through the existing countdown request pipeline.
- Added one-click countdown creation in Search dialog flows and made synced search results countdown-first (read-only edit disabled, countdown action surfaced directly).
- Extended sync mapping lookups to resolve source names by local event for consistent synced countdown labelling.

## [1.4.10] - 2026-02-27

### Changed

- Reworked week/workweek ribbon layout into stable lane-based rendering so all-day event rows stay consistently aligned across day columns.
- Fixed week view column width calculation to account for scrollbar width, keeping ribbon/header column boundaries aligned with the time grid.
- Constrained ribbon event title rendering to lane width with truncation to prevent long titles from overflowing columns and shifting neighbouring event blocks.
- Normalised ribbon lane slot sizing and top anchoring to remove vertical baseline drift introduced by mixed text/content sizing.

## [1.4.9] - 2026-02-27

### Changed

- Aligned week/workweek ribbon rules to show only all-day events (single-day and multi-day), removing timed-event spillover from the ribbon row.
- Normalised all-day display end-date handling in week/workweek ribbon rendering so exclusive ICS `DTEND` values do not render one extra day.
- Fixed ICS import for events missing `DTEND` by deriving sane defaults from `DTSTART` (timed: +1 hour, all-day: +1 day), preventing malformed multi-year spans from appearing in current weeks.

## [1.4.8] - 2026-02-27

### Changed

- Tightened `🔒 Synced only` filtering so it includes synced events from enabled calendar sources only.
- Fixed recurrence `RRULE` `UNTIL` parsing to handle datetime forms (for example `UNTIL=20210103T023000Z`), preventing expired series from being expanded as active events.

## [1.4.7] - 2026-02-27

### Changed

- Made scheduled Google Calendar sync fully non-blocking for the UI by running scheduler ticks on a background worker with async result polling.
- Made manual `Sync Now` in Settings non-blocking with worker-thread execution and in-dialog progress/result handling.
- Reduced UI-thread overhead by removing high-frequency layout debug logs and throttling scheduler polling/repaint cadence to improve responsiveness.

## [1.4.6] - 2026-02-27

### Added

- New view-level `🔒 Synced only` toggle to show only read-only events imported from calendar sync sources, improving parity checks against Google Calendar during QA.

### Changed

- Improved ICS import robustness for Google feeds by correctly parsing date-only `EXDATE;VALUE=DATE` entries.
- Improved startup UX by delaying the first automatic background sync shortly after app launch, reducing perceived startup lag.

## [1.4.5] - 2026-02-27

### Added

- Stage 1 S7 scheduler and hardening:
  - New background calendar sync scheduler with per-source poll interval handling.
  - Per-source failure isolation so one failing source does not block others.
  - Retry/backoff policy for failing sources with capped delay.
  - Scheduler diagnostics and tests covering interval behaviour, failure isolation, and redaction.

### Changed

- Wired scheduler execution into the app update loop for automatic periodic sync.
- Hardened sync error handling to redact source ICS URLs from stored/propagated error messages.

## [1.4.4] - 2026-02-27

### Added

- Stage 1 S6 synced event read-only protections and visual marking:
  - Synced events now show a lock marker (`🔒`) in day/week/workweek/month event rendering.
  - Synced events now include explicit read-only tooltip/context-menu messaging.
  - Added shared synced-event lookup helpers for UI enforcement paths.

### Changed

- Blocked local edit/delete/move/resize operations for synced events across day/week/workweek/month interactions.
- Added app-level guardrails so synced events cannot be opened for editing from alternate entry points (search, dialog flows, confirmations).
- Added save-time protection and regression tests to prevent synced event updates from dialog state.

## [1.4.3] - 2026-02-27

### Added

- Stage 1 S5 settings UI controls for Google Calendar read-only sync:
  - Add source form (name, private ICS URL, poll interval).
  - Per-source update/delete actions.
  - Manual “Sync now” action with sync result feedback.
  - Status display for last sync outcome and last error.

### Changed

- Added persistent settings dialog UI state so source drafts can be edited safely across frames.

## [1.4.2] - 2026-02-27

### Added

- Stage 1 S4 sync engine foundations:
  - New `CalendarSyncEngine` orchestration for per-source sync runs and batch sync across enabled sources.
  - Source-scoped upsert by (`source_id`, `external_uid`) using `event_sync_map` identity mapping.
  - Deletion reconciliation for mapped events not present in the latest feed payload.
  - Sync run result counters for created/updated/deleted/skipped events.

### Changed

- Extended mapping service with source listing support used by reconciliation (`list_by_source_id`).

## [1.4.1] - 2026-02-27

### Added

- Stage 1 S3 sync pipeline improvements:
  - New cross-platform ICS fetcher (`reqwest` + `rustls`) with timeout, retries, payload size guard, and URL redaction for logs.
  - Metadata-aware ICS import path that captures event `UID` and raw `LAST-MODIFIED` while preserving existing event import APIs.

### Changed

- Improved iCalendar datetime parsing to better handle UTC (`Z`) and `TZID` forms, reducing timezone interpretation issues across Windows and Linux.

## [1.4.0] - 2026-02-27

### Added

- Stage 1 Google Calendar read-only sync foundations:
  - New `calendar_sources` persistence model, validation, and CRUD service for managing multiple Google ICS feeds.
  - New `event_sync_map` model and table with unique (`source_id`, `external_uid`) mapping for deterministic external identity tracking.
  - New `EventSyncMapService` methods for mapping create/lookup/touch/delete operations.
- New schema coverage and service tests for `calendar_sources` and `event_sync_map` tables and mapping behaviour.

## [1.3.0] - 2026-02-27

### Changed

- TCTBP status workflow now includes explicit next-step recommendations (for example `handback`, `handoff`, `ship`, `abort`, or `none`) based on repo state.
- Test code was refactored to satisfy strict clippy checks by using struct initialisers with `..Default::default()` instead of field reassignment after default construction.

## [1.2.0] - 2026-02-27

### Removed

- **Compact mode** from countdown cards — the setting was wired through the UI, database, and service layers but never actually affected rendering. Removed the field from the data model, all SQL queries, the countdown settings dialog, the event editor dialog, and the service API. The database column is retained with its default value to avoid a migration.

## [1.0.21] - 2025-11-29

### Added

- **Undo/Redo System** - Full undo/redo support for event operations:
  - Undo/Redo items in Edit menu with dynamic descriptions
  - Ctrl+Z for undo, Ctrl+Y or Ctrl+Shift+Z for redo
  - Toast notifications showing what was undone/redone
  - Command pattern architecture for extensibility
  - Supports: Create Event, Update Event, Delete Event
  - History limit of 50 operations
  - 6 new unit tests for command system

### Changed

- Edit menu reorganized with Undo/Redo at top, separator before settings

## [1.0.16] - 2025-11-28

### Added

- **Context Menu Template Access** - Create events from templates directly in calendar views:
  - Right-click on empty space in Month, Week, or Day view to see "📋 From Template" submenu
  - Templates listed with hover tooltips showing title and duration
  - Clicking a template creates an event for that specific date/time

### Fixed

- **Keyboard Shortcuts** - View shortcuts (D, M, W, K) no longer interfere while typing:
  - Fixed issue where pressing 'd', 'm', 'w' etc. would change views while typing in dialogs
  - Shortcuts now properly detect when a text input has focus

## [1.0.15] - 2025-11-28

### Added

- **Event Templates** - Save and reuse common event configurations:
  - Templates submenu in Events menu with quick access to saved templates
  - "Manage Templates..." dialog for creating, editing, and deleting templates
  - Templates store: name, title, description, location, duration, category, and color
  - Click a template to instantly create a new event prefilled with template values
  - Database table `event_templates` for persistent storage

## [1.0.14] - 2025-11-28

### Added

- **Event Validation Enhancements** - Non-blocking warnings in the event dialog:
  - Overlap detection: Warns when the event overlaps with existing events
  - Distant past warning: Warns when creating events more than 5 years in the past
  - Warnings displayed in orange/amber (non-blocking - save still allowed)

### Changed

- Export dialog now uses calendar-style date picker matching the event dialog

## [1.0.13] - 2025-11-28

### Added

- **Export Events to iCalendar (.ics)** - Events menu now has Export submenu:
  - "Export All Events..." - Exports all calendar events to a single .ics file
  - "Export Date Range..." - Opens a dialog to select start/end dates for export
  - Quick select buttons for "This Month", "This Year", and "Last 30 Days"
  - Toast notifications for success/failure feedback
- New `export_dialog.rs` module for the date range picker dialog

### Changed

- Reorganized Events menu to group Import and Export operations

## Planning Phase

### Added

- Initial project structure and build configuration
- Comprehensive documentation:
  - PROJECT_PLAN.md - 12-week implementation roadmap
  - ARCHITECTURE.md - System design and patterns
  - MODULARITY.md - Code organization guidelines (max 300 lines per file)
  - TESTING.md - Testing strategy (>90% coverage requirement)
  - UI_SYSTEM.md - Complete UI specifications
  - COUNTDOWN_TIMER_FEATURE.md - Desktop countdown timer widget specs
  - MY_DAY_AND_RIBBON_FEATURES.md - My Day panel and multi-day ribbon specs
- Cargo.toml with all dependencies configured
- Database schema design (7 tables):
  - events - Event storage with recurrence rules
  - reminders - Configurable event reminders
  - settings - Application settings
  - ui_preferences - UI customization and layout preferences
  - column_widths - Per-view column width persistence
  - row_heights - Per-view row height persistence
  - countdown_timers - Desktop countdown timer widget state
- Test infrastructure:
  - Unit test examples (recurrence_frequency_tests.rs)
  - Property-based test examples (recurrence_properties.rs)
  - Test fixtures (mod.rs)
  - Benchmark examples (recurrence_bench.rs)
- Theme assets (light.toml, dark.toml)
- .gitignore configuration
- Dual licensing (MIT OR Apache-2.0)

### Features (Planned)

- Multiple calendar views:
  - Day view - Detailed hourly schedule
  - Work week view - Monday through Friday
  - Full week view - Complete 7-day view
  - Month view - Traditional calendar grid
  - Quarter view - 3-month overview
  - Year view - Annual 12-month display
  - Agenda view - Linear event list
- My Day panel:
  - Sidebar showing selected day's events
  - Configurable position (left/right/hidden)
  - Adjustable width (180-400px)
  - Auto-updates with calendar navigation
- Multi-day event ribbon:
  - Horizontal strip for events spanning 2+ days
  - Multiple display modes (compact/expanded/auto)
  - Progress indicators for ongoing events
  - Keeps main calendar grid uncluttered
- Desktop countdown timer widgets:
  - Drag events to desktop to create countdown timers
  - Always-on-top, movable windows
  - Live countdown updates
  - Auto-dismiss when event starts (optional)
- Event management:
  - Single and repeating events
  - Recurrence patterns: Daily, Weekly, Fortnightly, Monthly, Quarterly, Yearly
  - All-day events
  - Event categories with color coding
- UI customization:
  - Adjustable column widths (drag to resize)
  - Customizable fonts (family, size, weight, style)
  - Resizable row heights
  - Configurable time granularity (15/30/60 minute intervals)
  - Adjustable default event duration (default: 45 minutes)
  - All preferences persist between sessions
- Reminder system:
  - Multiple reminders per event
  - Windows native notifications
  - Snooze functionality
- Drag-and-drop:
  - .ics file import
  - Event rescheduling
  - Event duration adjustment
  - Tear events to desktop for countdown timers
- Theme support:
  - Light and Dark modes
  - Customizable color schemes
  - Theme persistence

## [0.1.0] - 2025-11-06

### Added

- Initial project setup
- Git repository initialized
- Documentation framework established
- Project structure created

---

**Note**: This project is currently in the planning phase. Implementation will begin with Phase 1 (Foundation) following the 12-week roadmap outlined in PROJECT_PLAN.md.
