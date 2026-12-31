"""Disconnect and restore dummy monitors inside wayland_launch.sh --cinnamon-monitors."""
import sys
import time

from gi.repository import Gio, GLib

from cinnamon_placement import cinnamon, expect, layout, main, running, windows
from wayland_lifecycle import wait_for


SERVICE = "org.cinnamon.Muffin.DisplayConfig"
PATH = "/org/cinnamon/Muffin/DisplayConfig"
MODES = {1: (1920, 1080), 1.25: (1920, 1200), 1.5: (1920, 1200), 2: (2560, 1600)}


def configure(wm, scales):
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)

    def call(method, args=None):
        return bus.call_sync(SERVICE, PATH, SERVICE, method, args, None,
                             Gio.DBusCallFlags.NO_AUTO_START, 5000, None).unpack()

    # Never change a login session's outputs, even if the test is misconfigured.
    owner, = bus.call_sync(
        "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
        "GetConnectionUnixProcessID", GLib.Variant("(s)", (SERVICE,)), None,
        Gio.DBusCallFlags.NO_AUTO_START, 2000, None
    ).unpack()
    serial, monitors, _, properties = call("GetCurrentState")
    if owner != wm or properties.get("renderer") != "dummy" or len(monitors) != 2:
        raise RuntimeError("Expected the two dummy outputs of the nested Cinnamon process")

    outputs, expected = [], []
    x = 0
    for index, scale in enumerate(scales):
        spec, modes, _ = monitors[index]
        width, height = MODES[scale]
        mode = next(m for m in modes if m[1:3] == (width, height) and scale in m[-2])
        outputs.append((x, 0, scale, 0, index == 0, [(spec[0], mode[0], {})]))
        expected.append([x, 0, round(width / scale), round(height / scale), scale])
        x += round(width / scale)
    # Method 1 applies a temporary layout in logical pixels.
    call("ApplyMonitorsConfig", GLib.Variant(
        "(uua(iiduba(ssa{sv}))a{sv})", (serial, 1, outputs, {"layout-mode": GLib.Variant("u", 1)})
    ))
    for _ in range(50):
        actual = cinnamon("""Array.from({length:global.display.get_n_monitors()}, (_, i) => {
            const r = global.display.get_monitor_geometry(i);
            return [r.x, r.y, r.width, r.height, global.display.get_monitor_scale(i)];
        })""")
        if actual == expected:
            return
        time.sleep(0.1)
    raise AssertionError((expected, actual))


def frames(proc):
    return windows(proc, """return windows.map(w => {
        const m = w.get_monitor(), a = w.get_work_area_for_monitor(m), r = w.get_frame_rect();
        const fits = r.x >= a.x && r.y >= a.y && r.x + r.width <= a.x + a.width
            && r.y + r.height <= a.y + a.height;
        return [w.get_stable_sequence(), m, fits && !w.minimized && w.showing_on_its_workspace()];
    });""")


def move_group(proc, db, expected):
    # Model a title-bar move and the focus return at the end of the drag.
    # A subsequent unplug must preserve the new position even before exit.
    windows(proc, "windows[0].activate(global.get_current_time()); return true;")
    wait_for(proc, "calendar focus", lambda: windows(proc, "return windows[0].has_focus();"))
    expected[1][1:3] = [2900, 185]
    windows(proc, """windows[1].move_frame(true, 2900, 185);
                     windows[1].activate(global.get_current_time()); return true;""")
    expect(proc, expected)
    # The compositor can draw the new position before delivering focus to
    # the client. Verify the application observed it before removing the output.
    wait_for(proc, "new category position", lambda: db.execute(
        "SELECT container_x, container_y FROM countdown_categories WHERE id=1"
    ).fetchone() == tuple(expected[1][1:3]))


def frameless(proc):
    # Cinnamon includes the native title bar in the frame, but not in the buffer.
    return windows(proc, """return windows.slice(1).filter(w =>
        w.get_frame_rect().height === w.get_buffer_rect().height).map(w => w.get_title());""")


