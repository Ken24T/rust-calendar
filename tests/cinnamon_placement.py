"""Check native frame positions across real exits in wayland_launch.sh --cinnamon."""
from contextlib import contextmanager
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import time

from gi.repository import Gio, GLib
from wayland_lifecycle import tray, wait_for


def cinnamon(script):
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    ok, result = bus.call_sync(
        "org.Cinnamon", "/org/Cinnamon", "org.Cinnamon", "Eval",
        GLib.Variant("(s)", (script,)), None, Gio.DBusCallFlags.NO_AUTO_START, 2000, None
    ).unpack()
    if not ok:
        raise RuntimeError(result)
    return json.loads(result)


def windows(proc, expression):
    return cinnamon("""(() => {
        const windows = global.get_window_actors().map(a => a.get_meta_window())
            .filter(w => w.get_pid() === %d && w.get_wm_class() === 'rust-calendar'
                && w.get_client_type() === imports.gi.Meta.WindowClientType.WAYLAND)
            .sort((a,b) => a.get_stable_sequence() - b.get_stable_sequence());
        %s
    })()""" % (proc.pid, expression))


def layout(proc):
    return windows(proc, """return windows.map(w => {
        const r = w.get_frame_rect(), b = w.get_buffer_rect();
        return [w.get_title(), r.x, r.y, b.width, b.height, w.minimized];
    });""")


def expect(proc, expected, *, settle=False):
    # A configure can briefly match the desired size before the decoration
    # arrives. Require a stable restart, but also test immediate resize/exit.
    since = None

    def ready():
        nonlocal since
        if layout(proc) != expected:
            since = None
            return False
        since = since or time.monotonic()
        return not settle or time.monotonic() - since >= 0.4

    try:
        wait_for(proc, "restored layout", ready)
    except TimeoutError as error:
        raise AssertionError((expected, layout(proc))) from error


def resize(proc, index, x, y, width, height):
    assert windows(proc, f"""
        const w = windows[{index}], r = w.get_frame_rect(), b = w.get_buffer_rect();
        w.move_resize_frame(true, {x}, {y}, {width}, {height} + r.height - b.height);
        return true;""")


@contextmanager
def running(app, first=False):
    with open("calendar.log", "a") as log:
        proc = subprocess.Popen([app], stdout=log, stderr=log)
        try:
            wait_for(proc, "native calendar", lambda: layout(proc))
            yield proc
            if first:
                windows(proc, "windows[0].delete(global.get_current_time()); return true;")
            else:
                tray(proc, "Exit")
            assert proc.wait(timeout=8) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


