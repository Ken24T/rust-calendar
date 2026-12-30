# Rust Calendar

A modern, feature-rich cross-platform desktop calendar application built with
Rust and [egui](https://github.com/emilk/egui).

Rust Calendar runs natively on **Linux** and **Windows** from a single codebase,
with local-first data storage and no cloud dependencies.

## Features

### Calendar Views

- **Day** — detailed hourly schedule
- **Work Week** — your chosen weekdays, Monday to Friday by default
- **Week** — full 7-day view
- **Month** — traditional calendar grid

### Event Management

- Create, edit, and delete single or recurring events
- Complex recurrence patterns: daily, weekly, fortnightly, monthly, quarterly,
  yearly, and custom intervals
- Edit individual occurrences or entire series
- Colour-coded categories and event templates
- Event notes and location tracking
- Drag-and-drop `.ics` file import
- iCalendar (`.ics`) import and export

### My Day Panel

- Sidebar showing the selected day's events in chronological order
- Configurable positioning (left, right, or hidden) and adjustable width
- Auto-updates as you navigate the calendar

### Event Ribbon

- Show all-day events and bookings covering a complete local day above
  the time grid in Day, Week and Work Week
- Keep the original start and finish times for multi-day bookings
- All-day events stay bright through the final day, then dim across views

### Countdown Timers

- Tear events from the calendar to create desktop countdown widgets
- Individual floating windows, combined container, or category containers mode
- Floating countdowns remember their sizes. Cinnamon on native Wayland,
  X11 and Windows also support restoring window positions.
- Category containers with collapsible headers, sort modes, and quick-add
- Four-tier visual inheritance: Global → Template → Category → Card
- Reusable card templates (colours, fonts, default dimensions)
- Per-category layout orientation (Auto, Portrait, Landscape)
- Cross-container drag-and-drop to re-categorise cards
- Choose target container when creating from context menu or event dialog
- Portable layout export/import (JSON) for cross-machine setup transfer

### Customisation

- [Separate scales](docs/USER_GUIDE.md#view) for the calendar and countdown
  cards, each adjustable from 80% to 150%
- Light and dark themes with TOML-based theme definitions
- Custom theme creation
- Adjustable column widths (drag to resize)
- Configurable time granularity (15, 30, or 60 minute intervals)
- Adjustable default event duration
- All preferences persisted between sessions

### System Tray

- Optional [minimise on close](docs/USER_GUIDE.md#system-tray) keeps countdowns and sync running.
- Native Wayland uses the taskbar. [XWayland](docs/USER_GUIDE.md#use-xwayland-for-this-calendar)
  supports tray hiding and saved window positions after restart.
- Use **Show Calendar** or **Exit** from the tray menu where supported.
- Countdown cards remain visible while the main window is hidden
- Cross-platform support (Windows and Linux)

### Calendar safety

- One app instance per calendar. Opening it again asks the existing window to return.
- Verified backups include committed edits. Restore keeps a safety copy and
  reloads the open calendar. See [Backup](docs/USER_GUIDE.md#backup).

### Reminders and Notifications

- Multiple configurable reminders per event
- Cross-platform desktop notifications
- Snooze functionality

### Keyboard Shortcuts

- `Ctrl+N` — new event
- `Ctrl+T` — go to today
- `Ctrl+S` — open settings
- `Ctrl++` or `Ctrl+-` — adjust calendar scale, with `Ctrl+0` to reset
- `Ctrl+B` — backup database
- `Left` / `Right` — navigate previous/next period
- `Up` / `Down` — navigate vertically (contextual)
- `Escape` — close dialogs

### Google Calendar

Read-only subscriptions use an ICS address. For writable calendars, see
[Google sign-in](docs/GOOGLE_OAUTH_SETUP.md). On Mint, unlock your login
keyring for private subscriptions and Google credentials.

### Microsoft 365 work calendars

The [Outlook pilot](docs/OUTLOOK_SETUP.md) adds each work account’s primary
calendar alongside Google. Preview in read-only mode, then optionally enable
creating, editing and deleting your own standalone appointments.

## Getting Started

### Prerequisites

Install [Rust](https://rustup.rs/) 1.89 or later. Windows builds need Visual
Studio Build Tools with the C++ workload and Windows SDK.

On Debian, Ubuntu or Linux Mint, preview the package plan first.

```bash
./scripts/install-linux-build-deps.sh --dry-run
```

Run `./scripts/install-linux-build-deps.sh` to install the compiler tools,
pkg-config, GTK 3, GLib, OpenSSL, Ayatana and X11 development dependencies.
The helper also installs `libxkbcommon-x11-0` for X11 and XWayland startup.
This step uses sudo. The calendar installer runs as your regular user.

### Build and Run

```bash
git clone https://github.com/Ken24T/rust-calendar.git
cd rust-calendar
cargo build --release --locked
cargo run --release --locked
```

A debug build opens `calendar.db` in its working directory. A release build
uses the user data directory. **Help → About** shows the actual file path,
Git revision, compiler, display backend and SQLite version. On Linux, use
`target/release/rust-calendar --version` to identify a build without opening
a calendar.

### Local Installation

#### Linux

```bash
./packaging/install.sh
./packaging/install.sh --validate
```

The installer checks the executable and shared libraries before replacing
`~/.local/bin/rust-calendar`. In a graphical session a test window briefly
renders an empty calendar. If you installed over SSH without a display, run
`--validate` after signing in to the desktop. An open app continues running
the old executable until you choose **File → Exit** and reopen it.

Use `./packaging/install.sh --rollback` to restore the previous distinct
executable. Rollback leaves the database, backups and keyring untouched.
An older build may lack the database lock or support for protected links.
Exit the running calendar first and check compatibility before opening a
newer database with an older build. Use `--uninstall` to remove the app,
its rollback copy, icon and menu entry. Calendar data stays in place.

#### Windows

The installer runs for the current user without administrator rights.

```powershell
powershell -ExecutionPolicy Bypass -File .\packaging\install-windows.ps1
```

To validate an existing Windows install:

```powershell
powershell -ExecutionPolicy Bypass -File .\packaging\install-windows.ps1 -Validate
```

The Windows installer places `rust-calendar.exe` under `%LOCALAPPDATA%\Programs\Rust Calendar\` and creates a Start Menu shortcut for the current user.

### Running Tests

```bash
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo bench --locked
```

See [desktop checks and profiling](docs/TESTING.md#continuous-integration) for the installer and view tests.

## Project Structure

```text
rust-calendar/
├── src/
│   ├── main.rs          # Binary entry point
│   ├── lib.rs           # Library root
│   ├── models/          # Domain entities (event, recurrence, reminder, settings)
│   ├── services/        # Business logic (database, events, backup, themes, etc.)
│   ├── ui_egui/         # egui UI layer (views, dialogs, event editor, app shell)
│   └── utils/           # Shared helpers (date arithmetic)
├── tests/               # Integration tests
├── benches/             # Criterion performance benchmarks
├── assets/themes/       # Theme definitions (dark.toml, light.toml)
├── docs/                # Architecture, design, and planning documents
├── packaging/           # Linux desktop assets and Windows install scripts
└── Cargo.toml           # Project configuration
```

## Technology Stack

- **GUI**: [egui/eframe](https://github.com/emilk/egui) — immediate-mode, cross-platform
- **Database**: SQLite via [rusqlite](https://github.com/rusqlite/rusqlite) (bundled)
- **Date/Time**: [chrono](https://github.com/chronotope/chrono)
- **Recurrence** — [local expansion of recurring events](src/services/event/recurrence/mod.rs) for supported iCalendar rules
- **Notifications**: [notify-rust](https://github.com/hoodie/notify-rust) (Linux), Windows toast API
- **Data Paths**: [directories](https://github.com/dirs-dev/directories-rs) — XDG/AppData resolution

## Documentation

- [User Guide](docs/USER_GUIDE.md) — how to use the application
- [Features](docs/FEATURES.md) — concise feature summary
- [docs/README.md](docs/README.md) — full index of all project documentation

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for development setup, coding standards,
branching conventions, and the pull request process.

## Licence

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE),
at your option.
