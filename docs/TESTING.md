# Testing Guidelines

## Testing Philosophy

> "If it's not tested, it's broken." - Murphy's Law of Software Development

Every line of production code should be covered by tests. Testing is not optional—it's a core part of development.

## Testing Hierarchy

### 1. Unit Tests (Primary Focus)

**Location**: `#[cfg(test)] mod tests` blocks within source files

**Purpose**: Test individual functions, methods, and modules in isolation

**Characteristics**:

- Fast (< 1ms per test)
- No external dependencies (mock everything)
- Test one thing at a time
- Should constitute 70-80% of all tests

**Example**:

```rust
// In src/models/recurrence/mod.rs
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fortnightly_interval() {
        let freq = Frequency::Fortnightly;
        let (_, interval) = freq.to_rrule_params();
        assert_eq!(interval, 2, "Fortnightly should have interval of 2 weeks");
    }

    #[test]
    fn test_quarterly_interval() {
        let freq = Frequency::Quarterly;
        let (_, interval) = freq.to_rrule_params();
        assert_eq!(interval, 3, "Quarterly should have interval of 3 months");
    }
}
```

### 2. Integration Tests

**Location**: `tests/`

**Purpose**: Test interactions between multiple components

**Characteristics**:

- Slower (< 100ms per test)
- May use real database (in-memory or temporary)
- Test workflows and component interactions
- Should constitute 15-20% of all tests

**Example**:

```rust
// tests/integration/event_workflow_tests.rs
use rust_calendar::services::event::EventService;
use rust_calendar::models::event::Event;
use tempfile::TempDir;

#[test]
fn test_create_and_retrieve_event() -> Result<()> {
    // Setup
    let temp_dir = TempDir::new()?;
    let db_path = temp_dir.path().join("test.db");
    let service = EventService::new(&db_path)?;
    
    // Create event
    let event = Event::builder()
        .title("Team Meeting")
        .start(Utc::now())
        .build()?;
    
    let created_event = service.create(event)?;
    let event_id = created_event.id.unwrap();
    
    // Retrieve event
    let retrieved = service.find_by_id(event_id)?;
    
    // Assert
    assert!(retrieved.is_some());
    assert_eq!(retrieved.unwrap().title, "Team Meeting");
    
    Ok(())
}
```

### 3. Property-Based Tests

> **Note**: Property-based tests were used during early development and have
> since been removed. The patterns below remain as guidance if property tests
> are reintroduced in future.

**Location**: `tests/property/` (if reintroduced)

**Purpose**: Test invariants and properties with random inputs

**Characteristics**:

- Discovers edge cases automatically
- Uses `proptest` crate
- Slower but comprehensive
- Should constitute 5-10% of all tests

**Example**:

```rust
// tests/property/recurrence_properties.rs
use proptest::prelude::*;
use chrono::{NaiveDate, Duration};
use rust_calendar::models::recurrence::*;

proptest! {
    #[test]
    fn test_fortnightly_always_14_days_apart(
        year in 2020..2030i32,
        month in 1..=12u32,
        day in 1..=28u32,
    ) {
        let start_date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let rule = RecurrenceRule::new(Frequency::Fortnightly);
        
        let occurrences = calculate_occurrences(&rule, start_date, 5);
        
        // Property: Each occurrence should be exactly 14 days after previous
        for window in occurrences.windows(2) {
            let diff = window[1].signed_duration_since(window[0]);
            prop_assert_eq!(diff, Duration::days(14));
        }
    }
    
    #[test]
    fn test_quarterly_always_same_day_of_month(
        year in 2020..2030i32,
        month in 1..=12u32,
        day in 1..=28u32,
    ) {
        let start_date = NaiveDate::from_ymd_opt(year, month, day).unwrap();
        let rule = RecurrenceRule::new(Frequency::Quarterly);
        
        let occurrences = calculate_occurrences(&rule, start_date, 4);
        
        // Property: All occurrences should have same day of month
        let expected_day = start_date.day();
        for occurrence in occurrences {
            prop_assert_eq!(occurrence.day(), expected_day);
        }
    }
}
```

### 4. Benchmark Tests

