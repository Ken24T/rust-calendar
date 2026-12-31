#!/usr/bin/env bash
# Native Wayland and optional XWayland smoke tests inside a private X server.
set -euo pipefail
if (( $# < 1 || $# > 2 )) || [[ $# == 2 && ! $2 =~ ^--(xwayland|lifecycle|cinnamon|cinnamon-tray|cinnamon-monitors)$ ]]; then
    echo "Usage: tests/wayland_launch.sh path/to/rust-calendar [--xwayland|--lifecycle|--cinnamon|--cinnamon-tray|--cinnamon-monitors]" >&2
    exit 2
fi
binary=$(realpath -- "$1")
test_dir=$(cd -- "$(dirname -- "$0")" && pwd)
[[ -x $binary && -f $binary ]] || { echo "Missing executable $binary" >&2; exit 1; }
tools=(dbus-run-session xvfb-run xauth muffin)
screen=1680x1060x24
if [[ ${2:-} == --xwayland ]]; then
    tools+=(Xwayland mcookie cc)
elif [[ ${2:-} == --lifecycle ]]; then
    tools+=(python3 xdotool xwininfo busctl)
elif [[ ${2:-} == --cinnamon* ]]; then
    tools+=(cinnamon /usr/bin/python3 busctl)
    if [[ $2 == --cinnamon-tray ]]; then
        tools+=(Xwayland xdotool)
    fi
    screen=2120x1250x24
    if [[ $2 == --cinnamon-monitors ]]; then
        tools+=(gsettings)
        screen=4000x1250x24
    fi
fi
for tool in "${tools[@]}"; do
    command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }
done
# Keep runtime paths short enough for Unix domain sockets. Never use the
# user's D-Bus session, desktop profile, working directory or keyring.
profile=$(mktemp -d /tmp/calendar-wayland.XXXXXXXX)
cleanup() {
    # A nested Cinnamon helper can finish a shader cache write on exit.
    rm -rf -- "$profile" 2>/dev/null || { sleep .3; rm -rf -- "$profile"; }
}
trap cleanup EXIT
cd "$profile"
mkdir -m 700 run data config cache tmp
if ! env -i PATH="$PATH" HOME="$profile" XDG_RUNTIME_DIR="$profile/run" \
    XDG_DATA_HOME="$profile/data" XDG_CONFIG_HOME="$profile/config" \
    XDG_CACHE_HOME="$profile/cache" TMPDIR="$profile/tmp" LANG=C.UTF-8 \
    GIO_USE_VFS=local GSETTINGS_BACKEND=memory LIBGL_ALWAYS_SOFTWARE=1 \
    timeout --kill-after=4s 120s dbus-run-session -- xvfb-run -a \
    -s "-screen 0 $screen -nolisten tcp" \
    bash -seu -o pipefail -- "$binary" "${2:-}" "$test_dir" > session.log 2>&1 <<'NESTED'
app=$1
outer_display=$DISPLAY
if [[ $2 == --cinnamon* ]]; then
    export XDG_CURRENT_DESKTOP=X-Cinnamon XDG_SESSION_TYPE=wayland NO_AT_BRIDGE=1
    export MUFFIN_DEBUG_DUMMY_MODE_SPECS=1920x1080
    if [[ $2 == --cinnamon-monitors ]]; then
        # Share the fractional scaling setting only within this temporary profile.
        export GSETTINGS_BACKEND=keyfile MUFFIN_DEBUG_NUM_DUMMY_MONITORS=2
        export MUFFIN_DEBUG_DUMMY_MODE_SPECS=1920x1080:1920x1200:2560x1600
        export MUFFIN_DEBUG_DUMMY_MONITOR_SCALES=1,1
        gsettings set org.cinnamon.muffin experimental-features "['scale-monitor-framebuffer']"
    fi
    if [[ $2 == --cinnamon-tray ]]; then
        cinnamon --nested --wayland --sm-disable </dev/null &
    else
        cinnamon --nested --wayland --no-x11 --sm-disable </dev/null &
    fi
else
    muffin --nested --wayland --no-x11 --sm-disable </dev/null &
fi
wm=$!
trap 'kill "$wm" 2>/dev/null || true; wait "$wm" || true' EXIT
for _ in {1..120}; do
    kill -0 "$wm" || exit 1
    for socket in "$XDG_RUNTIME_DIR"/wayland-*; do
        if [[ -S $socket ]]; then
            export WAYLAND_DISPLAY="${socket##*/}"
            break 2
        fi
    done
    sleep .1
done
[[ -n ${WAYLAND_DISPLAY:-} ]] || { echo 'No Wayland socket.' >&2; exit 1; }
unset DISPLAY
export XDG_SESSION_TYPE=wayland
export RUST_LOG=rust_calendar::ui_egui::app::lifecycle=info
check_backend() {
    local backend=$1
    shift
    if ! timeout --kill-after=2s 16s "$app" --check-launch "$@" </dev/null >window.log 2>&1 ||
        ! grep -qx 'Rust Calendar launch OK' window.log ||
        ! grep -Fq "Calendar window backend $backend" window.log; then
        tail -20 window.log
        return 1
    fi
    kill -0 "$wm"
    echo "Verified $backend with DISPLAY=${DISPLAY:-unset} ${*:-default}"
}
if [[ $2 == --cinnamon-monitors ]]; then
    /usr/bin/python3 -Bu "$3/cinnamon_monitors.py" "$app" "$wm" </dev/null
    kill -0 "$wm"
    exit 0
elif [[ $2 == --cinnamon-tray ]]; then
    /usr/bin/python3 -Bu "$3/cinnamon_tray.py" "$app" "$outer_display" </dev/null
    kill -0 "$wm"
    exit 0
elif [[ $2 == --cinnamon ]]; then
    /usr/bin/python3 -Bu "$3/cinnamon_placement.py" "$app" </dev/null
    kill -0 "$wm"
    exit 0
fi
check_backend Wayland
check_backend Wayland --x11
DISPLAY=:65533 check_backend Wayland --x11
if [[ $2 == --lifecycle ]]; then
    DISPLAY="$outer_display" python3 -u "$3/wayland_lifecycle.py" "$app" </dev/null
    kill -0 "$wm"
    exit 0
fi
[[ $2 == --xwayland ]] || exit 0

# Require authentication from the first connection. The server chooses a free
# display number and reports it only when ready to accept clients.
cookie=$(mcookie)
auth=$PWD/xauth
touch "$auth"
xauth -f "$auth" add :0 . "$cookie"
Xwayland -noreset -displayfd 3 -geometry 1480x940 -nolisten tcp -auth "$auth" \
    -shm 3>display.txt </dev/null &
xwayland=$!
trap 'kill "$xwayland" "$wm" 2>/dev/null || true; wait "$xwayland" "$wm" || true' EXIT
for _ in {1..120}; do
    kill -0 "$xwayland"
    [[ -s display.txt ]] && break
    sleep .1
done
read -r number <display.txt
[[ $number =~ ^[0-9]+$ ]]
export DISPLAY=":$number" XAUTHORITY="$auth"
xauth -f "$auth" add "$DISPLAY" . "$cookie"
check_backend Wayland
# Keep a working nested compositor even if the outer login is X11.
XDG_SESSION_TYPE=x11 check_backend Wayland
check_backend X11 --x11
check_backend Wayland --x11 --native-wayland
# Model a minimal Linux desktop with X11 but no keyboard extension library.
# Only the test process sees these two deliberately incomplete libraries.
mkdir missing-xkb
echo 'int stub(void) {return 0;}' | cc -fPIC -shared -x c - -o missing-xkb/libxkbcommon-x11.so.0
ln -s libxkbcommon-x11.so.0 missing-xkb/libxkbcommon-x11.so
LD_LIBRARY_PATH="$PWD/missing-xkb" check_backend Wayland --x11
if env -u WAYLAND_DISPLAY LD_LIBRARY_PATH="$PWD/missing-xkb" \
    timeout --kill-after=2s 16s "$app" --check-launch </dev/null >window.log 2>&1; then
    echo 'Missing X11 keyboard library went undetected.' >&2
    exit 1
fi
grep -Fq 'libxkbcommon-x11-0' window.log
echo 'Verified X11 keyboard dependency error'
kill -0 "$xwayland"
NESTED
then
    tail -30 session.log >&2
    exit 1
fi
if [[ -n $(find "$profile" -name calendar.db -print -quit) ]]; then
    echo 'Launch check unexpectedly created a calendar database.' >&2
    exit 1
fi
grep '^Verified ' session.log
echo 'No calendar database remains in the temporary profile.'
