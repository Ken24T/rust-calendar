#!/usr/bin/env bash
# Exercise real X11 viewports without changing the user's desktop or calendar.
set -euo pipefail
scale=${2:-1}
if (( $# < 1 || $# > 2 )) || [[ $scale != 1 && $scale != 1.25 ]]; then
    echo 'Usage: tests/linux_monitors.sh path/to/rust-calendar [1|1.25]' >&2
    exit 2
fi
app=$(realpath -- "$1")
[[ -f $app && -x $app ]] || exit 1
for cmd in dbus-run-session xvfb-run xauth metacity wmctrl xrandr python3; do
    command -v "$cmd" >/dev/null || { echo "Missing $cmd" >&2; exit 1; }
done
profile=$(mktemp -d /tmp/calendar-displays-test.XXXXXXXX)
trap 'rm -rf -- "$profile"' EXIT
cd "$profile"
mkdir -m 700 run data config cache
if ! env -i PATH="$PATH" HOME="$profile" XDG_RUNTIME_DIR="$profile/run" \
    XDG_DATA_HOME="$profile/data" XDG_CONFIG_HOME="$profile/config" \
    XDG_CACHE_HOME="$profile/cache" GSETTINGS_BACKEND=memory LANG=C.UTF-8 \
    GIO_USE_VFS=local NO_AT_BRIDGE=1 \
    XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1 WINIT_X11_SCALE_FACTOR="$scale" \
    timeout --kill-after=4s 120s dbus-run-session -- xvfb-run -a \
    -s '-screen 0 2800x1080x24 -nolisten tcp -noreset' \
    python3 -u - "$app" 2>desktop.log <<'PY'
import os
from pathlib import Path
import socket
import sqlite3
import subprocess as sp
import sys
import time

app = sys.argv[1]
assert Path.cwd() == Path.home() and os.environ["DISPLAY"] != ":0"
scale = float(os.environ["WINIT_X11_SCALE_FACTOR"])
# The window manager reports pixels. The calendar stores logical coordinates.
secondary = 1440 / scale
root_x, card_x, second_y = 1510 / scale, 2490 / scale, 640 / scale

def command(*args):
    return sp.check_output(args, text=True, timeout=5).strip()

def monitor(connected):
    if connected:
        command("xrandr", "--setmonitor", "secondary", "1360/320x980/210+1440+100", "none")
    else:
        command("xrandr", "--delmonitor", "secondary")
    assert ("secondary" in command("xrandr", "--listactivemonitors")) == connected

def windows(proc):
    assert proc.poll() is None
    result = sp.run(["wmctrl", "-lpG"], text=True, capture_output=True, timeout=5)
    # Metacity can answer -m before publishing its first client list.
    # Let the bounded window waits retry only this startup condition.
    if result.returncode == 1 and "_NET_CLIENT_LIST" in result.stderr and wm.poll() is None:
        return []
    if result.returncode:
        sys.stderr.write(result.stderr)
        result.check_returncode()
    rows = (line.split(None, 8) for line in result.stdout.splitlines())
    return [r for r in rows if len(r) == 9 and r[2] == str(proc.pid)]

def wait_for(proc, count, on_right=False):
    deadline = time.monotonic() + 9
    start = None
    left, top, right = (1440, 100, 2800) if on_right else (0, 0, 1440)
    while time.monotonic() < deadline:
        rows = windows(proc)
        if len(rows) == count and all(left <= int(r[3]) < right - 60
                                     and top <= int(r[4]) < 1020 for r in rows):
            start = start or time.monotonic()
            if time.monotonic() - start > .4:
                return rows
        else:
            start = None
        time.sleep(0.12)
    raise AssertionError((count, on_right, rows))

def close(proc):
    main = next(r[0] for r in windows(proc) if r[-1] == "Rust Calendar")
    start = time.monotonic()
    command("wmctrl", "-i", "-c", main)
    assert proc.wait(timeout=6) == 0
    return time.monotonic() - start

def primary(width, height):
    command("xrandr", "--delmonitor", "primary")
    command("xrandr", "--setmonitor", "primary", f"{width}/336x{height}/241+0+0", "screen")

def wait_for_calendar_size(proc, matches):
    deadline = time.monotonic() + 9
    while time.monotonic() < deadline:
        rows = windows(proc)
        if len(rows) == 1 and matches(int(rows[0][5]), int(rows[0][6])):
            return
        time.sleep(0.1)
    raise AssertionError(("calendar did not fit the display", rows))

wm = sp.Popen(["metacity", "--sm-disable", "--no-composite"])
try:
    for _ in range(60):
        if sp.run(["wmctrl", "-m"], stdout=sp.DEVNULL, stderr=sp.DEVNULL).returncode == 0:
            break
        time.sleep(.1)
    assert wm.poll() is None
    command("xrandr", "--setmonitor", "primary", "1440/336x1080/241+0+0", "screen")
    # A previous Wayland login can leave a socket file and WAYLAND_DISPLAY
    # in an X11 session. No compositor is listening on this socket.
    stale = Path(os.environ["XDG_RUNTIME_DIR"]) / "wayland-stale"
    with socket.socket(socket.AF_UNIX) as sock:
        sock.bind(str(stale))
    # Only the installed database may claim the original user's JSON file.
    data = Path(os.environ["XDG_DATA_HOME"])
    legacy = data / "calendarapp" / "countdowns.json"
    legacy.parent.mkdir(exist_ok=True)
    original = '{"next_id":42,"cards":[]}'
    legacy.write_text(original)
    output = sp.check_output([app, "--check-launch"], timeout=12, text=True,
                             env=dict(os.environ, WAYLAND_DISPLAY=stale.name))
    assert "Rust Calendar launch OK" in output
    assert not list(Path.cwd().rglob("calendar.db"))
    assert legacy.read_text() == original
    print("X11 startup recovered from a stale Wayland socket")
    # Let this build create its own schema in the isolated profile.
    proc = sp.Popen([app])
    wait_for(proc, 1)
    close(proc)
    db = next(Path.cwd().rglob("calendar.db"))
    installed = data / "rustcalendar" / "calendar.db"
    if db != installed:
        with sqlite3.connect(db) as local:
            assert local.execute("SELECT next_card_id FROM countdown_settings").fetchone() == (1,)
        local.close()
        assert legacy.read_text() == original and not installed.exists()
        installed.parent.mkdir(exist_ok=True)
        proc = sp.Popen([app], cwd=installed.parent)
        wait_for(proc, 1)
        close(proc)
    assert installed.exists() and not legacy.exists()
    assert legacy.with_suffix(".json.migrated").read_text() == original
    with sqlite3.connect(installed) as migrated:
        assert migrated.execute("SELECT next_card_id FROM countdown_settings").fetchone() == (42,)
    migrated.close()
    print("Only the installed calendar imported the original countdown settings")
    # The origin remains on screen while the old right and bottom edges do
    # not. Restore the original dimensions on a larger display without a restart.
    saved_size = (1275 / scale, 880 / scale)
    with sqlite3.connect(db) as conn:
        conn.execute("""UPDATE countdown_settings SET app_window_x=40,app_window_y=45,
                        app_window_width=?,app_window_height=?""", saved_size)
    primary(1120, 760)
    proc = sp.Popen([app])
    wait_for_calendar_size(proc, lambda w, h: 950 <= w <= 1120 and 600 <= h <= 730)
    time.sleep(0.6)
    primary(1440, 1080)
    wait_for_calendar_size(proc, lambda w, h: abs(w-1275) <= 2 and abs(h-880) <= 2)
    close(proc)
    dimensions = conn.execute("SELECT app_window_width,app_window_height FROM countdown_settings").fetchone()
    assert all(abs(a-b) <= 1 for a, b in zip(dimensions, saved_size)), dimensions
    conn.close()
    print("A smaller display temporarily fitted the calendar and preserved its saved size")
    # The user can scale the interface independently of the monitor's DPI.
    # Reopen the same saved window twice and compare the actual desktop frame.
    frames = []
    for percent in (100, 125):
        with sqlite3.connect(db) as conn:
            conn.execute("UPDATE settings SET ui_scale_percent=?", (percent,))
        proc = sp.Popen([app])
        wait_for_calendar_size(proc, lambda w, h: abs(w-1275) <= 2 and abs(h-880) <= 2)
        row, = wait_for(proc, 1)
        frames.append(tuple(map(int, row[3:7])))
        close(proc)
        conn.close()
    assert all(abs(a-b) <= 2 for a, b in zip(*frames)), frames
    print("Interface scaling restored the same calendar position and size", frames)
    with sqlite3.connect(db) as conn:
        conn.execute("UPDATE settings SET minimize_to_tray=0, show_countdown_cards=1")
        conn.execute("""INSERT INTO countdown_cards(event_title,start_at,geometry_x,geometry_y)
                        VALUES ('Test card','2090-04-12T09:00:00+00:00',?,270)""", (card_x,))
        conn.execute("""UPDATE countdown_settings SET app_window_x=?,app_window_y=180,
                        app_window_width=880,app_window_height=640,container_geometry_x=?,
                        container_geometry_y=270,container_geometry_width=215,container_geometry_height=320""",
                     (root_x, card_x))
        conn.execute("""UPDATE countdown_categories SET container_x=?, container_y=270,
                        container_width=215, container_height=320""", (card_x,))
    for mode, count in [("IndividualWindows", 2), ("IndividualWindows", 3),
                        ("Container", 2), ("CategoryContainers", 3)]:
        with conn:
            if mode == "IndividualWindows" and count == 3:
                conn.execute("""INSERT INTO countdown_categories
                    (id,name,container_x,container_y,container_width,container_height)
                    VALUES (2,'Other',?,?,215,240)""", (card_x, second_y))
                conn.execute("""INSERT INTO countdown_cards
                    (event_title,start_at,geometry_x,geometry_y,category_id)
                    VALUES ('Second card','2090-04-13T09:00:00+00:00',?,?,2)""", (card_x, second_y))
            conn.execute("UPDATE countdown_settings SET display_mode=?", (mode,))
        proc = sp.Popen([app])
        wait_for(proc, count)
        monitor(True)
        wait_for(proc, count, on_right=True)
        monitor(False)
        recovered = wait_for(proc, count)
        # Desktop managers can move windows again after a display disappears.
        for row in recovered:
            command("wmctrl", "-i", "-r", row[0], "-e", "0,160,180,-1,-1")
        # Closing a countdown must neither replace the group with new windows
        # nor remove a card. Restore the same window before exiting the app.
        before = wait_for(proc, count)
        child = next(r[0] for r in before if r[-1] != "Rust Calendar")
        saved_cards = conn.execute("SELECT id, category_id FROM countdown_cards ORDER BY id").fetchall()
        command("wmctrl", "-i", "-c", child)
        after = wait_for(proc, count)
        assert {r[0] for r in before} == {r[0] for r in after}, (before, after)
        command("wmctrl", "-i", "-a", child)
        wait_for(proc, count)
        elapsed = close(proc)
        assert conn.execute("SELECT display_mode FROM countdown_settings").fetchone() == (mode,)
        assert conn.execute("SELECT id, category_id FROM countdown_cards ORDER BY id").fetchall() == saved_cards
        assert conn.execute("SELECT app_window_x FROM countdown_settings").fetchone()[0] >= secondary
        assert conn.execute("SELECT min(geometry_x) FROM countdown_cards").fetchone()[0] >= secondary
        assert conn.execute("SELECT container_geometry_x FROM countdown_settings").fetchone()[0] >= secondary
        assert conn.execute("SELECT min(container_x) FROM countdown_categories").fetchone()[0] >= secondary
        print(mode, count, "windows recovered and preserved positions, exit in", round(elapsed, 2), "s")
    conn.close()
finally:
    if "proc" in globals() and proc.poll() is None:
        proc.terminate()
        proc.wait(timeout=4)
    wm.terminate()
    wm.wait(timeout=4)
PY
then
    tail -20 desktop.log >&2
    exit 1
fi
