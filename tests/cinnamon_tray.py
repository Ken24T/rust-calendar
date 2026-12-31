"""Exercise tray and taskbar behaviour inside wayland_launch.sh --cinnamon-tray."""
from contextlib import contextmanager
import os
from pathlib import Path
import signal
import subprocess
import sys
import time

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


def calendar_frame(proc):
    return next((row[4:] for row in state(proc) if row[0]), None)


def expect_frame(proc, expected):
    # Cinnamon can initially report the old frame, then centre the window
    # after it is mapped. Wait for the actual frame to settle after focus.
    since = None

    def steady():
        nonlocal since
        if calendar_frame(proc) != expected:
            since = None
            return False
        since = since or time.monotonic()
        return time.monotonic() - since >= 0.4

    try:
        wait_for(proc, "calendar position after tray restore", steady)
    except TimeoutError as error:
        raise AssertionError((expected, calendar_frame(proc))) from error


def check_countdown_frame(proc, outer, cards):
    # Exercise the real card menu through the private Xvfb display. Muffin
    # can report decorated=True while still clipping the client to the old
    # frameless rectangle. Check both rectangles before moving the pointer.
    x, y, width, height = cards[0]

    def choose_second_row(top):
        subprocess.run(["xdotool", "mousemove", str(x + 25), str(top + 15),
                        "sleep", "0.2", "click", "3", "sleep", "0.3",
                        "mousemove", str(x + 65), str(top + 48), "sleep", "0.2",
                        "click", "1"], check=True, env=outer, timeout=5)

    def bounds():
        return windows(proc, f"""
            const w = windows.find(w => w.get_frame_rect().x === {x});
            if (!w) return null;
            const r = w.get_frame_rect(), c = w.frame_rect_to_client_rect(r);
            return [w.decorated, r.x, r.y, c.width, c.height, c.y, w.get_xwindow()];""")

    initial = bounds()
    assert initial[:6] == [False, x, y, width, height, y], initial
    for _ in range(2):
        choose_second_row(y)  # Show frame
        wait_for(proc, "visible title bar", lambda: (b := bounds()) and b[0] and b[5] > y)
        time.sleep(0.3)
        shown = bounds()
        assert shown[:5] == [True, x, y, width, height] and shown[5] > y, shown
        assert shown[6] == initial[6]
        choose_second_row(shown[5])  # Finish adjusting
        wait_for(proc, "original cards-only bounds", lambda: bounds() == initial)
        # The last menu click can now be over a number and open its callout.
        subprocess.run(["xdotool", "mousemove", str(x + 25), str(y + 15), "sleep", "0.3"], check=True, env=outer, timeout=5)
        expect(proc, cards, hidden=True)
    print("Verified Show frame and Finish adjusting without moving or shrinking the card")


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
    outer = dict(os.environ, DISPLAY=sys.argv[2])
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
        # Force a temporary fit on the 1080p display for one layout. Moves
        # should survive the tray without overwriting the larger saved layout.
        fitted = mode == "IndividualWindows"
        original = (82, 23, 1541, 1190) if fitted else (82, 23, 1160, 710)
        moves = [(212, 0), (81, 0)] if fitted else [(127, 99), (563, 181)]
        with db:
            db.execute("""UPDATE countdown_settings SET app_window_x=?, app_window_y=?,
                          app_window_width=?, app_window_height=?""", original)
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
            if fitted:
                assert calendar_frame(proc)[3] < original[3]
            for x, y in moves:
                windows(proc, f"root.move_frame(true, {x}, {y}); return true;")
                wait_for(proc, "calendar move", lambda: calendar_frame(proc)[:2] == [x, y])
                moved = calendar_frame(proc)
                windows(proc, "root.delete(global.get_current_time()); return true;")
                expect(proc, expected, hidden=True)
                tray(proc, "Show Calendar")
                expect(proc, expected)
                expect_frame(proc, moved)
            print("Verified", mode, "minimise, close, taskbar and restored calendar and card positions")
            windows(proc, "root.delete(global.get_current_time()); return true;")
            expect(proc, expected, hidden=True)
            if mode == "CategoryContainers":
                check_countdown_frame(proc, outer, expected)
                activate_existing(app, Path.cwd(), dict(os.environ, RUST_LOG="rust_calendar=info"))
                expect(proc, expected)
                expect_frame(proc, moved)
                print("Verified a second launch restores the existing calendar in place")
                windows(proc, "root.maximize(imports.gi.Meta.MaximizeFlags.BOTH); return true;")
                wait_for(proc, "maximised calendar", lambda: windows(proc, "return !!root.get_maximized();"))
                maximized = calendar_frame(proc)
                expect_frame(proc, maximized)
                windows(proc, "root.delete(global.get_current_time()); return true;")
                expect(proc, expected, hidden=True)
                tray(proc, "Show Calendar")
                expect(proc, expected)
                expect_frame(proc, maximized)
                assert windows(proc, "return !!root.get_maximized();")
                windows(proc, "root.unmaximize(imports.gi.Meta.MaximizeFlags.BOTH); return true;")
                expect_frame(proc, moved)
                print("Verified maximisation and normal bounds across tray restore")
            if mode == "Container":
                stop_test_watcher()
                expect(proc, expected)
                expect_frame(proc, moved)
                print("Verified calendar and taskbar recovery after tray loss")
            tray(proc, "Exit")
            assert proc.wait(timeout=8) == 0
        saved = db.execute("""SELECT app_window_x, app_window_y, app_window_width, app_window_height
                              FROM countdown_settings""").fetchone()
        if fitted:
            assert saved == original, (saved, original)
        else:
            assert [round(n) for n in saved[:2]] == moved[:2], (saved, moved)


if __name__ == "__main__":
    main(sys.argv[1], exercise)
