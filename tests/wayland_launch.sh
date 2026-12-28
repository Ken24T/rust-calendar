#!/usr/bin/env bash
# Native Wayland smoke test on Mint. The compositor runs inside a private X
# server. The calendar itself has no X display, so XWayland cannot mask failure.
set -euo pipefail
if (( $# != 1 )); then
    echo "Usage: tests/wayland_launch.sh path/to/rust-calendar" >&2
    exit 2
fi
binary=$(realpath -- "$1")
[[ -x $binary && -f $binary ]] || { echo "Missing executable $binary" >&2; exit 1; }
for tool in dbus-run-session xvfb-run xauth muffin; do
    command -v "$tool" >/dev/null || { echo "Missing $tool" >&2; exit 1; }
done
# Keep runtime paths short enough for Unix domain sockets. Never use the
# user's D-Bus session, desktop profile, working directory or keyring.
profile=$(mktemp -d /tmp/calendar-wayland.XXXXXXXX)
trap 'rm -rf -- "$profile"' EXIT
cd "$profile"
mkdir -m 700 run data config cache tmp
if ! env -i PATH="$PATH" HOME="$profile" XDG_RUNTIME_DIR="$profile/run" \
    XDG_DATA_HOME="$profile/data" XDG_CONFIG_HOME="$profile/config" \
    XDG_CACHE_HOME="$profile/cache" TMPDIR="$profile/tmp" LANG=C.UTF-8 \
    GIO_USE_VFS=local GSETTINGS_BACKEND=memory LIBGL_ALWAYS_SOFTWARE=1 \
    timeout --kill-after=4s 45s dbus-run-session -- xvfb-run -a \
    -s '-screen 0 1680x1060x24 -nolisten tcp' \
    bash -seu -o pipefail -- "$binary" > session.log 2>&1 <<'NESTED'
muffin --nested --wayland --no-x11 --sm-disable &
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
timeout --kill-after=2s 20s "$1" --check-launch > window.log
grep -qx 'Rust Calendar launch OK' window.log
NESTED
then
    tail -30 session.log >&2
    exit 1
fi
if [[ -n $(find "$profile" -name calendar.db -print -quit) ]]; then
    echo 'Launch check unexpectedly created a calendar database.' >&2
    exit 1
fi
echo 'Rust Calendar rendered and exited on native Wayland without creating a database.'
