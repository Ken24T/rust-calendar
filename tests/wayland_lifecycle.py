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


def close_window():
    # Only the nested compositor is an X window. Focus the left edge of the
    # calendar, away from the cards, and request close from the compositor.
    tree = output("xwininfo", "-root", "-tree")
    window = next(line.split()[0] for line in tree.splitlines() if "muffin" in line.lower())
    output("xdotool", "windowfocus", window, "mousemove", "--window", window, "68", "161",
           "click", "1", "sleep", "0.2", "key", "--clearmodifiers", "alt+F4")


def exercise(app, profile, restore):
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
            close_window()
            if restore:
                wait_for(proc, "minimisation", lambda: "set_minimized()" in log.read_text())
                if restore == "second launch":
                    output_log = sp.run([app], cwd=profile, env=env, timeout=5, check=True,
                                        stdout=sp.PIPE, stderr=sp.STDOUT, text=True).stdout
                    assert "already open" in output_log
                else:
                    tray(proc, "Show Calendar")
                    wait_for(proc, "tray restore", lambda: "Tray action: Show Calendar" in log.read_text())
                time.sleep(0.8)
                close_window()
                wait_for(proc, "second close", lambda: log.read_text().count("set_minimized()") >= 2)
                tray(proc, "Exit")
            assert proc.wait(timeout=6) == 0
            text = log.read_text()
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
        exercise(app, profile, None)
        db, = profile.rglob("calendar.db")
        print("Verified ordinary Wayland exit without a tray")
        with sqlite3.connect(db) as conn:
            conn.execute("UPDATE settings SET minimize_to_tray=1,show_countdown_cards=1")
            conn.execute("""UPDATE countdown_settings SET app_window_x=30,app_window_y=40,
                            app_window_width=1000,app_window_height=720""")
            conn.executemany("""INSERT INTO countdown_cards(event_title,start_at,geometry_x,geometry_y,
                                geometry_width,geometry_height) VALUES (?,'2090-07-01T12:00:00Z',?,149,215,175)""",
                             [("First", 105), ("Second", -1780)])
        for mode, restore in [("IndividualWindows", "tray"), ("Container", "second launch")]:
            with conn:
                conn.execute("UPDATE countdown_settings SET display_mode=?", (mode,))
            exercise(app, profile, restore)
            assert conn.execute("SELECT app_window_x,app_window_y FROM countdown_settings").fetchone() == (30, 40)
            assert conn.execute("""SELECT geometry_x,geometry_y,geometry_width,geometry_height
                                   FROM countdown_cards ORDER BY id""").fetchall() == [
                                       (105, 149, 215, 175), (-1780, 149, 215, 175)]
            print(f"Verified Wayland {mode}, minimise twice, {restore}, tray exit and saved layout")
        conn.close()


if __name__ == "__main__":
    main()
