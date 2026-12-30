# Rust Calendar — Features

A summary of the features available in Rust Calendar.

## Calendar Views

- **Day** — hourly schedule for a single day with time grid
- **Work Week** — time slots for your chosen weekdays, Monday to Friday by default
- **Week** — full 7-day view with time slots
- **Month** — traditional monthly calendar grid

## Event Management

- Create, edit, and delete events with title, location, description, category,
  and custom colour
- **Recurring events**: daily, weekly, fortnightly, monthly, quarterly, yearly,
  and custom intervals
- Edit single occurrences or entire series
- Overlap detection warnings
- Colour-coded categories with default and custom categories
- Event templates for frequently-used configurations
- Event validation (title required, date constraints)

## My Day Sidebar

- Mini calendar for quick date navigation
- Today's events list (up to 5, with click-to-navigate)
- Upcoming events within 30 days
- Resizable (150–300 px), dockable left or right
- Toggle with `Ctrl+\`

## Event Ribbon

- Show all-day events and timed bookings covering a complete local day
  above the Day, Week and Work Week time grids
- Hover over any part of a timed booking to see its original start and finish
- Scroll a busy Day ribbon separately from the time grid
- Dim completed all-day events across calendar views after their final day

## Countdown Timers

- Desktop countdown widgets for upcoming events
- Individual windows, one shared window or a window for each category
- Closing a countdown window minimises it and preserves its cards and layout
- Show or hide cards from the View menu without losing their layout.
- Customisable accent colours, font sizes, and dimensions
- Always-on-top option where supported by the window manager
- Auto-create on ICS import (optional)

## Drag and Drop

- Move events between time slots and days (Day, Week, Work Week views)
- Drag `.ics` files from the file manager to import events
- Event duration preserved during moves

## Resize

- Drag the top or bottom edge of an event to change its start or end time
- Works in Day, Week, and Work Week views

## Import and Export

- **iCalendar (.ics)**: import and export individual events, filtered sets, date
  ranges, or all events
- **PDF export**: month view, week view, or full event list
- **Database backup**: timestamped SQLite copies with one-click restore

## Themes

- Built-in light and dark themes (TOML-based)
- Custom theme creator with live preview
- System theme auto-detection (follow OS light/dark preference)

## Card Templates

- Reusable visual templates for countdown cards (colours, fonts, default dimensions)
- Manage via Edit → Manage Card Templates…
- Assign templates per-category in the Category Manager
- Per-category layout orientation: Auto, Portrait, or Landscape
- Four-tier visual inheritance: Global → Template → Category → Card
- Built-in "Default" template seeded on first run

## Settings

- [Calendar and countdown scales](USER_GUIDE.md#view) with independent
  live previews and saved percentages for the calendar and card windows
- First day of week and work week boundaries
- 12-hour or 24-hour time format
- Date format (DD/MM/YYYY, MM/DD/YYYY, YYYY-MM-DD)
- Default event duration and start time
- Default calendar view
- Sidebar position and visibility
- ISO week numbers
- Countdown card default dimensions
- Google and Outlook sync settings and status

## Google Calendar Sync

- Read-only ICS sync for configured Google Calendar feeds
- Writable Google Calendar API sync for linked Google accounts
- [Browser sign-in and desktop credential storage](GOOGLE_OAUTH_SETUP.md)
  for Google tokens and private subscription links
- Local-to-Google CRUD for writable synced events
- Google-to-local incremental sync for remote changes
- Recurrence, detached instance, and exception round-trip handling
- Conflict tracking and manual retry/keep-remote resolution flow
- Adaptive quota backoff with explicit `backoff` status
- Recent sync-run audit history and outbound queue visibility in settings
- Broken-mapping recovery tools, including manual disconnect for stale links

## Microsoft 365 calendar pilot

- [Connect a primary work calendar](OUTLOOK_SETUP.md) alongside Google.
- Preview seven days before enabling sync. Editing starts off for each account.
- Create, edit and delete your own standalone appointments. Review pending changes in Settings.
- Meetings, recurring events and private appointments stay read-only.

## System Tray

- On Windows, X11 and XWayland, closing the calendar can hide it to a working tray.
- Cinnamon can restore the calendar and countdown positions on native
  Wayland. XWayland is optional for desktops that lack this support.
- Native Wayland requests minimisation. Restore the window from the taskbar
  or window switcher. Tray support varies by desktop.
- On Cinnamon Wayland, exiting while minimised restores the calendar to
  the taskbar on the next launch. Enabled countdowns open independently.
- Countdown cards, notifications and scheduled sync continue in the background.
- See [tray settings and recovery](USER_GUIDE.md#system-tray).

## Notifications

- Cross-platform desktop notifications for event reminders
- Multiple reminders per event
- Snooze functionality

## Undo / Redo

- Undo and redo for event modifications
- `Ctrl+Z` / `Ctrl+Y` or `Ctrl+Shift+Z`

## Search

- Full-text search across event titles and descriptions (`Ctrl+F`)

## Keyboard-Driven Navigation

- Single-key view switching (`D`, `W`, `K`, `M`)
- Arrow key period navigation
- Shortcut keys for all common actions

## Cross-Platform

- Runs natively on Linux and Windows from a single codebase
- Local-first — no cloud, no accounts, no telemetry
- SQLite database with automatic backup support
