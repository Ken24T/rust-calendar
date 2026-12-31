"""Exercise real close requests inside the private Muffin session in wayland_launch.sh."""
import os
from pathlib import Path
import re
import sqlite3
import subprocess as sp
import sys
import tempfile
import time


def output(*args):
    return sp.check_output(args, text=True, timeout=5).strip()


def wait_for(proc, description, condition):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"Calendar exited while waiting for {description}")
        if condition():
            return
        time.sleep(0.1)
    raise TimeoutError(description)


def tray(proc, action):
    # Address the test process's own menu on the private bus.
    bus = ["busctl", "--user", "--no-pager", "--timeout=2"]
    for line in output(*bus, "list").splitlines():
        fields = line.split()
        if not line.startswith(":") or fields[1] != str(proc.pid):
            continue
        call = [*bus, "call", fields[0], "/org/ayatana/NotificationItem/tray_icon_tray_app/Menu",
                "com.canonical.dbusmenu"]
        layout = sp.run([*call, "GetLayout", "iias", "0", "2", "1", "label"],
                        text=True, capture_output=True, timeout=4)
        item = re.search(r'\(ia\{sv\}av\) (\d+) 1 "label" s "' + action + '"', layout.stdout)
        if item:
            output(*call, "Event", "isvu", item[1], "clicked", "i", "0", "0")
            return
    raise RuntimeError(f"Unable to find {action} on the test tray")


def compositor_window():
    # Only the nested compositor is an X window.
    tree = output("xwininfo", "-root", "-tree")
    return next(line.split()[0] for line in tree.splitlines() if "muffin" in line.lower())


def focus_calendar():
    # Focus the left edge of the calendar, away from the cards.
    window = compositor_window()
    output("xdotool", "windowfocus", window, "mousemove", "--window", window, "68", "161",
           "click", "1", "sleep", "0.2")


def close_window():
    focus_calendar()
    output("xdotool", "key", "--clearmodifiers", "alt+F4")


def countdown_widths(log):
    text = log.read_text()
    titles = dict(re.findall(r'(xdg_toplevel[#@]\d+)\.set_title\("([^"]+)"\)', text))
    widths = dict(re.findall(r"(xdg_surface[#@]\d+)\.set_window_geometry\(-?\d+, -?\d+, (\d+),", text))
    surfaces = re.findall(r"(xdg_surface[#@]\d+)\.get_toplevel\(new id (xdg_toplevel[#@]\d+)\)", text)
    return {titles[window]: int(widths[surface]) for surface, window in surfaces
            if surface in widths and window in titles and titles[window] != "Rust Calendar"}


def change_scale(proc, profile, key, expected):
    db, = profile.rglob("calendar.db")
    focus_calendar()
    log = profile / "run.log"
    before = countdown_widths(log)
    assert before, "Missing countdown window measurements"
    output("xdotool", "key", "--clearmodifiers", key)
    with sqlite3.connect(db.as_uri() + "?mode=ro", uri=True) as conn:
        wait_for(proc, f"saved scale {expected}%", lambda:
                 conn.execute("SELECT ui_scale_percent FROM settings").fetchone() == (expected,))
        assert conn.execute("SELECT countdown_scale_percent FROM settings").fetchone() == (110,)
    conn.close()
    # Allow the compositor to process any resize commands before comparing.
    time.sleep(0.5)
    after = countdown_widths(log)
    assert before.keys() == after.keys() and all(abs(w - after[k]) <= 1 for k, w in before.items()), (before, after)
    print(f"Verified {key} saved {expected}% and kept countdown widths at 110%")


def check_taskbar_ids(text, expected_windows):
    # libwayland traces use either # or @ between an interface and its object ID.
    windows = set(re.findall(r"get_toplevel\(new id (xdg_toplevel[#@]\d+)\)", text))
    app_ids = dict(re.findall(r'(xdg_toplevel[#@]\d+)\.set_app_id\("([^"]*)"\)', text))
    assert len(windows) >= expected_windows, windows
    assert app_ids == {window: "rust-calendar" for window in windows}, (windows, app_ids)
    print(f"Verified rust-calendar taskbar ID on {len(windows)} Wayland window(s)")


