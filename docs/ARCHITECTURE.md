# Architecture

This guide describes the desktop app on the development branch. Use **Help → About** to identify the running build and its database.

## High-Level Overview

Rust Calendar is a desktop application built with egui/eframe (immediate-mode
GUI) and SQLite (via rusqlite, bundled). It follows a layered architecture with
strict separation between domain models, business logic, and presentation.

```text
┌──────────────────────────────────────────┐
│              UI Layer (egui)             │
│         src/ui_egui/                     │
│  Views · Dialogs · Event Editor · Theme  │
└────────────────┬─────────────────────────┘
                 │ calls
┌────────────────▼─────────────────────────┐
│           Service Layer                  │
│         src/services/                    │
│  Events · Settings · Themes · Backup     │
│  Countdown · iCal · PDF · Sync           │
└────────────────┬─────────────────────────┘
                 │ reads/writes
┌────────────────▼─────────────────────────┐
│           Database Layer                 │
│      src/services/database/              │
│        SQLite (rusqlite)                 │
└──────────────────────────────────────────┘

┌──────────────────────────────────────────┐
│           Domain Models                  │
│         src/models/                      │
│  Event · Recurrence · Settings · UI      │
│  Category · Template · Reminder          │
└──────────────────────────────────────────┘
```

## Layer Rules

1. **Models are UI-agnostic** — no egui types in `src/models/`.
2. **Services are UI-agnostic** — no egui types in `src/services/`.
3. **UI calls services, never the reverse.**
4. **Database connections** are owned by the database service. Domain services run queries on those connections.
5. **Utils** (`src/utils/`) are shared helpers available to every layer.

## Module Layout

### Models (`src/models/`)

Pure data types with `#[derive(Clone, Debug, Serialize, Deserialize)]` where
appropriate. No side effects, no I/O.

- `event` — `Event` struct (title, start/end, all-day, category, colour,
  recurrence rule, exceptions)
- `recurrence` — `Frequency` enum (Daily, Weekly, Fortnightly, Monthly,
  Quarterly, Yearly) and recurrence-rule parsing
- `settings` — `Settings` struct (theme, format preferences, view config, card
  dimensions, sync delay)
- `ui` — `ViewConfig`, `ViewType` enum (Day, WorkWeek, Week, Month, Quarter)
- `category` — event category with colour
- `template` — reusable event template
- `reminder` — reminder model
- `calendar_source` — subscription settings and a public URL or protected reference
- `event_sync_map` — external-to-local event ID mapping

### Services (`src/services/`)

Business logic that operates on models and the database. Each service borrows a
`&rusqlite::Connection` and exposes domain operations.

- `database/` — `Database` struct (wraps `rusqlite::Connection`), schema
  creation, migrations
- `event/` — `EventService` with `crud.rs`, `queries.rs`, and `recurrence/`
  (expansion into concrete occurrences: daily, weekly, monthly, yearly parsers)
- `settings/` — load/save `Settings` to/from the database
- `theme/` — TOML-based theme loading from `assets/themes/`
- `backup/` — database backup and restore
- `countdown/` — countdown timer state, persistence, layout, visuals,
  notifications, sync, category management, layout export/import (JSON)
- `calendar_sync/` — ICS and Google API requests, reconciliation and scheduling
- `google_account/` — browser OAuth, loopback callback and token renewal
- `credentials/` — profile-specific items in the desktop credential store
- `outbound_sync/` — outbound queue, retry claims and completion
- `icalendar/` — iCalendar import/export (`.ics` files)
- `pdf/` — PDF calendar export
- `notification/` — cross-platform desktop notifications
- `reminder/` — reminder scheduling
- `category/` — category CRUD
- `template/` — event template CRUD

### UI (`src/ui_egui/`)

The presentation layer. Everything here is egui-specific.