[The recurrence benchmark](../benches/recurrence_bench.rs) uses the same
SQLite lookup and recurrence expansion as the calendar. It compares daily,
fortnightly and quarterly events that start in the test month with series
that started ten years earlier. Each case checks the number of occurrences
in a four-week window before timing the query. The in-memory database setup
is outside the timed loop.

Run the six checks once or measure them in an optimized build.

```bash
cargo test --locked --bench recurrence_bench
cargo bench --locked --bench recurrence_bench
```

For rendering costs including the status bar, sidebar and active grid, see
[Profile calendar views](#profile-calendar-views).

## Test Organisation

### Inline Unit Tests

Unit tests live as `#[cfg(test)] mod tests` blocks within the source file they
test. This keeps tests close to the code they verify and simplifies navigation.

```rust
// src/models/recurrence/mod.rs
pub fn calculate_interval(freq: &Frequency) -> u32 {
    // ...
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_interval_fortnightly() {
        assert_eq!(calculate_interval(&Frequency::Fortnightly), 2);
    }
}
```

### Integration Tests

Integration tests live in `tests/` and test interactions between multiple
components, typically using a real in-memory SQLite database.

### Descriptive Test Names

Use the pattern: `test_<what>_<when>_<expected>`

**Good Examples**:

```rust
#[test]
fn test_fortnightly_interval_returns_two()
#[test]
fn test_event_validation_fails_when_end_before_start()
#[test]
fn test_quarterly_occurrences_skip_february_29_on_non_leap_years()
```

**Bad Examples**:

```rust
#[test]
fn test1()
#[test]
fn test_frequency()
#[test]
fn it_works()
```

### Reusable Test Helpers

Create helper functions within `#[cfg(test)]` modules or in test utility files:

```rust
// tests/fixtures/mod.rs
pub mod events {
    use rust_calendar::models::event::Event;
    use chrono::Utc;
    
    pub fn sample_event() -> Event {
        Event::builder()
            .title("Sample Event")
            .start(Utc::now())
            .build()
            .unwrap()
    }
    
    pub fn fortnightly_event() -> Event {
        Event::builder()
            .title("Fortnightly Meeting")
            .start(Utc::now())
            .recurrence(RecurrenceRule::new(Frequency::Fortnightly))
            .build()
            .unwrap()
    }
    
    pub fn quarterly_event() -> Event {
        Event::builder()
            .title("Quarterly Review")
            .start(Utc::now())
            .recurrence(RecurrenceRule::new(Frequency::Quarterly))
            .build()
            .unwrap()
    }
}
```

## Testing Best Practices

### 1. AAA Pattern (Arrange, Act, Assert)

```rust
#[test]
fn test_create_fortnightly_event() {
    // Arrange
    let title = "Bi-weekly Standup";
    let start = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
    
    // Act
    let event = Event::builder()
        .title(title)
        .start(start)
        .recurrence(RecurrenceRule::new(Frequency::Fortnightly))
        .build()
        .unwrap();
    
    // Assert
    assert_eq!(event.title, title);
    assert!(event.recurrence.is_some());
    assert_eq!(event.recurrence.unwrap().frequency, Frequency::Fortnightly);
}
```

### 2. Test Edge Cases

Always test boundary conditions:

```rust
#[test]
fn test_fortnightly_on_leap_year() {
    // Test Feb 29 on leap year
}

#[test]
fn test_quarterly_crosses_year_boundary() {
    // Start in December, ensure next occurrence is in March
}

#[test]
fn test_fortnightly_with_dst_transition() {
    // Test daylight saving time transitions
}

#[test]
fn test_quarterly_on_month_with_31_days() {
    // Jan 31 → April 30 (not May 1)
}
```

### 3. Test Error Conditions

```rust
#[test]
fn test_invalid_event_returns_error() {
    let result = Event::builder()
        .title("")  // Invalid: empty title
        .build();
    
    assert!(result.is_err());
    assert!(matches!(result.unwrap_err(), ValidationError::EmptyTitle));
}

#[test]
#[should_panic(expected = "End time must be after start time")]
fn test_event_with_end_before_start_panics() {
    Event::builder()
        .start(Utc::now())
        .end(Utc::now() - Duration::hours(1))
        .build()
        .unwrap();
}
```

### 4. Use Parameterized Tests

Use `test-case` crate for similar tests with different inputs:

```rust
use test_case::test_case;

#[test_case(Frequency::Daily, 1)]
#[test_case(Frequency::Weekly, 1)]
#[test_case(Frequency::Fortnightly, 2)]
#[test_case(Frequency::Monthly, 1)]
#[test_case(Frequency::Quarterly, 3)]
#[test_case(Frequency::Yearly, 1)]
fn test_frequency_interval(freq: Frequency, expected: u32) {
    let (_, interval) = freq.to_rrule_params();
    assert_eq!(interval, expected);
}
```

### 5. Mock External Dependencies

Use `mockall` for mocking:

```rust
#[cfg(test)]
mod tests {
    use mockall::predicate::*;
    use mockall::mock;
    
    mock! {
        pub EventRepository {}
        
        impl EventRepository for EventRepository {
            fn create(&self, event: &Event) -> Result<i64>;
            fn read(&self, id: i64) -> Result<Option<Event>>;
        }
    }
    
    #[test]
    fn test_event_service_creates_event() {
        let mut mock_repo = MockEventRepository::new();
        mock_repo
            .expect_create()
            .with(predicate::always())
            .times(1)
            .returning(|_| Ok(1));
        
        let service = EventService::new(mock_repo);
        let result = service.create(sample_event());
        
        assert!(result.is_ok());
    }
}
```

### 6. Use Temporary Files for Database Tests

```rust
use tempfile::TempDir;

#[test]
fn test_database_operations() -> Result<()> {
    let temp_dir = TempDir::new()?;
    let db_path = temp_dir.path().join("test.db");
    
    let db = Database::new(&db_path)?;
    // Test operations...
    
    // temp_dir automatically cleaned up when dropped
    Ok(())
}
```

## Test Coverage

All new non-trivial logic should include tests. Critical modules (recurrence
expansion, database operations, date arithmetic) should have thorough coverage.

```bash
# Install tarpaulin
cargo install cargo-tarpaulin

# Run coverage
cargo tarpaulin --out Html --output-dir ./coverage

# View coverage report
# Open coverage/index.html in browser
```

### Critical Modules

These modules should have thorough test coverage:

- `src/models/recurrence/` - All recurrence logic
- `src/services/database/` - All database operations
- `src/models/event/validator.rs` - Event validation
- `src/utils/date/` - Date calculations

## Test Execution

### Run All Tests

```bash
cargo test --all
```

### Run Unit Tests Only

```bash
cargo test --lib
```

### Run Integration Tests Only

```bash
cargo test --test '*'
```

### Run Specific Test

```bash
cargo test test_fortnightly_interval
```

### Run Tests with Output

```bash
cargo test -- --nocapture
```

### Run Tests in Parallel

```bash
cargo test -- --test-threads=4
```

### Run Tests Sequentially (for database tests)

```bash
cargo test -- --test-threads=1
```

Or use `serial_test` crate:

```rust
use serial_test::serial;

#[test]
#[serial]
fn test_database_operation_1() {
    // Runs sequentially
}

#[test]
#[serial]
fn test_database_operation_2() {
    // Runs sequentially
}
```

## Continuous Integration

[Calendar checks](../.github/workflows/calendar.yml) covers Linux and Windows
on stable Rust and the minimum version in `Cargo.toml`. The workflow uses the
lockfile for builds and tests. Stable jobs run Clippy. Linux also checks
formatting, exercises the installer and opens the release build on Xvfb.
Windows checks the executable's version resource against the manifest.

### Reproduce the checks

```bash
cargo fmt --check
cargo build --locked
cargo test --locked
cargo test --locked --bench recurrence_bench
cargo clippy --locked --all-targets -- -D warnings
cargo +1.89.0 test --locked
```

The final command requires the Rust 1.89.0 toolchain. Install Linux build
dependencies as described in [Getting Started](../README.md#getting-started).
The database, OAuth and sync tests use disposable calendars and simulated
provider responses. The manual profile below runs separately.

### Linux installer and desktop

```bash
tests/linux_install.sh
cargo build --release --locked
env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET XDG_SESSION_TYPE=x11 \
  LIBGL_ALWAYS_SOFTWARE=1 dbus-run-session -- xvfb-run -a \
  -s '-screen 0 1400x950x24 -nolisten tcp' \
  tests/linux_install.sh "$PWD/target/release/rust-calendar"
```

The first command uses a temporary home and a small test executable built with
`cc`. It exercises first installation, repeat installation, failed startup,
a failed final rename, a damaged rollback copy, concurrent installation,
rollback and removal. When GIO and D-Bus are available it also launches
the menu entry from a path containing spaces and a percent sign.
The final command also checks the real release executable
and needs `xvfb`, `xauth`, `dbus-daemon` and a software OpenGL driver. The
`--check-launch` flag renders a frame against an empty in-memory calendar.

The Linux dependency helper installs `libxkbcommon-x11-0`. X11 startup
needs it even on a virtual display. The window library loads it at runtime,
so checking the executable with `ldd` alone can miss this dependency.

On Mint with Muffin, the first test below starts a nested compositor with
a private home, D-Bus session and virtual display. It verifies the native
Wayland handle with a missing or invalid X display. The second also needs
`Xwayland` with shared memory support, `mcookie` and a C compiler. It tests
native selection with both displays available, the X11 override, return to
native Wayland and a missing X11 keyboard library. Both tests check that the
in-memory launch created no calendar database file.

```bash
tests/wayland_launch.sh target/release/rust-calendar
tests/wayland_launch.sh target/release/rust-calendar --xwayland
```

The lifecycle test also needs Python 3, `xdotool`, `xwininfo` and `busctl`.
It opens a disposable calendar inside the nested compositor and sends close
requests from the private virtual display. It checks ordinary exit with the
tray disabled. At 150% calendar scale, it maximises the calendar, exits
through the tray while minimised and checks that only the calendar receives
a minimise request on restart. It brings the window back, checks its
maximised width and restores the normal size. Quitting while visible and
restarting again must keep the original dimensions and visibility.
It then minimises twice with countdown windows open. It restores
the calendar through the tray and a second launch, checks tray exit and
verifies the saved window positions and sizes. It changes calendar scale
from 125% to 130%, restarts with the saved percentage and returns to 125%
with the keyboard. The countdown percentage stays at 110% and the
measured card widths stay the same. It checks the Wayland app ID on the
main window, individual cards and shared container against the installed
launcher name (`rust-calendar`). The temporary profile is removed on exit.

```bash
tests/wayland_launch.sh target/release/rust-calendar --lifecycle
```

For native Cinnamon placement, install Cinnamon with nested Wayland
support, `busctl` and PyGObject for the system Python. This test launches
a private Cinnamon session with a 1920 × 1080 monitor. It moves and resizes
the calendar, two individual cards with matching titles, a shared window
and a category window. It checks actual frame positions and content sizes
after tray exits, including independent zoom and maximised startup.

```bash
tests/wayland_launch.sh target/release/rust-calendar --cinnamon
```

For tray hiding, install XWayland, `xdotool` and the XApp StatusNotifier watcher
(`xapp-sn-watcher`) as well. This private session checks that **−** keeps
the taskbar button, **×** leaves the cards visible without a taskbar
entry, and **Show Calendar** restores the window where you last moved it.
The test checks the calendar frame and countdown positions in all three
layouts. With the calendar hidden, it selects **Show frame** and **Finish
adjusting** twice near the top of the screen. The title bar must appear
without dragging, and the window must keep its position and usable size.
The test also checks the saved position on exit and recovery when the tray
host disappears.

```bash
tests/wayland_launch.sh target/release/rust-calendar --cinnamon-tray
```

Also check on a hardware-accelerated Cinnamon Wayland desktop. Software
rendering in the nested session can miss stalls when a window is covered.
Enable XWayland in a disposable calendar, open Week view and place one
countdown window entirely behind the calendar. Scroll the time grid and
switch weeks with the arrows and toolbar buttons. Repeat with the countdown
visible. Both cases should respond promptly, without one-second pauses.

For monitor recovery, use a Cinnamon build with dummy outputs and
fractional scaling support. The next test uses `gsettings` in a private
profile and changes only the nested compositor's two virtual outputs.
It checks 100% paired with 100%, 125%, 150% and 200%, then a 150% primary
with a 100% secondary. It verifies full frames fit the remaining work area,
windows on the primary stay put, and the same windows return to their
saved positions and sizes. It also checks a full restart, moving a category
window just before disconnection, quitting with the monitor absent and
operation with the tray disabled.

```bash
tests/wayland_launch.sh target/release/rust-calendar --cinnamon-monitors
```

On a disposable Cinnamon Wayland profile, enable the tray and show two
countdowns in a category window. Set 150%, maximise the calendar and click
the title-bar **−**. Choose **Exit** in the tray. Launch again and check
that both cards are visible while the calendar stays on the taskbar.
Restore the calendar and verify it is maximised at 150%. Focus the
countdown window and exit from the tray. The next launch should show
the calendar because moving focus alone does not minimise it.

On a disposable Wayland profile, toggle the [XWayland option](USER_GUIDE.md#use-xwayland-for-this-calendar).
Cancel once and reopen Settings to check the previous value. Then save, fully
exit and reopen. Check **Help → About → Display** for X11. A second launch
must keep the existing calendar open. Exit and try `--native-wayland` once,
then reopen normally to verify the saved preference survived.

For the X11 monitor test, also install Metacity, `wmctrl`, `xrandr` (in
`x11-xserver-utils`) and Python 3. The script creates a private Xvfb display,
D-Bus session and test calendar. It first simulates an X11 login with a
stale Wayland socket and verifies that startup succeeds. It then opens
a saved calendar window on a smaller display and checks that the window
fits. Enlarging the display must restore its original size without a restart.
Two launches at 100% and 125% calendar scale must report the same window
position and dimensions at the chosen monitor scale.
The test also adds and removes a second display and checks the saved
positions after exit. It exercises one and two individual
cards, the shared container and two category containers. Closing and
restoring a countdown must preserve the same window IDs, display mode,
card IDs and category assignments. The optional
second argument sets a 125% scale, as used by the Linux stable job. Unit
tests also cover 150% and 200%.

```bash
tests/linux_monitors.sh target/release/rust-calendar
tests/linux_monitors.sh target/release/rust-calendar 1.25
```

### Desktop field checks

Use a fresh test profile and a release build. Record the build, calendar
file and display backend in **Help → About**. Check that the file belongs
to the test profile before changing settings. Use a disposable subscription
and record the time of the last sync run.

- **Category toolbars** — Create two visible categories and a third
  collapsed category. Right-click a card and select **Hide toolbars**.
  Both expanded windows should use the extra space for cards. The folded
  category should disappear. Restart and choose **Show toolbars** from
  a card in the other category. Check that the third window returns
  folded. Repeat using **View → Countdown Cards → Show Category Toolbars**.
  Confirm the saved window sizes, sort order and card membership are intact.
  On Cinnamon Wayland, restart with the calendar open and again minimised.
  Wait for the title bars to appear and check the card area keeps its
  height. Resize the window and verify the new size on the next launch.

- **Closing countdown windows** — Put two cards in one category window.
  Enable close to tray, close and restore the main calendar three times,
  then close the category window. Only that window should minimise.
  Restore it and check both cards are together. Exit and relaunch. Check
  the layout and both cards again. Repeat for a shared window and for
  individual windows. Closing one individual window must leave the other
  visible. Check that cancelling **Delete card** keeps both cards.

- **Independent scales** — With a countdown open, press `Ctrl+S`. In **View**,
  set **Calendar scale** to 150% and **Countdown scale** to 100%. Check
  both rows are reachable on a small window. The right end of the status
  bar should show 150%. Preview 125% for countdowns and check that only
  the cards grow. Cancel and check the percentage and card size revert.
  Repeat, save, fully exit and reopen. Verify both values. Press `Ctrl+0`
  and check the calendar returns to 100% while countdowns stay at 125%.
  Repeat with individual, shared and category windows. Test the category
  toolbar and drag a card to check the pointer still hits the right target.

- **Cinnamon Wayland** — Sign in to a Wayland session with the panel and
  tray enabled. Pin Rust Calendar and enable window grouping. Launch it
  from the pin and open a countdown. Check that both windows appear under
  the same calendar icon. Launch again and check for a duplicate button.
  Turn on **Hide calendar in the tray on close**. Close and
  restore three times using **Show Calendar**. Record whether the window
  returns or the desktop requests attention. Check that a scheduled run
  occurs while minimised. Use **Exit** in the tray to quit.
- **Mixed scaling** — Place the calendar and countdowns on displays with
  different scale factors. Disconnect the second display with Settings
  open. Check that the dialog and its buttons remain reachable. Reconnect
  and check the saved layout on backends that allow window placement.
  Repeat with individual and grouped cards.
- **Suspend and resume** — Suspend a test machine past two poll intervals.
  After waking, check for one catch-up run per overdue source. A source
  with a future retry deadline should keep waiting. Check that a linked
  countdown reflects any change to its event.
- **NVIDIA** — On a desktop driven by NVIDIA, record the active renderer,
  open the calendar and repeat the window and tray checks. Record GPU
  offload on a hybrid laptop separately.
- **Windows** — Check the executable version in **Help → About**. Close
  to the tray with cards open, restore, launch again and check that only
  one instance owns the file. Use **File → Exit** and reopen the calendar.

### Subscription checks

Run the interaction tests at 125% scale with a temporary database, fake
credentials and no Google sign-in.

```bash
cargo test --locked --lib ui_egui::app::dialogs::tests::subscriptions
```

For a live write test, use a separate test account and disposable Google
calendar. Follow [Google sign-in](GOOGLE_OAUTH_SETUP.md#sign-in-and-check-the-connection)
and verify the account and calendar before enabling writes. Sync a single
test event from Google. Between scheduled runs, edit it locally, then
pause the source. Check that the edit remains queued and further edits
are blocked. Resume and verify that the change appears once in Google.
Change it in Google and verify the next download. Remove only the test
source and check that both copies of the event remain.

### Profile calendar views

```bash
cargo test --locked --lib profile_populated_calendar -- --ignored --nocapture
```

This local benchmark creates 2,000 events and 12 long-running daily series.
It measures 20 egui frames per view after warm-up. Compare runs on the same
machine and build profile. The regression tests in `frame_events/tests.rs`
check the number of expansions and the returned events without imposing
machine-dependent timing thresholds.

## Test Documentation

Every test should be self-documenting:

```rust
/// Tests that fortnightly recurrence correctly calculates occurrences
/// every 14 days, handling month boundaries correctly.
///
/// This test verifies:
/// - First occurrence matches start date
/// - Subsequent occurrences are exactly 14 days apart
/// - Month boundaries are handled correctly
/// - February is handled correctly (both leap and non-leap years)
#[test]
fn test_fortnightly_recurrence_handles_month_boundaries() {
    // Test implementation
}
```

## Common Testing Pitfalls to Avoid

1. **Testing Implementation Details**: Test behavior, not internal structure
2. **Interdependent Tests**: Each test should be independent
3. **Slow Tests**: Keep unit tests fast (< 1ms)
4. **Flaky Tests**: Tests should be deterministic (avoid `Utc::now()` directly)
5. **Unclear Failures**: Use descriptive assertion messages
6. **Missing Edge Cases**: Always test boundaries
7. **No Negative Tests**: Test error conditions
8. **Mocking Too Much**: Don't mock what you own

## Test Quality Checklist

For each test, verify:

- [ ] Test name clearly describes what is being tested
- [ ] Test follows AAA pattern (Arrange, Act, Assert)
- [ ] Test is independent (no shared state)
- [ ] Test is deterministic (no random failures)
- [ ] Test is fast (< 1ms for unit tests)
- [ ] Assertions have descriptive messages
- [ ] Error cases are tested
- [ ] Edge cases are covered
- [ ] Test uses fixtures/helpers for setup
- [ ] Test cleans up resources (if any)

---

**Remember**: Good tests are the safety net that allows confident refactoring and rapid development. Invest in your tests!