def check_maximization(proc, log, action):
    # Check the client's configured width as well as the request, since a
    # compositor can refuse maximisation.
    window = compositor_window()
    bounds = output("xdotool", "getwindowgeometry", "--shell", window)
    full_width = int(re.search(r"^WIDTH=(\d+)$", bounds, re.MULTILINE)[1])

    def width():
        sizes = re.findall(r"set_window_geometry\(-?\d+, -?\d+, (\d+),", log.read_text())
        return int(sizes[-1]) if sizes else None

    expected = full_width if action == "restore" else 712
    wait_for(proc, f"{action} startup width", lambda: width() == expected)
    assert log.read_text().count(".set_maximized()") == int(action == "restore")
    if action == "normal":
        return
    output("xdotool", "windowfocus", window, "mousemove", "--window", window, "310", "16",
           "click", "--repeat", "2", "--delay", "90", "1")
    target = 712 if action == "restore" else full_width
    wait_for(proc, f"{action} via title bar", lambda: width() == target)


def activate_existing(app, profile, env):
    result = sp.run([app], cwd=profile, env=env, timeout=5, check=True,
                    stdout=sp.PIPE, stderr=sp.STDOUT, text=True)
    assert "already open" in result.stdout


def exercise(app, profile, restore, expected_windows, window_action=None, start_minimized=False):
    env = dict(os.environ, HOME=str(profile), XDG_DATA_HOME=str(profile / "data"),
               NO_AT_BRIDGE="1", XDG_CURRENT_DESKTOP="X-Cinnamon",
               WAYLAND_DEBUG="client", RUST_LOG="rust_calendar=info")
    env.pop("DISPLAY")
    log = profile / "run.log"
    with log.open("w") as stream:
        proc = sp.Popen([app], cwd=profile, env=env, stdout=stream, stderr=stream)
        try:
            wait_for(proc, "native startup", lambda: "Calendar window backend Wayland" in log.read_text())
            time.sleep(1)
            startup = log.read_text()
            minimized = re.findall(r"(xdg_toplevel[#@]\d+)\.set_minimized\(\)", startup)
            if start_minimized:
                root = re.search(r'(xdg_toplevel[#@]\d+)\.set_title\("Rust Calendar"\)', startup)
                assert root and minimized == [root[1]], minimized
                check_taskbar_ids(startup, expected_windows)
                activate_existing(app, profile, env)
                time.sleep(0.8)
                print(f"Verified only the calendar starts minimised with {expected_windows} window(s)")
            else:
                assert not minimized, minimized
            if window_action:
                check_maximization(proc, log, window_action)
            if expected_windows == 3:
                change_scale(proc, profile, "ctrl+equal", 130)
            elif expected_windows == 2:
                change_scale(proc, profile, "ctrl+minus", 125)
            close_window()
            if restore:
                wait_for(proc, "minimisation", lambda: log.read_text().count("set_minimized()") > len(minimized))
                if restore == "second launch":
                    activate_existing(app, profile, env)
                else:
                    tray(proc, "Show Calendar")
                    wait_for(proc, "tray restore", lambda: "Tray action: Show Calendar" in log.read_text())
                time.sleep(0.8)
                close_window()
                wait_for(proc, "second close", lambda: log.read_text().count("set_minimized()") >= len(minimized) + 2)
                tray(proc, "Exit")
            assert proc.wait(timeout=6) == 0
            text = log.read_text()
            check_taskbar_ids(text, expected_windows)
            if restore:
                assert text.count("Requested Wayland minimisation") >= 2
                assert "Main window hidden" not in text
                assert "Tray action: Exit" in text
        except BaseException:
            print("\n".join(log.read_text().splitlines()[-10:]), file=sys.stderr)
            raise
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=4)