- `app.rs` — `CalendarApp` struct implementing `eframe::App`
- `app/` — app shell, split by concern:
  - `lifecycle.rs` — startup, UI setup, frame updates and exit
  - `context.rs` — `AppContext` (shared DB reference + services)
  - `state.rs` — `AppState` (current date, view, selected events)
  - `menu.rs`, `menu_export.rs`, `menu_help.rs` — menu bar
  - `navigation.rs` — date/view navigation
  - `sidebar.rs` — optional left or right sidebar
  - `frame_events.rs` — one frame of shared event occurrences
  - `shortcuts.rs` — keyboard shortcuts
  - `geometry.rs` — window geometry persistence
  - `status_bar.rs`, `toast.rs`, `confirm.rs`
  - `countdown/` — countdown UI state, rendering, container layout
  - `dialogs/` — app-level dialog triggers
  - `views/` — view dispatch and date picker
- `views/` — calendar view implementations:
  - `day_view.rs`, `week_view.rs` (Week and Work Week), `month_view.rs`
  - `week_columns.rs` — date headers and column positions for both week views
  - `quarter_view.rs` is outside the desktop view selector
  - `day_time_slot.rs`, `time_grid.rs`, `time_grid_cell.rs` — time axis and event bars
  - `slot_interactions.rs` — shared hit testing, resize handles and clicks
  - `event_gesture.rs` — pointer press, preview and release across the grid and ribbon
  - `event_change.rs` — move and resize rules for timed and all-day events
  - `event_helpers.rs`, `event_rendering.rs` — event layout calculations
  - `palette.rs` — event colour scheme
- `event_dialog/` — event create/edit dialog (state, rendering, recurrence,
  widgets)
- `dialogs/` — modal dialogs (backup, categories, countdown categories,
  countdown card templates, export, search, event templates, themes)
- `commands/` — `UndoManager` (undo/redo support)
- `drag.rs`, `resize.rs` — drag and resize types, local times and handle geometry
- `theme.rs` — `CalendarTheme` struct
- `settings_dialog.rs` — settings dialog

A calendar gesture captures the event on pointer press. After the grid has
drawn every cell, the release produces at most one `UpdateEventCommand`.
The app applies it through the same guarded write as Redo. A successful
write refreshes linked countdowns and enters Undo history. If sync has
changed the event or its calendar is no longer writable, the app reports
the failure and preserves the newer data.

### Utils (`src/utils/`)

- `date/` — date arithmetic helpers shared across layers

## Application Lifecycle

```text
main.rs
  │  #![windows_subsystem = "windows"]   ← hides console on Windows release
  │  Configure logging with sensitive HTTP and keyring diagnostics suppressed
  │  CalendarApp::prepare_desktop()      [ui_egui/app/lifecycle.rs]
  │  ├─ Database::open_calendar(path)    ← lock or request existing window
  │  ├─ Back up existing data, then initialise the schema in a transaction
  │  ├─ Move legacy credentials into the desktop store when available
  │  └─ Load settings once and return the display preference and app creator
  │  Choose the Linux display before eframe::run_native creates its event loop
  ▼
CalendarApp::load_ui_with_settings(ctx, database, backend, settings)
  ├─ Use the actual display handle for tray and placement decisions
  ├─ Load CalendarTheme
  ├─ Create AppContext (&'static Database + services)
  ├─ Initialise state: AppState, EventDialogState, CountdownUiState
  ├─ Create CalendarSyncScheduler
  └─ Return CalendarApp

CalendarApp::update(ctx, frame)          [ui_egui/app.rs]
  ├─ Process keyboard shortcuts
  ├─ Render menu bar
  ├─ Share occurrences between the status bar, sidebar and current view
  ├─ Render Day, Week, Work Week or Month
  ├─ Render open dialogs (event editor, settings, etc.)
  ├─ Render countdown windows/container
  └─ Process toast notifications

CalendarApp::on_exit(gl)                 [ui_egui/app/lifecycle.rs]
  └─ Flush pending countdown changes unless recovery failed
```

### Frame data

Each visible frame queries the selected period and upcoming events together
when they overlap. A distant selection uses two bounded queries. The agenda
can include the selected weekend even if Work Week excludes that day. The
calendar applies category and sync filters after sharing the raw results.
Week and Work Week split the same filtered events into ribbon and timed
entries. The app discards the frame data after rendering. This keeps edits
and worker commits visible on the next frame without persistent cache keys.

For weekly, monthly and yearly rules without a count, the recurrence service
skips whole intervals from the original date. It looks back far enough to
include events already in progress. Timed durations use elapsed time and
all-day events use calendar dates. Counted rules still visit prior candidates
so skipped dates and exclusions preserve the end of the series.

