# Rust Calendar — User Guide

This guide covers how to use Rust Calendar, a desktop calendar application for
Linux and Windows.

## Getting Started

When you first launch Rust Calendar, you'll see a month view with today's date
highlighted. The sidebar on the left shows a mini calendar, today's events, and
upcoming events.

Rust Calendar stores events in a local SQLite database. You can use it
offline without an account. Optional subscriptions download events, and
writable Google calendars also send your edits to Google.

## Calendar Views

Switch between views using the **View → Calendar Views** menu or single-key
shortcuts (when no dialog is open):

- **Day** (`D`) — hourly schedule for a single day
- **Week** (`W`) — full 7-day view with time slots
- **Work Week** (`K`) — your chosen weekdays, Monday to Friday by default
- **Month** (`M`) — traditional monthly grid

Navigate between periods with `←` and `→` arrow keys, or press `Ctrl+T` to
jump back to today.

In a narrow window, the calendar filters move below the navigation buttons.
Week and Work Week shorten weekday names as needed to keep the dates in
one row. Hover over a date to see the full day and year, or over a shortened
calendar name or sync message to read it in full.

Month view fits the weeks to the available height. If a day has more
events than fit, the count beside its date shows how many are hidden.
Hover over the count to see those events or click it to open Day view.

## Creating Events

Press `Ctrl+N` or use **Events → New Event…** to open the event dialog.

### Required fields

- **Title** — the event name (required; the Save button is disabled until you
  enter a title)

### Optional fields

- **Location** — where the event takes place (includes a "Open in Google Maps"
  button when filled in)
- **Category** — select from your categories (e.g. Work, Personal, Birthday);
  each category has a colour
- **Description** — free-text notes
- **Date and time** — start and end dates with time pickers; tick **All day** to
  hide the time fields
- **Colour** — custom colour via hex input, colour picker, or preset buttons
  (Blue, Green, Red, Yellow, Purple, Pink)
- **Recurrence** — tick **Repeat this event** to set up repeating events:
  - Frequency: Daily, Weekly, Monthly, Yearly
  - Interval: e.g. "every 2 weeks"
  - Pattern: for Monthly/Yearly — None, First Day, Last Day
  - Days of the week: toggle individual days
  - End condition: after N occurrences or by a specific date
- **Create countdown card** — tick this to create a desktop countdown widget for
  the event (only available for future events)

The dialog will show a warning banner if the event overlaps with existing events.

### Editing events

Double-click an event in any view to open it for editing. For past events, the
date and time fields are read-only. In the event editor and Settings, the
action buttons stay at the bottom while you scroll through the fields.

If the event changes while you are editing it, Save leaves the draft open
and warns you. Copy any text you want to keep, then reopen the event to
review the current version.

### Deleting events

Open an event for editing and click **Delete**. Check the event name before
confirming. Deleting the whole event also removes its linked countdowns.

Use **Edit → Undo** (`Ctrl+Z`) to restore a deleted local event and its
countdown cards during the same session. **Redo** (`Ctrl+Y`) reapplies the
change. Rust Calendar cannot undo a whole-event deletion from a synced
calendar. Check the provider’s recovery options if you need it back.

## Recurring Events

Rust Calendar supports these recurrence patterns:

- **Daily** — every N days
- **Weekly** — every N weeks on selected days
- **Fortnightly** — every 2 weeks
- **Monthly** — every N months (same date, first day, or last day of month)
- **Quarterly** — every 3 months
- **Yearly** — every N years

You can modify one occurrence or the entire series. Renaming the series keeps
its original recurrence rule and skipped dates. Undoing a single local
occurrence edit restores the original date and removes the separate edited
event together. Editing one occurrence on a writable synced calendar sends
two linked changes to the provider. The app cannot undo that pair.

## Sidebar