def main():
    # Refuse to send input if the script is run outside the isolated launcher.
    home = Path.cwd()
    display = os.environ.get("DISPLAY", "")
    auth = Path(os.environ.get("XAUTHORITY", "")).resolve()
    wayland = os.environ.get("WAYLAND_DISPLAY", "")
    if not (home == Path.home() and home.parent == Path("/tmp")
            and home.name.startswith("calendar-wayland.")
            and Path(os.environ.get("XDG_RUNTIME_DIR", "")) == home / "run"
            and re.fullmatch(r"wayland-\d+", wayland)
            and (home / "run" / wayland).is_socket()
            and os.environ.get("DBUS_SESSION_BUS_ADDRESS", "").startswith("unix:path=/tmp/")
            and home / "tmp" in auth.parents and auth.is_file()
            and re.fullmatch(r":\d+", display) and int(display[1:]) >= 99):
        raise SystemExit("Run tests/wayland_launch.sh with --lifecycle")
    app = sys.argv[1]
    with tempfile.TemporaryDirectory(dir=home) as directory:
        profile = Path(directory)
        exercise(app, profile, None, 1)
        db, = profile.rglob("calendar.db")
        print("Verified ordinary Wayland exit without a tray")
        with sqlite3.connect(db) as conn:
            conn.execute("UPDATE settings SET ui_scale_percent=150, minimize_to_tray=1")
            conn.execute("""UPDATE countdown_settings SET app_window_x=109,app_window_y=84,
                            app_window_width=712,app_window_height=472""")
        for action in ("maximise", "restore", "normal"):
            exercise(app, profile, "tray" if action == "maximise" else None, 1, action,
                     start_minimized=action == "restore")
            assert conn.execute("SELECT app_window_minimized FROM countdown_settings").fetchone() == (
                int(action == "maximise"),)
            assert conn.execute("""SELECT app_window_maximized,app_window_x,app_window_y,
                                   app_window_width,app_window_height FROM countdown_settings
                                """).fetchone() == (int(action == "maximise"), 109, 84, 712, 472)
            assert conn.execute("SELECT ui_scale_percent FROM settings").fetchone() == (150,)
            if action == "maximise":
                with conn:
                    conn.execute("UPDATE settings SET minimize_to_tray=0")
            print(f"Verified Wayland {action} at 150% with normal dimensions intact")
        conn.close()
        with sqlite3.connect(db) as conn:
            conn.execute("""UPDATE settings SET minimize_to_tray=1,show_countdown_cards=1,
                            ui_scale_percent=125,countdown_scale_percent=110""")
            conn.execute("""UPDATE countdown_settings SET app_window_x=30,app_window_y=40,
                            app_window_width=1000,app_window_height=720""")
            conn.executemany("""INSERT INTO countdown_cards(event_title,start_at,geometry_x,geometry_y,
                                geometry_width,geometry_height) VALUES (?,'2090-07-01T12:00:00Z',?,149,215,175)""",
                             [("First", 105), ("Second", -1780)])
        for mode, restore, windows in [("IndividualWindows", "tray", 3), ("Container", "second launch", 2)]:
            with conn:
                conn.execute("UPDATE countdown_settings SET display_mode=?", (mode,))
            exercise(app, profile, restore, windows, start_minimized=mode == "Container")
            assert conn.execute("SELECT app_window_minimized FROM countdown_settings").fetchone() == (1,)
            assert conn.execute("""SELECT app_window_x,app_window_y,app_window_width,app_window_height
                                   FROM countdown_settings""").fetchone() == (30, 40, 1000, 720)
            assert conn.execute("""SELECT geometry_x,geometry_y,geometry_width,geometry_height
                                   FROM countdown_cards ORDER BY id""").fetchall() == [
                                       (105, 149, 215, 175), (-1780, 149, 215, 175)]
            print(f"Verified Wayland {mode}, minimise twice, {restore}, tray exit and saved layout")
        conn.close()


if __name__ == "__main__":
    main()