### Week and Work Week

`WeekKind::dates` selects dates in calendar order for the event query,
automatic scrolling and rendering. Work Week filters that sequence to the
configured workdays. The first visible date determines the header's ISO
week. The status bar follows the selected date.

One `WeekView` draws both views. `WeekColumns` keeps the same gutter,
spacing and widths for the header, all-day bars, time slots and current
time marker. The views keep distinct drag identities so switching views
cancels a pending drag.

The query spans the first through last visible dates, including any gaps.
Ribbon placement belongs with the week view because a bar occupies only
the columns it covers. Two events that overlap only on a hidden day can
share a row. The shared event helpers still determine the last date of
an event, including the exclusive midnight boundary.

### Calendar sync in Settings

Each time Settings draws a subscription, it reads up to three sync runs
in descending ID order. The newest row supplies the duration and summary.
Both displays agree if a worker saves another run during drawing. The next
frame reads the changes without replacing the user's draft.

`settings_calendar_sync.rs` controls the order of the form and diagnostics.
`settings_calendar_sync/write_back.rs` handles the queue and conflict buttons
for writable sources. These actions can fail independently of history reads.
The sync services still own the database transactions.

### Outlook calendar integration and design review

The source service owns calendar IDs. A new table in
`database/schema_microsoft.rs` binds a Microsoft registration, user and
primary calendar to one source. The schema initializer retains migration
order. No Google, event or queue rows need to be rewritten. Google outbound
operations check the provider when looking up a destination and again when
claiming a write. Outlook sources cannot enter the Google queue. The mapping
service retains the ownership queries so calendar filters and Search
can distinguish a paused appointment from a local event. The shared view
helpers apply this distinction to all calendar views, with a regression
test for a paused work account alongside an active Google subscription.

The sync engine retains routing, diagnostics and existing regression tests.
Microsoft sign-in, storage, Graph reads and event conversion live in
`calendar_sync/microsoft`. The read transport
has a fixed set of Graph endpoints. The separate appointment transport
builds its own URLs from the verified primary calendar and immutable event ID.
The Settings worker handles the browser and keyring off the render thread.
Google and Microsoft use the same single-use loopback listener.

Both the feed and Outlook readers use `engine/snapshot.rs` to reconcile
validated data in one transaction. Only the Outlook reader supplies a
bounded window, so it protects missing events outside that range. Tests
inject paged responses and verify rollback and source isolation with
disposable databases. The [Outlook setup guide](OUTLOOK_SETUP.md) owns
the workflow. The user guide and changelog retain short pointers so the
operating instructions have a single home.

### Outlook editing and recovery

The event service keeps user edits and queue insertion inside the same
transaction. The event dialog offers a destination only for a new event.
Existing edits, drag operations and confirmed deletions pass through the
service guard. The mapping queries use the same eligibility view as the
queue, so pending appointments and meetings stay locked across the UI.

The Microsoft queue lives in `microsoft_changes`. Its foreign keys keep a
pending change tied to the original account and event. A pending update
also stores the original editable fields for local recovery. Deletion
retains the event and countdown until acknowledgment. Backup restoration
disables Outlook editing on the staging copy before loading the calendar.