def exercise(app, db):
    with db:
        db.execute("""UPDATE settings SET show_countdown_cards=1, ui_scale_percent=120,
                      countdown_scale_percent=100, minimize_to_tray=1, prefer_xwayland=0""")
        db.execute("""UPDATE countdown_settings SET display_mode='CategoryContainers',
                      app_window_minimized=0, app_window_maximized=0, category_toolbars_hidden=1,
                      app_window_x=45, app_window_y=-2, app_window_width=1450, app_window_height=920,
                      container_geometry_x=1380, container_geometry_y=160,
                      container_geometry_width=300, container_geometry_height=420""")
        db.execute("""UPDATE countdown_categories SET container_x=1767, container_y=540,
                      container_width=260, container_height=398 WHERE id=1""")
        db.executemany("""INSERT INTO countdown_cards(event_title,start_at,geometry_x,geometry_y,
                          geometry_width,geometry_height,category_id)
                          VALUES ('Same "title"','2090-01-01T00:00:00Z',?,?,?,?,1)""",
                       [(64, 108, 210, 180), (1480, 420, 264, 210)])

    root = ["Rust Calendar", 20, 14, 1360, 850, True]
    group = ["General", 1540, 385, 278, 380, False]
    with running(app) as proc:
        expect(proc, [["Rust Calendar", 45, 0, 1450, 920, False], ["General", 1660, 540, 260, 398, False]], settle=True)
        resize(proc, 0, *root[1:5])
        resize(proc, 1, *group[1:5])
        expect(proc, [[*root[:5], False], group])
        windows(proc, "windows[0].minimize(); return true;")
        expect(proc, [root, group])
    with running(app) as proc:
        expect(proc, [root, group], settle=True)
        windows(proc, "windows[0].unminimize(); windows[0].activate(global.get_current_time()); return true;")
        root[-1] = False
        expect(proc, [root, group])
    print("Verified native Cinnamon calendar, minimisation, work area and category restart")

    with db:
        db.execute("UPDATE countdown_settings SET display_mode='IndividualWindows'")
    title = 'Same "title"'
    cards = [[title, 55, 92, 240, 175, False], [title, 1510, 660, 222, 250, False]]
    with running(app) as proc:
        expect(proc, [root, [title, 64, 108, 210, 180, False], [title, 1480, 420, 264, 210, False]], settle=True)
        for i, card in enumerate(cards, 1):
            resize(proc, i, *card[1:5])
        expect(proc, [root, *cards])
    with running(app) as proc:
        expect(proc, [root, *cards], settle=True)
    with db:
        db.execute("UPDATE settings SET ui_scale_percent=150, countdown_scale_percent=120")
    with running(app) as proc:
        expect(proc, [root, [title, 55, 92, 288, 210, False], [title, 1510, 660, 266, 300, False]], settle=True)
        resize(proc, 1, 105, 110, 300, 192)
        cards[0] = [title, 105, 110, 250, 160, False]
        expect(proc, [root, [title, 105, 110, 300, 192, False], [title, 1510, 660, 266, 300, False]])
    with db:
        db.execute("UPDATE settings SET countdown_scale_percent=100")
    with running(app) as proc:
        expect(proc, [root, *cards], settle=True)
    print("Verified native Cinnamon duplicate-title individual card positions, sizes and independent zoom")

    with db:
        db.execute("UPDATE countdown_settings SET display_mode='Container'")
    shared = ["Countdown Cards", 1030, 120, 340, 465, False]
    with running(app) as proc:
        expect(proc, [root, ["Countdown Cards", 1380, 160, 300, 420, False]], settle=True)
        resize(proc, 1, *shared[1:5])
        expect(proc, [root, shared])
    with running(app) as proc:
        expect(proc, [root, shared], settle=True)
    print("Verified native Cinnamon shared window restart")
    with db:
        db.execute("UPDATE countdown_settings SET app_window_maximized=1, app_window_minimized=1")
    with running(app) as proc:
        wait_for(proc, "maximised and minimised", lambda: windows(
            proc, "return windows[0].minimized && !!windows[0].get_maximized();"))
        windows(proc, "windows[0].unminimize(); windows[0].activate(global.get_current_time()); return true;")
        time.sleep(0.5)
        windows(proc, "windows[0].unmaximize(imports.gi.Meta.MaximizeFlags.BOTH); return true;")
        expect(proc, [root, shared], settle=True)
    print("Verified native Cinnamon maximised startup preserves normal placement")


def main(app, scenario=exercise):
    home = Path.home()
    assert home == Path.cwd() and home.parent == Path("/tmp") and home.name.startswith("calendar-wayland.")
    assert home / "run" == Path(os.environ["XDG_RUNTIME_DIR"]) and "DISPLAY" not in os.environ
    assert (home / "run" / os.environ["WAYLAND_DISPLAY"]).is_socket()
    assert os.environ["DBUS_SESSION_BUS_ADDRESS"].startswith("unix:path=/tmp/")
    for _ in range(80):
        try:
            if cinnamon("global.display.get_n_monitors()"):
                break
        except GLib.Error:
            pass
        time.sleep(0.1)
    else:
        raise TimeoutError("nested Cinnamon")
    with running(app, first=True):
        time.sleep(1)
    path, = home.rglob("calendar.db")
    db = sqlite3.connect(path)
    try:
        scenario(app, db)
    finally:
        db.close()
    path.unlink()


if __name__ == "__main__":
    main(sys.argv[1])
