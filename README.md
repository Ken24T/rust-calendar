# Rust Calendar

A modern, feature-rich cross-platform desktop calendar application built with
Rust and [egui](https://github.com/emilk/egui).

Rust Calendar runs natively on **Linux** and **Windows** from a single codebase,
with local-first data storage and no cloud dependencies.

## Features

### Calendar Views

- **Day** — detailed hourly schedule
- **Work Week** — Monday through Friday
- **Week** — full 7-day view
- **Month** — traditional calendar grid
- **Quarter** — 3-month overview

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

### All-Day Event Ribbon

- Optional ribbon above the time grid in Day, Week and Work Week
- Single-day and multi-day events stay bright through the final day, then dim
  across calendar views

### Countdown Timers

- Tear events from the calendar to create desktop countdown widgets
- Individual floating windows, combined container, or category containers mode
- Always-on-top, persistent countdown display
- View-menu show/hide toggle that preserves each card's saved position when restored
- Category containers with collapsible headers, sort modes, and quick-add
- Four-tier visual inheritance: Global → Template → Category → Card
- Reusable card templates (colours, fonts, default dimensions)
- Per-category layout orientation (Auto, Portrait, Landscape)
- Cross-container drag-and-drop to re-categorise cards
- Choose target container when creating from context menu or event dialog
- Portable layout export/import (JSON) for cross-machine setup transfer

### Customisation

- Light and dark themes with TOML-based theme definitions
- Custom theme creation
- Adjustable column widths (drag to resize)
- Configurable time granularity (15, 30, or 60 minute intervals)
- Adjustable default event duration
- All preferences persisted between sessions

### System Tray

- Optional [minimise on close](docs/USER_GUIDE.md#system-tray) keeps countdowns and sync running. Wayland uses the taskbar.
- Tray context menu (Show Calendar, Exit) and left-click restore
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
- `Ctrl+B` — backup database
- `Left` / `Right` — navigate previous/next period
- `Up` / `Down` — navigate vertically (contextual)
- `Escape` — close dialogs

## Getting Started

### Prerequisites

1. Install Rust (1.89+) from [rustup.rs](https://rustup.rs/)
2. Platform-specific dependencies:

   **Linux** (Debian/Ubuntu/Mint):

   ```bash
  ./scripts/install-linux-build-deps.sh
   ```

  This installs the top-level packages needed for local builds and SHIP verification:
  `build-essential`, `libglib2.0-dev`, `libgtk-3-dev`, `libssl-dev`,
  `libayatana-appindicator3-dev`, and `libxdo-dev`. Apt pulls in the remaining
  GTK, GLib, Cairo, Pango, GDK Pixbuf, and X11 development packages automatically.

  To preview the package plan without changing the machine:

  ```bash
  ./scripts/install-linux-build-deps.sh --dry-run
  ```

   **Windows**: Visual Studio Build Tools with C++ development tools

### Build and Run

```bash
git clone https://github.com/Ken24T/rust-calendar.git
cd rust-calendar

cargo build --release
cargo run --release
```

### Local Installation

After building a release binary, you can install Rust Calendar into your local user profile.

**Linux**:

```bash
./packaging/install.sh
```

**Windows** (current user, no admin rights required):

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
cargo test          # unit + integration + doc-tests
cargo clippy        # lint (zero warnings required)
cargo bench         # criterion benchmarks
```

On Linux, SHIP verification also depends on the system packages installed by
`./scripts/install-linux-build-deps.sh`.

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
- **Recurrence**: [rrule](https://github.com/fmeringdal/rust-rrule) — RFC 5545 compliant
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