def cycle(app, db, wm, scales, mode, root, children, *, exit_absent=False, tray=True, cards_only=()):
    configure(wm, scales)
    with db:
        db.execute("UPDATE settings SET minimize_to_tray=?", (tray,))
        db.execute("""UPDATE countdown_settings SET display_mode=?, app_window_x=?,
                      app_window_y=?, app_window_width=?, app_window_height=?""", (mode, *root))
        if mode == "Container":
            db.execute("""UPDATE countdown_settings SET container_geometry_x=?, container_geometry_y=?,
                          container_geometry_width=?, container_geometry_height=?""", children[0][1:])
        elif mode == "CategoryContainers":
            db.execute("""UPDATE countdown_categories SET container_x=?, container_y=?,
                          container_width=?, container_height=? WHERE id=1""", children[0][1:])

    expected = [["Rust Calendar", *root, False], *[[*child, False] for child in children]]
    primary_width = round(MODES[scales[0]][0] / scales[0])
    with running(app, first=not tray) as proc:
        expect(proc, expected, settle=True)
        assert frameless(proc) == list(cards_only)
        if exit_absent:
            move_group(proc, db, expected)
        before = frames(proc)
        assert [row[1:] for row in before] == [[int(w[1] >= primary_width), True] for w in expected]
        configure(wm, scales[:1])
        recovered = [[seq, 0, True] for seq, _, _ in before]
        wait_for(proc, "all frames above the panel", lambda: frames(proc) == recovered)
        # Allow delayed Wayland configure events and the tray-free repaint interval.
        time.sleep(1.3)
        assert frames(proc) == recovered, frames(proc)
        assert frameless(proc) == list(cards_only)
        for old, current, (_, output, _) in zip(expected, layout(proc), before):
            if output == 0:
                assert old == current, (old, current)
            elif old[0] != "Rust Calendar":
                assert old[3:] == current[3:], (old, current)
        if not exit_absent:
            configure(wm, scales)
            expect(proc, expected, settle=True)
            assert frames(proc) == before
            assert frameless(proc) == list(cards_only)
    if exit_absent:
        configure(wm, scales)
    assert db.execute("""SELECT category_toolbars_hidden, ui_scale_percent, countdown_scale_percent
                         FROM countdown_settings CROSS JOIN settings""").fetchone() == (1, 120, 100)
    with running(app, first=not tray) as proc:
        expect(proc, expected, settle=True)
        assert [f[1:] for f in frames(proc)] == [f[1:] for f in before]
        assert frameless(proc) == list(cards_only)
    print(f"Verified Cinnamon {scales} {mode} disconnect, reconnect and restart "
          f"(exit while absent={exit_absent}, tray={tray}, cards only={cards_only})")


def exercise(app, db, wm):
    cards = [("Museum trip", 1150, 80, 264, 210), ("Beach holiday", 2890, 417, 246, 164)]
    with db:
        db.execute("""UPDATE settings SET show_countdown_cards=1, ui_scale_percent=120,
                      countdown_scale_percent=100, prefer_xwayland=0""")
        db.execute("""UPDATE countdown_settings SET app_window_minimized=0, app_window_maximized=0,
                      category_toolbars_hidden=1""")
        db.executemany("""INSERT INTO countdown_cards(event_title,start_at,geometry_x,geometry_y,
                          geometry_width,geometry_height,category_id)
                          VALUES (?,'2090-01-01T00:00:00Z',?,?,?,?,1)""", cards)
    root = (1948, 42, 884, 668)
    group = [("General", 2864, 167, 280, 400)]
    cycle(app, db, wm, (1, 1.5), "CategoryContainers", root, group)
    cycle(app, db, wm, (1, 1.25), "CategoryContainers", (86, 68, 1064, 810), group)
    cycle(app, db, wm, (1, 2), "IndividualWindows", root, cards)
    cycle(app, db, wm, (1.5, 1), "Container", (1320, 50, 1440, 900),
          [("Countdown Cards", 2820, 245, 296, 404)])
    cycle(app, db, wm, (1, 1.5), "CategoryContainers", root, group, exit_absent=True)
    cycle(app, db, wm, (1, 1), "CategoryContainers", root, group, tray=False)

    # One individual card keeps its title bar. Neither container setting
    # should affect that window, even when it moves to a different display.
    with db:
        db.execute("UPDATE countdown_cards SET cards_only=1 WHERE event_title='Beach holiday'")
        db.execute("UPDATE countdown_categories SET cards_only=1 WHERE id=1")
        db.execute("UPDATE countdown_settings SET container_cards_only=1")
    cycle(app, db, wm, (1, 1.25), "CategoryContainers", root, group, cards_only=("General",))
    cycle(app, db, wm, (1, 2), "IndividualWindows", root, cards, cards_only=("Beach holiday",))
    cycle(app, db, wm, (1, 1.5), "Container", root,
          [("Countdown Cards", 2820, 245, 296, 404)], cards_only=("Countdown Cards",))


if __name__ == "__main__":
    main(sys.argv[1], lambda app, db: exercise(app, db, int(sys.argv[2])))