Toggle the sidebar with `Ctrl+\` or **View → Show Sidebar**.

The sidebar has three sections:

1. **Mini Calendar** — click any date to navigate the main view. Use the arrows
   to move between months. Click the month/year header to jump to today.
2. **Today's Agenda** — up to 5 events for the selected day.
3. **Upcoming Events** — the next 10 events within 30 days.

Click an event title in either list to go to its date. Hover over a shortened
title to read it in full. Event titles, dates and times use the same text size
as the status bar. Adjust both with `Ctrl++` and `Ctrl+-`.

The sidebar is resizable by dragging its edge (150–300 px). You can move it to
the right side in **Edit → Settings → View → Position on right side**.
If the window is too narrow for all seven days, the sidebar temporarily
shrinks. Widen the window to restore your preferred sidebar width.

## All-Day Event Ribbon

Choose **View → Show Event Ribbon** in Day, Week or Work Week. The ribbon
shows all-day events and multi-day bookings that cover a complete local day
from midnight to midnight. Short overnight appointments stay in the grid.

For example, a booking from noon on Friday to noon on Sunday appears
in the ribbon on all three days. The first and last dates show the
original times. Hover over any part of the booking to see both dates and
times. Day view shows the full range and lets you scroll a busy ribbon
separately. Hiding the ribbon returns timed bookings to the grid. Month
view always shows both kinds of events.

An all-day event stays at full brightness through its last day. For example,
a trip from Monday to Wednesday stays bright on all three days until Thursday
begins, when the whole trip dims.

## Countdown Timers

Create a countdown timer for any future event by ticking **Create countdown
card** in the event dialog.

A linked card uses the event name. To give the card its own title,
right-click it, choose **Card settings**, edit **Countdown title** and
choose **Apply**. To follow the event name again, choose **Reset to event
name** and then **Apply**. Changing the card title leaves the event name
and location alone.

Countdown cards appear as small floating windows showing the time remaining
until an event starts. You can:

- Choose individual windows, one shared window or a window for each
  category under **View → Countdown Cards**. The desktop controls stacking
  on native Wayland.
- Click **×** to minimise just that countdown window. Restore it from the
  taskbar or window switcher. The cards stay in their chosen layout.
- To remove a countdown, right-click the card, choose **Delete card** and
  confirm. The calendar event stays in place.
- Hide or show all countdown cards via **View → Show Countdown Cards** without
  losing their saved window positions
- Customise fonts, colours, and dimensions per card
- On X11, XWayland and Windows, disconnecting a monitor temporarily moves
  the calendar and countdown windows onto a connected screen. Reconnecting
  the monitor restores their saved positions. While the monitor is missing,
  moving a recovered window leaves its saved position intact.
- The main window also shrinks temporarily if the saved size is too large
  for a smaller screen or a higher display scale.
- To keep cards on the primary screen, choose **View → Countdown Cards →
  Reset Card Positions**. This resets sizes and positions for individual
  cards, the shared container and category containers. The reset command
  is unavailable on native Wayland.

Hover over a countdown number to see the time remaining, dates and notes.
The callout uses the card's colours. It appears outside the whole
countdown window, including in **Cards only** mode. Near a screen edge
it can switch sides to keep the details in view. Move the pointer away
to dismiss it.

If there's too little room or the desktop can't position the callout,
it appears inside the window. This includes native Wayland desktops
other than Cinnamon. To read a shortened note, right-click the card and
open **Card settings → Event Body**.

With visual warnings enabled, the card pulses red as the target approaches.
At zero it pulses green for ten seconds, then stays green until you dismiss
it or auto-dismiss removes it. Reopening an old card does not restart the pulse.

### Creating from a Context Menu

Right-click any future event in a calendar view and choose **⏱ Create
Countdown**. If you have multiple countdown categories, a submenu appears
listing each category so you can choose the target container.

### Cards only

Right-click a countdown and tick **Cards only** to hide the window frame,
background and toolbar. The card titles stay visible. Each window remembers
its own choice, even when you switch layouts or restart the calendar.

- Drag a standalone card by its title or number.
- Drag the transparent gap between cards or the space around the group
  to move the whole window. Dragging a grouped card still reorders it
  when manual ordering is enabled.
- To resize the window, right-click a card and choose **Show frame**.
  Resize it, then right-click and choose **Finish adjusting**. If you
  exit while adjusting, the window reopens in **Cards only**.

Untick **Cards only** to keep the frame visible. You can also do this
under **View → Countdown Cards → Cards only**. For individual or category
windows, select the corresponding name. The category toolbar preference
stays independent.

### Category Containers

Countdown cards can be organised into named categories (containers). Open
**Edit → Manage Countdown Categories…** to create, edit, or delete categories.

With **Cards only** off, right-click a card and choose **Hide toolbars**
to give the cards more space in all category windows. Right-click again
and choose **Show toolbars** to bring the controls back. The choice survives
a restart. If every category is collapsed, restore the toolbars from
**View → Countdown Cards → Show Category Toolbars**. Collapsed categories
stay folded and reappear when you show the toolbars.

Each category window has these controls when the toolbar is visible.

- Use **▶** or **▼** to expand or collapse the cards in that category.
- **Date** and **Manual** buttons with the active mode highlighted in blue.
  Narrow windows show a single button that switches between the two modes.
- A **➕ quick-add** button to create a new card directly in that container

Select a **template** and **layout orientation** under **Card Defaults**
when editing a category.

**Date** keeps cards in order of event start time. To change their order
in a category, choose **Manual**. Drag a card by its title or number and
drop it on the card whose position you want it to take. A blue line shows
where it will land. With two cards this swaps them. Other categories keep
their positions. In the combined window you can drag cards straight away.

To move a card to another category, drag it onto the category name that
appears along the bottom of its current window. This works in both **Date**
and **Manual** modes. Press **Esc** or release outside the window to cancel.

Collapsing a category keeps its expanded size. Adding or removing cards
adjusts the width in landscape or the height in portrait, including when
the category is collapsed.

### Card Templates

Reusable card templates define colours, fonts, and default card dimensions.
Open **Edit → Manage Card Templates…** to create, edit, or delete templates.

### Visual Inheritance

Card visuals follow a four-tier model:

1. **Global defaults** — base settings for all cards
2. **Template** — reusable set of colours, fonts, and default dimensions;
   selected per-category via the Category Manager
3. **Category overrides** — card dimensions can be overridden per-container
4. **Per-card overrides** — configured in the individual card's settings panel

## Drag and Drop

In Day, Week and Work Week, drag the middle of an appointment to move it
without changing its duration. Drag the top or bottom handle to adjust one
end in 15-minute steps. A resized appointment must last at least 15 minutes.
In Week and Work Week, drag either end of an all-day bar to change its
first or last day.

Press **Esc** or release outside the grid to cancel. Use **Ctrl+Z** to undo
a saved change. Linked countdowns follow the event.

Read-only, past and recurring events cannot be dragged. Open the editor to
change a series or one occurrence. If sync changes the event during a drag,
Rust Calendar keeps the incoming change and asks you to review it. Choose a
different slot if the local time is skipped when daylight saving begins.

You can also **drag `.ics` files** from your file manager into the calendar
window to import events.

## Categories

Manage categories via **Edit → Manage Categories…** or in the event dialog's
category dropdown.

The app ships with default categories (Work, Personal, Birthday, Holiday,
Meeting, Deadline). You can add, rename, recolour, or delete categories.

Filter the calendar to show only specific categories via **View → Filter by
Category**.

## Templates

Save frequently-used event configurations as templates:

1. Create an event with the settings you want
2. Go to **Events → Templates → Manage Templates…**
3. Templates can be applied when creating new events via **Events → Templates**

## Import and Export

### iCalendar (.ics)

- **Import**: **Events → Import Event…** or drag a `.ics` file into the window
- **Export**: **Events → Export Events →** with options for filtered events, all
  events, or a date range

### PDF

- **Export**: **File → Export to PDF →** with options for Month View, Week View,
  or All Events

### Backup

Use **File → Manage Backups…** to see the backup folder, restore a snapshot
or delete a copy you no longer need. Each snapshot contains the whole local
calendar, including events, settings and countdowns.

- **Automatic backups** run before database updates when an existing calendar
  opens. The five newest automatic backups are kept. If a startup backup fails,
  the app stops before making schema changes.
- **Manual backups** are available with `Ctrl+B` or **File → Backup Database…**.
  Rust Calendar checks each snapshot before adding it to the list. Manual
  backups, older unclassified copies and safety backups stay until you delete them.
- **Restore** replaces the local calendar. Save any open edits and wait for
  sync or sign-in to finish. Choose **Restore**, then **Confirm Restore**.
  Rust Calendar checks a temporary copy and saves your current calendar as
  `calendar_before_restore_…`. It reloads the restored calendar in the same
  window, clearing open edits and undo history. To undo a restore, select
  the safety copy in Manage Backups.
- **Backup folders** default to `~/.local/share/rust-calendar/backups/` on
  Linux and `%AppData%\rust-calendar\backups\` on Windows. Development calendars
  keep separate backups in `calendar.db.backups` beside their database.

Opening the same calendar again asks the existing window to return. Close
older versions before upgrading. They do not check the new calendar lock.
A `.lock` file beside the database is normal even after exit. The operating
system releases the lock when the process ends.

## Themes

Open **View → Themes → Colour themes** to choose a light or dark version of
red, orange, yellow, green, teal, blue, purple or pink. The original presets
and your custom themes are still under **View → Themes**.

To compare colours, open **Edit → Manage Themes…**. Hover over a tile to
preview it on your calendar. Click to save your choice. The tick marks your
saved theme. **Close** or **Esc** discards any later preview. To personalise
a preset, select it and choose **Create Custom Theme**.

Choosing a theme turns off **Use system theme** for Rust Calendar. To keep
your colour and follow the desktop's light or dark preference, turn it back
on under **Edit → Settings → View**. The calendar checks the preference
when you save settings and when it starts.

## System Tray

In **Edit → Settings → View**, enable **Hide calendar in the tray on close**.
On a Wayland desktop, also [enable XWayland](#use-xwayland-for-this-calendar)
and restart Rust Calendar for tray hiding.

- **×** hides the calendar. Countdown cards stay visible and scheduled
  sync continues. With the setting off, **×** quits the app.
- **−** minimises the calendar to the taskbar as usual.
- **Show Calendar** in the tray brings the calendar back.
- **File → Exit** or **Exit** in the tray quits the app.

On **X11** and **XWayland**, the countdown windows also leave the taskbar
when you click **×**. **Show Calendar** restores the calendar where you
left it and brings back the countdown taskbar entries. A pinned shortcut
stays on the panel until you unpin it. If the tray is unavailable or
disappears, Rust Calendar keeps the window accessible.

On **native Wayland**, **×** requests normal minimisation. **Show Calendar**
asks the desktop to bring the calendar forward. Some desktops highlight
the taskbar button instead. Use the taskbar or window switcher to return.
If the tray menu won’t open, launch Rust Calendar again to request the
existing window.

To start with just the countdowns on **Cinnamon Wayland**, enable
**View → Show Countdown Cards** and the tray option above. Minimise the
calendar with **−**, then choose **Exit** from its tray menu. The next
launch leaves the calendar on the taskbar with the countdowns visible.
Select the calendar on the taskbar to bring it back at the same scale
and window size, including maximisation. Quit with **File → Exit** while
the calendar is visible to have it open visibly next time.

Cinnamon reports the main window's minimised state at exit. On Wayland
desktops where that information is unavailable, use **×** with the tray
option enabled so the app can remember its own minimise request.

### Use XWayland for this calendar

Native Wayland is the default on Wayland desktops. Cinnamon can restore
positions directly. If you want to hide the calendar to a working tray or
need placement on another desktop, open **Edit → Settings → View** and
tick **Use XWayland compatibility mode**.
For hiding, also tick **Hide calendar in the tray on close**. Choose **Save**,
then **File → Exit** and reopen Rust Calendar. The setting applies to this
calendar only. On an X11 desktop the checkbox is disabled because X11
already supports these features. Your saved choice is kept for Wayland.

Check **Help → About → Display**. XWayland appears as **X11**. If the local
X server or its keyboard library is unavailable at startup, the calendar
uses native **Wayland**. Clear the checkbox and restart to switch back.

For one launch from a terminal, use `rust-calendar --x11` to request XWayland
or `rust-calendar --native-wayland` to bypass the saved preference on Wayland.
Fully exit the app first. A second launch asks the existing window to appear
and keeps its current display mode.

## Settings

Open Settings with `Ctrl+S` or **Edit → Settings**. Choose **Save** to apply
your preferences. **Cancel**, **Esc** and the dialog’s **×** discard unsaved
edits and undo the scale and ribbon previews. Signing in, managing a calendar source
and starting a sync are separate actions that take effect immediately.

### Calendar

- **First day of week** — which day starts the week (Sunday by default)

### Work Week

Choose **First day** and **Last day** between Monday and Friday. Choose
the same day for both to show just that day. Work Week keeps the calendar's
week order. If the week starts on Wednesday, the default workdays appear
as Wednesday, Thursday, Friday, Monday and Tuesday. All-day events that
fall entirely on hidden days take up no space above the time grid.

### Time

- **Time format** — 12-hour or 24-hour
- **Date format** — DD/MM/YYYY, MM/DD/YYYY, or YYYY-MM-DD
- **Default event duration** — 15, 30, 45, 60, 90, or 120 minutes
- **Default event start time** — HH:MM

### View

Choose two independent percentages in **Edit → Settings → View**.

- **Calendar scale** changes the calendar, sidebar, menus, dialogs and status bar.
  Status bar text stays slightly smaller than the menus. Hover over the
  percentage on the right for zoom shortcuts. In narrow windows, hover
  over today's event count to see how many events are in the current
  view when that count no longer fits.
- **Countdown scale** changes the size of individual cards, shared windows
  and category windows, including the text and controls. It starts at 100%.
  For example, set the calendar to 150% and keep countdowns at 100% to
  enlarge the calendar without taking up more space with the cards.

Pick a percentage or use **−** and **+** in either row to adjust by 5%
from 80% to 150%. **Reset to 100%** resets just that row. Changes preview
immediately. **Save** keeps both percentages across restarts. **Cancel**
and **Esc** restore the previous values.

Scaling leaves the main window's size alone. Countdown windows grow or
shrink with their contents. If you quit with the calendar maximised, it
opens maximised next time. **Restore** returns to the previous window
size. Quit at that size to keep it for the next launch.

On **Cinnamon with native Wayland**, move and resize your windows, then
choose **File → Exit** or **Exit** in the tray menu. Rust Calendar remembers
where you put the main calendar, individual cards, the shared window and
each category window. Changing the zoom leaves their top-left positions
alone. A window near a screen edge may move inward to fit the work area.

At sign-in, the windows may appear together while Cinnamon starts.
Rust Calendar retries placement automatically. Give the desktop a few
seconds to restore the layout before moving the cards.

If you unplug a monitor or start with it disconnected, Cinnamon moves
the windows to an available screen. The calendar shrinks if needed to
keep the status bar above the panel. Reconnect the monitor to return the
windows to their saved positions and restore the calendar's usual size.

You can also quit while the monitor is disconnected. Leave the windows
where Cinnamon put them to keep their original positions, or move one
before quitting to save a new position. When Cinnamon's placement controls
are unavailable, the desktop chooses the positions and the calendar keeps
the saved ones.

- **Default view** — which view to show on startup
- **Show sidebar** and sidebar position
- **Show week numbers** — in Week and Work Week the header shows the
  ISO week of the first visible date. The status bar always shows the
  selected date's ISO week, which can differ from the header.
- **Show ribbon** — all-day events and bookings covering a complete day
- [Tray and XWayland options](#system-tray) — close behaviour and window placement

### Card (Countdown)

- **Default card width/height** — default size for new countdown cards
- **Auto-create countdown cards on ICS import**
- **Open event dialog when importing/dragging ICS files**

Card visual templates are managed via **Edit → Manage Card Templates…** and
assigned per-category in **Edit → Manage Countdown Categories…**.

### Calendar Sync

For a Microsoft work account, see [Connect Outlook](OUTLOOK_SETUP.md).
The pilot starts paused and offers a seven-day preview. You can enable
[editing for your standalone appointments](OUTLOOK_SETUP.md#edit-standalone-appointments)
separately on each Outlook calendar. New events default to local storage.

#### Add a Google calendar

Open **Settings → Calendar Sync**. A private ICS subscription can
download events without Google sign-in. Unlock your desktop credential
store before adding a private link.

1. Select **Add Google calendar** and enter a **Calendar name**.
   In Google Calendar, open the calendar's settings and copy its secret
   address in iCal format. Paste it into **Private link (ICS)**.
2. Set **Check every** to choose how often to sync. **Include events**
   sets how many days to look back and ahead.
3. Leave **Send edits to Google** clear for a read-only subscription.
   To send edits, [connect your Google account](GOOGLE_OAUTH_SETUP.md#sign-in-and-check-the-connection)
   first, check the email and tick the box.
4. Select **Add calendar**. The subscription can sync automatically.

The wait at the top of **Calendar Sync** applies once when the app starts.
Choose **Save** to keep that preference.

#### Change or check a subscription

Each saved Google calendar starts as a single row showing access, sync
frequency or **Paused**, and any sync warnings. Select the row to see
the last successful sync and the controls for that calendar. Open
**Sync history** for the last three attempts in local time.

Select the row again to collapse it. Each calendar opens independently.
If the row shows **Editing**, expand it to continue your draft. Choose
**Update** before closing Settings to keep your changes.

- Choose **Edit calendar** to make changes. Leave **Private link (ICS)**
  blank to keep the saved link. **Update** applies your changes immediately.
  **Cancel edit** discards unsaved changes. If the controls are unavailable,
  wait for sync or sign-in to finish.
- **Preview Sync** shows incoming changes without applying them or sending
  your edits. Automatic sync can run without a preview.
- **Sync Now** runs a sync using the saved settings. A writable calendar
  can send queued edits to Google.
- If a private link is missing, enter the original calendar's address and
  select **Update**. Choose **Reconnect same calendar** only if you can
  verify the address. Unsent edits could go to that calendar. For a
  different calendar, use **Add Google calendar**.

#### Pause or remove a subscription

Expand the calendar you want to change and choose **Edit calendar**.

- To **pause**, clear **Sync this calendar** and select **Update**. Leave
  **Send edits to Google** unchanged. Your unsent edits stay queued.
  Linked events are read-only while paused. To resume, tick **Sync this
  calendar** and select **Update**.
- To switch to **read-only**, finish pending pushes and resolve conflicts
  first. Then clear **Send edits to Google** and select **Update**.
- To **remove**, select **Remove…** and check the calendar name. **Cancel**
  keeps the source. **Remove source** keeps local events and leaves Google
  events unchanged, but discards this source's links, unsent edits and
  conflicts.

#### Feed checks

An ICS subscription must supply a complete iCalendar 2.0 feed of at most
5 MiB. Each event needs a title, a start and a unique identifier. Exceptions
can share the identifier when they have distinct recurrence IDs. If a download
is cut short or validation fails, the calendar keeps the previous events.
Check the latest error in Settings before retrying.

A valid empty feed starts the usual removal grace period. An event must still
be absent from a successful download after three polling intervals or 30
minutes, whichever is longer, before the app removes it. An event outside the
selected date range still counts as present when it remains in the feed.

On a writable calendar, **Keep Remote** discards the conflicting local
change. **Retry Local** queues it for the next sync. If the local change
was a deletion, retrying can delete the event from Google.

For recovery steps, see [Restore a missing private link](GOOGLE_CALENDAR_STAGE2_OPERATIONS.md#restore-a-missing-private-link)
and [Retry Failed Pushes](GOOGLE_CALENDAR_STAGE2_OPERATIONS.md#retry-failed-pushes).
Use **Disconnect Broken Mapping** only for a missing remote event ID when
you want to keep the local event without its Google link.

## Keyboard Shortcuts

- `Ctrl+N` — new event
- `Ctrl+F` — search events
- `Ctrl+T` — go to today
- `Ctrl+S` — open settings
- `Ctrl++` or `Ctrl+=` — increase calendar scale by 5%
- `Ctrl+-` — decrease calendar scale by 5%
- `Ctrl+0` — reset calendar scale to 100%
- `Ctrl+B` — backup database
- `Ctrl+Z` — undo
- `Ctrl+Y` or `Ctrl+Shift+Z` — redo
- `Ctrl+\` — toggle sidebar
- `D` — Day view
- `W` — Week view
- `K` — Work Week view
- `M` — Month view
- `Left` / `Right` — previous / next period
- `Up` / `Down` — navigate up / down (contextual)
- `Escape` — close the current dialog

The scale shortcuts save immediately in the main window. While Settings
is open, they change the preview until you choose **Save** or **Cancel**.

Single-key shortcuts (`D`, `W`, `K`, `M`, arrows) are only active when no
dialog is open and you are not typing in a text field.

## Check the running build

Choose **Help → About** to see the package version, Git revision, compiler,
SQLite version, display backend and active calendar file. A revision ending
in `-modified` indicates local changes when the app was built. XWayland
windows appear as X11. A debug build normally opens `calendar.db` in its
working folder. Check the path before entering data or restoring a backup.

## Data Storage

The installed app stores your calendar locally.

- **Database** — SQLite file in your system's app data directory
- **Themes** — built-in themes in `assets/themes/`, custom themes in SQLite
- **Backups** — timestamped snapshots in the [backup folder](#backup)
- **Credentials** — Google tokens, the client secret and private feed
  addresses in your desktop keyring

Countdown cards, layouts, categories and templates live in the calendar
database. If you still have a legacy `countdowns.json` file, only the
installed calendar can import it. Rust Calendar keeps existing countdowns
and settings. A successful import preserves the original as
`countdowns.json.migrated` when possible. A failed import leaves the file
available for retry. A backup with an unreadable card date cannot replace
your calendar.

Backups include events and account details, including cached Outlook
appointments. New backups omit Microsoft and Google tokens, the Google
client secret and private subscription addresses. Keep older backups
private as they may contain these credentials. After restoring or moving a
database you may need to reconnect your accounts and re-enter private links.

No data is sent to any Rust Calendar server. If you enable Google Calendar
sync, the app communicates directly with Google services that you explicitly
configure, either through read-only ICS URLs or through the writable Google API
flow for a linked account. Outlook sign-in and calendar reads use Microsoft
Entra and Microsoft Graph directly.
