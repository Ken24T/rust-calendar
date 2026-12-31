#!/usr/bin/env bash
# Exercise the installer in a disposable home. An optional release executable
# also runs through the native, in-memory launch check on the current display.
set -euo pipefail
root=$(cd -- "$(dirname -- "$0")/.." && pwd)
release=
if [[ -n ${1:-} ]]; then release=$(realpath -- "$1"); fi
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export XAUTHORITY="${XAUTHORITY:-$HOME/.Xauthority}"
export HOME="$scratch/test user & 100%"
export XDG_CONFIG_HOME="$HOME/config" XDG_CACHE_HOME="$HOME/cache" XDG_DATA_HOME="$HOME/data"
repo="$scratch/checkout"
mkdir -p "$repo/packaging" "$repo/target/release" "$repo/assets/icons" "$HOME" "$scratch/tools"
cp "$root/packaging/"{install.sh,rust-calendar.desktop} "$repo/packaging/"
cp "$root/assets/icons/663353.png" "$repo/assets/icons/"
installer="$repo/packaging/install.sh"
candidate="$repo/target/release/rust-calendar"
binary="$HOME/.local/bin/rust-calendar"
previous="$HOME/.local/bin/.rust-calendar.previous"
desktop="$HOME/.local/share/applications/rust-calendar.desktop"
icon="$HOME/.local/share/icons/hicolor/256x256/apps/rust-calendar.png"
database="$XDG_DATA_HOME/rustcalendar/calendar.db"
mkdir -p "$(dirname "$database")"
printf 'untouched' > "$database"
cd "$repo"
# A debug calendar in the checkout must also be invisible to probes.
printf 'local' > calendar.db

reject() {
    if "$@" >"$scratch/rejected.log" 2>&1; then
        echo "Expected failure from $*" >&2
        exit 1
    fi
}
snapshot() { sha256sum "$binary" "$previous" "$previous.sha256" "$desktop" "$icon"; }

# A real loadable executable permits deterministic failures after ldd succeeds.
cat >"$scratch/probe.c" <<'C'
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(int argc, char **argv) {
    if (argc == 1 && getenv("MENU_MARKER")) {
        FILE *marker = fopen(getenv("MENU_MARKER"), "w");
        if (!marker) return 1;
        fprintf(marker, "%s\n", argv[0]);
        return fclose(marker);
    }
    if (argc != 2 || access("calendar.db", F_OK) == 0) return 1;
    if (!strcmp(argv[1], "--version")) {
        printf("Rust Calendar %s (test, release)\n", VERSION);
        return 0;
    }
    if (strcmp(argv[1], "--check-launch") || getenv("FAIL_FRAME")) return 2;
    puts("Rust Calendar launch OK");
    return 0;
}
C
fixture() { cc "-DVERSION=\"$1\"" "$scratch/probe.c" -o "$candidate"; }
reject "$installer" --unknown
reject "$installer" --rollback
reject "$installer"
fixture one
"$installer"
"$installer" --validate
cmp "$binary" "$candidate"
test ! -e "$previous"
grep -Fqx "Exec=/usr/bin/env -- \"${binary//%/%%}\"" "$desktop"
if command -v gio >/dev/null && command -v dbus-run-session >/dev/null; then
    # A syntactically valid desktop file can still fail executable lookup.
    MENU_MARKER="$scratch/launched" dbus-run-session -- gio launch "$desktop"
    for _ in {1..60}; do
        if [[ -s $scratch/launched ]]; then break; fi
        sleep .05
    done
    grep -Fxq -- "$binary" "$scratch/launched"
fi
cp "$binary" "$scratch/one"
fixture two
"$installer"
"$installer"
cmp "$candidate" "$binary"
cmp "$previous" "$scratch/one"
snapshot > "$scratch/before"
fixture three
reject env DISPLAY=:1234 FAIL_FRAME=1 "$installer"
grep -q 'Desktop launch failed' "$scratch/rejected.log"
snapshot | cmp - "$scratch/before"

# Fail exactly the final executable rename after replacing the launcher, icon
# and saved rollback files. A second failure would mask recovery defects.
cat >"$scratch/tools/mv" <<'SH'
#!/usr/bin/env bash
if [[ $3 == */app && $4 == "$HOME/.local/bin/rust-calendar" ]]; then
    echo 'Injected failure at final rename' >&2
    exit 31
fi
exec /usr/bin/mv "$@"
SH
chmod +x "$scratch/tools/mv"
echo 'X-Calendar-Test=true' >> "$repo/packaging/rust-calendar.desktop"
reject env PATH="$scratch/tools:$PATH" "$installer"
grep -q 'Injected failure at final rename' "$scratch/rejected.log"
snapshot | cmp - "$scratch/before"
cp "$root/packaging/rust-calendar.desktop" "$repo/packaging/"
printf 'damaged executable' > "$candidate"
reject "$installer"
snapshot | cmp - "$scratch/before"
printf 'damaged rollback' >> "$previous"
reject "$installer" --rollback
cp "$scratch/one" "$previous"
snapshot | cmp - "$scratch/before"
"$installer" --rollback
cmp "$scratch/one" "$binary"
"$installer" --rollback
snapshot | cmp - "$scratch/before"
reject flock "$HOME/.local/bin" "$installer" --uninstall
snapshot | cmp - "$scratch/before"

if [[ -n $release ]]; then
    [[ -n ${DISPLAY:-} || -n ${WAYLAND_DISPLAY:-} ]] || { echo 'Use xvfb-run for the desktop check.' >&2; exit 1; }
    cp -- "$release" "$candidate"
    "$installer"
    "$installer" --validate
    cmp "$binary" "$candidate"
    "$installer" --rollback
    (cd "$HOME" && "$binary" --version) | grep -F 'Rust Calendar two '
fi
"$installer" --uninstall
for f in "$binary" "$previous" "$previous.sha256" "$desktop" "$icon"; do test ! -e "$f"; done
# Also clean up an orphaned launcher if the bin directory was removed by hand.
rmdir "$HOME/.local/bin"
touch "$desktop" "$icon"
"$installer" --uninstall
[[ ! -e $desktop && ! -e $icon && ! -e $HOME/.local/bin ]]
[[ $(cat "$database") == untouched ]]
[[ $(cat calendar.db) == local ]]
[[ -z $(find "$HOME/.local" -name '.rust-calendar.*' -print -quit) ]]
echo 'Linux installation, failure recovery and rollback passed.'