The sync engine delegates outbound operations to `microsoft/changes`.
The request builder accepts typed appointment operations and limits payloads
to the supported fields. A [create request](https://learn.microsoft.com/en-us/graph/api/calendar-post-events?view=graph-rest-1.0)
reuses its transaction ID on retry. Before an update or deletion, the worker
checks the remote version, organiser and attendees again, then supplies
`If-Match`. A rejected version requires review. Live conditional request
behaviour still needs testing against a disposable appointment.

Acknowledgments update the mapping and remove the queued change in one
transaction. Reconciliation protects pending edits and ignores stale data
from a calendar view fetched immediately after a successful write. Tests
exercise the production request builders through a simulated transport,
including response loss, conflicting versions and an interrupted local
acknowledgment. Manual and scheduled sync refresh linked countdowns
if an Outlook write may have succeeded before a failed download. These
checks stay separate from the Google queue tests.

### Google Calendar event conversion

`calendar_sync/google_api.rs` owns HTTP, pagination, retry delays and sync
token checks. It returns changes only when every page has converted and
the last page supplies a new token. The converters have no HTTP client,
credentials or database connection.

- `google_api/request.rs` builds query windows and maps queued edits to
  event fields. It takes all-day dates from the saved offset, so changing
  desktop time zones cannot move a queued edit to a different day.
- `google_api/response.rs` converts pages and individual responses. A moved
  occurrence keeps its original start as its identity. A deletion can carry
  just the remote ID.
- `google_api/dates.rs` resolves named time zones, offsets and recurrence
  exclusions. It keeps all-day dates separate from timed occurrences.

The sync engine owns the transaction boundary. It fetches and converts
the incoming changes before committing them with the next token. For
outgoing edits, the provider call runs between the queue claim and its
acknowledgement. The engine tests exercise those database effects with
the same converter as the HTTP client. Separate provider fixtures check
the conversion rules without database setup.

### Countdown containers

The combined window and category windows share one rendering path.
`countdown/state/containers.rs` groups borrowed cards and applies actions
after drawing all windows. Each viewport keeps its own layout and drag state.

`container_layout/placement.rs` calculates the expanded size, the visible
size and any change to save. `container.rs` asks the desktop for placement
and sends resize requests on transitions. A temporary monitor fallback
keeps the saved coordinates.

The Cards only design keeps each saved flag with its existing owner in
`countdown/models.rs` and the matching constructors in `service.rs`.
This preserves category ID remapping, card undo and snapshot compatibility.
The shared window uses the global settings row. Storage tests cover upgrades
and independent changes to all three window types.

`app/menu.rs` delegates the recovery menu to `countdown/frame.rs`. That module
also handles temporary adjustments and native moves, keeping presentation
state out of the database. Registering the container background before the
cards lets a gap move the whole window while a card retains its drop targets.

All countdown layouts use `countdown/tooltip.rs` for the text and colours.
The hovered card requests a callout for one frame. After rendering the
countdown windows, the root checks all four sides of the full frame and
prefers the closest position with the least overlap with other calendar
windows. X11 and Windows use a non-activating, click-through viewport.

On Cinnamon Wayland, `countdown/tooltip/wayland.rs` attaches a subsurface
to the window under the pointer. A guest queue borrows the event loop's
display. The surface has an empty input region and uses glyphs from the
card's font atlas. Placement reads the frame and work area through the
same bounded Cinnamon adapter as window restoration. An unchanged hover
reuses the surface without polling Cinnamon. A missing request releases
it. If placement fails, that hover uses the original in-window painter.

On native Cinnamon Wayland, `app/cinnamon.rs` binds the visible layout to
Cinnamon window sequence numbers after startup or a layout change. It
captures positions before retiring a viewport and at exit. The desktop
adapter uses bounded session bus calls to `org.Cinnamon.Eval`. It filters
by process ID, application ID and native client type on reads and moves.
Only numeric identifiers and coordinates enter the script. Title matching
runs locally. An ambiguous layout or unavailable desktop leaves placement
to the compositor. Window origins use desktop coordinates at every zoom.

During login, the session bus can become available before Cinnamon
answers layout requests. Placement retries missing windows at increasing
intervals for about 32 seconds. A signal when Cinnamon acquires its bus
name also wakes placement. Each move returns the sequence numbers of
windows that reached their targets. Only confirmed bindings can update
saved positions. Restoring one late window leaves the others in place.

Cinnamon and Muffin signal changes to monitors and work areas over D-Bus.
A private GLib context receives these signals even with the tray disabled.
With multiple monitors, the app also records positions when focus returns
after a drag. After a display change, the app checks the bound windows
against the new work areas. Temporary positions stay separate from saved
positions. The calendar subtracts its measured frame decorations from the
destination work area before converting the available content size to
egui points.

`container/interaction.rs` uses the same target rectangles to highlight
and accept a drop. The countdown service validates a category's new order
and replaces only its positions in the shared list.

## Database

SQLite with foreign keys enabled. Schema is created on first run and migrated
forward as needed.

### Tables

- `settings` — singleton (id=1) application preferences
- `events` — calendar events
- `categories` — event categories (seeded with defaults)
- `event_templates` — reusable event templates
- `custom_themes` — user-created theme definitions
- `calendar_sources` — source settings, public addresses or private references
- `google_account` — client ID, email, expiry and a desktop credential reference
- `calendar_sync_runs`, `event_remote_metadata`, `outbound_sync_operations`
  and `sync_conflicts` — sync history, remote versions, pending edits and conflicts
- `event_sync_map` — external-to-local event ID mapping for sync
- `google_occurrence_overrides` — original start dates and times of cancelled
  or moved occurrences, keyed by source and remote series
- `countdown_cards` — countdown timer cards (linked to events or standalone)
- `countdown_settings` — countdown global settings (visual defaults, display mode)
- `countdown_card_templates` — reusable card visual templates (colours, fonts,
  default dimensions); seeded "Default" template on first run
- `countdown_categories` — countdown card categories with template reference,
  layout orientation, display order, collapse/sort state, and card dimensions

### Access Pattern

The desktop claims an OS lock beside the canonical database path before
opening SQLite. A second launch requests activation by touching that lock file
and exits. The file remains in place across runs. Only the OS lock determines
ownership. The main connection lives in `AppContext` for the process lifetime.
Sync workers open their own connections with `Database::new` under that owner.

SQLite runs in WAL mode. Countdown saves check the revision loaded with the
cards. Each save compares the current records with the last successful load
or commit. Only changed rows and explicit removals participate in the write.
The revision, card order and new category and template IDs commit together.
A stale save or failed write leaves the previous data intact.

Google sync matches a deletion by calendar source and remote event ID. The
event changes, occurrence overrides and next sync token commit together.
Range expansion skips the original date of a moved or cancelled occurrence.
Keeping these overrides separate from the series prevents them from being
sent back as user edits to the recurrence rule.

The backup service uses SQLite's backup API in both directions. It publishes
checked, standalone snapshots with unique names. Before restore the UI checks
for active sync and sign-in workers and saves pending countdown changes. A
private copy is migrated and checked before the live database is replaced.
A separate safety snapshot supports rollback if verification or reloading
the UI fails. The same window and calendar lock survive the restore.

New backups exclude private feed addresses and Google credentials. A
restored database can reuse a matching local credential at the same path.
See [credential migration and recovery](GOOGLE_OAUTH_SETUP.md#recover-a-connection).

## Cross-Platform Support

- **Linux** uses Secret Service for credentials. X11 and XWayland support
  placement and tray hiding with a working panel. Native Wayland uses
  minimisation and compositor stacking. Cinnamon can restore positions.
  On Wayland, `src/linux_display.rs` checks the local X server and keyboard
  library only when XWayland is requested. An unavailable server or missing
  library leaves the calendar on native Wayland. A command-line selection
  applies to one launch. See [display settings](USER_GUIDE.md#use-xwayland-for-this-calendar).
- **Windows** uses the Windows SDK for desktop resources, Win32 window
  helpers and Credential Manager for secrets.
- **macOS** has a Keychain backend. Desktop builds and packaging are unverified.

Platform-specific code uses `#[cfg(target_os = "...")]` guards. File paths use
`std::path::Path` and the `directories` crate for XDG/AppData resolution.

## Theming

Themes are defined in TOML files under `assets/themes/` (dark and light
presets). Users can also create custom themes via the theme creator dialog; these
are stored in the `custom_themes` database table. The `CalendarTheme` struct
controls all colours used by the UI layer.

## Error Handling

- Application-level errors use `anyhow::Result`
- Library-level error types use `thiserror`
- Runtime diagnostics via `log` macros (`log::info!`, `log::warn!`,
  `log::error!`)
- A database open failure stops normal startup and reports the error.
  The isolated launch check explicitly uses an empty in-memory database.

## Countdown callout design review

Window placement and Wayland drawing have separate modules so the
placement rules can be tested without a compositor. The countdown
state owns only the live display connection and surface for this feature.
The [user guide](USER_GUIDE.md#countdown-timers) keeps hover behaviour
beside the card controls, where readers look for it. The
[changelog](../CHANGELOG.md) retains a single chronological release
history with a short entry for this change.

## Verification

See [testing](TESTING.md#continuous-integration) for native builds and
[modularity](MODULARITY.md) for the advisory design review policy.
