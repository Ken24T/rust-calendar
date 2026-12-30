"""Exercise tray and taskbar behaviour inside wayland_launch.sh --cinnamon-tray."""
from contextlib import contextmanager
import os
from pathlib import Path
import signal
import subprocess
import sys

from cinnamon_placement import cinnamon, main
from wayland_lifecycle import activate_existing, output, tray, wait_for


@contextmanager
def running(command):
    with open("tray.log", "a") as log:
        proc = subprocess.Popen([command], stdout=log, stderr=log)
        try:
            yield proc
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=5)


def windows(proc, action):
    return cinnamon("""(() => {
        const windows = global.get_window_actors().map(a => a.get_meta_window())
            .filter(w => w.get_pid() === %d && w.get_wm_class() === 'rust-calendar'
                && w.get_client_type() === imports.gi.Meta.WindowClientType.X11);
        const root = windows.find(w => w.get_title() === 'Rust Calendar');
        const tracker = imports.gi.Cinnamon.WindowTracker.get_default();
        %s
    })()""" % (proc.pid, action))


def state(proc):
    return windows(proc, """return windows.map(w => {
        const r = w.get_frame_rect();
        return [w === root, w.minimized, w.is_skip_taskbar(), tracker.is_window_interesting(w),
                r.x, r.y, r.width, r.height];
    });""")


def expect(proc, cards, *, hidden=False, minimized=False):
    def matches():
        rows = state(proc)
        roots = [row[1:4] for row in rows if row[0]]
        children = sorted(row[1:] for row in rows if not row[0])
        return (roots == ([] if hidden else [[minimized, False, True]])
                and children == [[False, hidden, not hidden, *rect] for rect in cards])

    try:
        wait_for(proc, "calendar and countdown taskbar entries", matches)
    except TimeoutError as error:
        raise AssertionError((hidden, minimized, cards, state(proc))) from error


def stop_test_watcher():
    # Cinnamon starts the watcher on its own private bus. Pin its PID and
    # verify the disposable profile before simulating loss of the panel.
    pid = int(output("busctl", "--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus",
                     "org.freedesktop.DBus", "GetConnectionUnixProcessID", "s",
                     "org.kde.StatusNotifierWatcher").split()[1])
    fd = os.pidfd_open(pid)
    try:
        proc = Path("/proc") / str(pid)
        env = (proc / "environ").read_bytes().split(b"\0")
        home = Path.cwd()
        if (home.parent != Path("/tmp") or not home.name.startswith("calendar-wayland.")
                or (proc / "exe").resolve().name != "xapp-sn-watcher"
                or b"HOME=" + os.fsencode(home) not in env
                or b"XDG_RUNTIME_DIR=" + os.fsencode(home / "run") not in env):
            raise RuntimeError("Unexpected tray host outside the temporary session")
        signal.pidfd_send_signal(fd, signal.SIGTERM)
    finally:
        os.close(fd)


def exercise(app, db):
    display, auth = cinnamon('[imports.gi.GLib.getenv("DISPLAY"), imports.gi.GLib.getenv("XAUTHORITY")]')
    assert display and display != sys.argv[2] and auth and Path(auth).resolve().is_relative_to(Path.home())
    # The dummy output has no physical size. Model a 96 dpi desktop.
    os.environ.update(DISPLAY=display, XAUTHORITY=auth, WINIT_X11_SCALE_FACTOR="1")
    output("busctl", "--user", "call", "org.freedesktop.DBus", "/org/freedesktop/DBus",
           "org.freedesktop.DBus", "StartServiceByName", "su", "org.x.StatusNotifierWatcher", "0")
    cards = [[367, 3, 209, 171], [1353, 4, 368, 181]]
    with db:
        db.execute("""UPDATE settings SET minimize_to_tray=1, prefer_xwayland=1,
                      show_countdown_cards=1, ui_scale_percent=120, countdown_scale_percent=100""")
        db.execute("""UPDATE countdown_settings SET display_mode='CategoryContainers',
                      app_window_minimized=1, app_window_maximized=0, category_toolbars_hidden=1""")
        db.execute("INSERT INTO countdown_categories(id, name) VALUES (2, 'Second')")
        for index, rect in enumerate(cards, start=1):
            db.execute("""UPDATE countdown_categories SET cards_only=1, container_x=?, container_y=?,
                          container_width=?, container_height=? WHERE id=?""", (*rect, index))
            db.execute("""INSERT INTO countdown_cards(event_title,start_at,geometry_x,geometry_y,
                          geometry_width,geometry_height,category_id,cards_only)
                          VALUES ('Same title','2090-01-01T00:00:00Z',?,?,?,?,?,1)""", (*rect, index))

    for mode in ["CategoryContainers", "IndividualWindows", "Container"]:
        with db:
            db.execute("""UPDATE countdown_settings SET display_mode=?, container_cards_only=1,
                          container_geometry_x=?, container_geometry_y=?,
                          container_geometry_width=?, container_geometry_height=?""", (mode, *cards[1]))
        expected = cards if mode != "Container" else cards[1:]
        with running(app) as proc:
            if mode == "CategoryContainers":
                expect(proc, expected, minimized=True)
                tray(proc, "Show Calendar")
            expect(proc, expected)
            if mode == "CategoryContainers":
                print("Verified tray action on a minimised startup")
            windows(proc, "root.minimize(); return true;")
            expect(proc, expected, minimized=True)
            windows(proc, "root.unminimize(); root.activate(global.get_current_time()); return true;")
            expect(proc, expected)
            for _ in range(2):
                windows(proc, "root.delete(global.get_current_time()); return true;")
                expect(proc, expected, hidden=True)
                tray(proc, "Show Calendar")
                expect(proc, expected)
            print("Verified", mode, "minimise, close, taskbar, card positions and Show Calendar")
            windows(proc, "root.delete(global.get_current_time()); return true;")
            expect(proc, expected, hidden=True)
            if mode == "CategoryContainers":
                activate_existing(app, Path.cwd(), dict(os.environ, RUST_LOG="rust_calendar=info"))
                expect(proc, expected)
                print("Verified a second launch restores the existing calendar")
            if mode == "Container":
                stop_test_watcher()
                expect(proc, expected)
                print("Verified calendar and taskbar recovery after tray loss")
            tray(proc, "Exit")
            assert proc.wait(timeout=8) == 0


if __name__ == "__main__":
    main(sys.argv[1], exercise)
