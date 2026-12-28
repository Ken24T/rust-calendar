#!/usr/bin/env bash
# Per-user Linux install. A running copy keeps its original executable inode.
set -euo pipefail

fail() { printf 'Rust Calendar: %s\n' "$*" >&2; exit 1; }
usage() { echo 'Usage: ./packaging/install.sh [--validate | --rollback | --uninstall | --help]'; }

(( $# <= 1 )) || { usage >&2; exit 2; }
action=${1:-install}
case "$action" in
    --help) usage; exit 0 ;;
    install|--validate|--rollback|--uninstall) ;;
    *) usage >&2; exit 2 ;;
esac

[[ $HOME == /* && $HOME != / && $HOME != *$'\n'* && $HOME != *$'\r'* ]] || fail "Invalid home directory"
repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
source_bin="$repo/target/release/rust-calendar"
bin_dir="$HOME/.local/bin"
apps="$HOME/.local/share/applications"
icons="$HOME/.local/share/icons/hicolor"
icon_dir="$icons/256x256/apps"
binary="$bin_dir/rust-calendar"
previous="$bin_dir/.rust-calendar.previous"
desktop="$apps/rust-calendar.desktop"
icon="$icon_dir/rust-calendar.png"

refresh_desktop() {
    update-desktop-database "$apps" 2>/dev/null || true
    gtk-update-icon-cache "$icons" 2>/dev/null || true
}

# Record each replaced path before renaming anything over it. Each stage is
# on the same filesystem as its destination, including separately mounted shares.
declare -a stages=() changed=() originals=()
committed=false
cleanup() {
    local status=$? i dest old
    trap - EXIT HUP INT TERM
    set +e
    if ! $committed; then
        for ((i=${#changed[@]}-1; i>=0; i--)); do
            dest=${changed[i]}
            old=${originals[i]}
            if [[ -n $old ]]; then
                # The signal may have arrived before the rename.
                if [[ ! $old -ef $dest ]]; then
                    mv -fT -- "$old" "$dest" || {
                        echo "Could not restore $dest. Recovery files retained in ${stages[*]}" >&2
                        exit 1
                    }
                fi
            else
                rm -f -- "$dest"
            fi
        done
    fi
    for dir in "${stages[@]}"; do rm -rf -- "$dir"; done
    exit "$status"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM

stage_for() {
    mkdir -p -- "$1"
    stage=$(mktemp -d -- "$1/.rust-calendar.XXXXXXXX")
    stages+=("$stage")
}

replace() {
    local candidate=$1 dest=$2 old=
    [[ ! -L $dest ]] || fail "Refusing to overwrite a symbolic link at $dest"
    if [[ -e $dest ]]; then
        [[ -f $dest ]] || fail "Expected a regular file at $dest"
        old="${candidate}.original"
        ln -- "$dest" "$old"
    fi
    originals+=("$old")
    changed+=("$dest")
    mv -fT -- "$candidate" "$dest"
}

check_libraries() {
    local report
    [[ -f $1 && -x $1 && ! -L $1 ]] || fail "Missing or invalid executable at $1"
    report=$(LC_ALL=C ldd "$1" 2>&1) || fail "Cannot load $1. $report"
    [[ $report != *'not found'* ]] || fail "Missing shared libraries. $report"
}

# Older releases ignored command-line options. Even those must never see
# the user's live SQLite file, saved settings or legacy countdowns here.
probe() (
    local executable=$1 flag=$2
    export XAUTHORITY="${XAUTHORITY:-$HOME/.Xauthority}"
    export HOME="$scratch/profile"
    export XDG_CONFIG_HOME="$HOME/config" XDG_CACHE_HOME="$HOME/cache" XDG_DATA_HOME="$HOME/data"
    mkdir -p -- "$HOME"
    cd -- "$HOME"
    if [[ $flag == --version ]]; then unset DISPLAY WAYLAND_DISPLAY WAYLAND_SOCKET; fi
    timeout --kill-after=3s 30s "$executable" "$flag"
)

check_release() {
    local version output
    check_libraries "$1"
    version=$(probe "$1" --version) || fail "Cannot read build information"
    [[ $version == "Rust Calendar "*", release)" ]] || fail "Expected a release build. Run cargo build --release --locked."
    echo "$version"
    if [[ -n ${DISPLAY:-} || -n ${WAYLAND_DISPLAY:-} ]]; then
        output=$(probe "$1" --check-launch) || fail "Desktop launch failed"
        grep -qx 'Rust Calendar launch OK' <<<"$output" || fail "No completed calendar frame"
        echo 'Desktop launch passed using an empty calendar.'
    else
        echo 'No graphical session. Run --validate from your desktop to check window startup.'
    fi
}

write_launcher() {
    # Desktop Entry Exec values have their own quoting and field codes.
    local line escaped found=false prefix=
    # GIO checks that the executable exists before decoding %% in arguments.
    # In this case pass the path as an argument, without invoking a shell.
    if [[ $binary == *%* ]]; then prefix='/usr/bin/env -- '; fi
    escaped=$(printf '%s' "$binary" | sed -e 's/[\\`"$]/\\&/g' -e 's/\\/\\\\/g' -e 's/%/%%/g')
    while IFS= read -r line || [[ -n $line ]]; do
        if [[ $line == Exec=* ]]; then
            printf 'Exec=%s"%s"\n' "$prefix" "$escaped"
            found=true
        else
            printf '%s\n' "$line"
        fi
    done < "$repo/packaging/rust-calendar.desktop"
    $found || fail "Launcher has no Exec entry"
}

if [[ $action == install ]]; then
    [[ -f $source_bin ]] || fail "Build the app with cargo build --release --locked first."
    mkdir -p -- "$bin_dir"
fi
if [[ -d $bin_dir ]]; then
    exec 9<"$bin_dir"
    flock -n 9 || fail "Another installation is in progress."
elif [[ $action != --uninstall ]]; then
    fail "Rust Calendar is not installed."
fi

if [[ $action == --uninstall ]]; then
    rm -f -- "$binary" "$desktop" "$icon" "$previous" "$previous.sha256"
    refresh_desktop
    echo 'Rust Calendar removed. Calendar data and backups were kept.'
    exit 0
fi

stage_for "$bin_dir"
scratch=$stage
if [[ $action == --validate ]]; then
    check_release "$binary"
    [[ -f $desktop && -s $icon ]] || fail "Missing menu entry or icon"
    write_launcher > "$scratch/expected.desktop"
    cmp -s "$scratch/expected.desktop" "$desktop" || fail "The menu entry does not match this installation."
    echo 'Installed files verified.'
    exit 0
fi

if [[ $action == --rollback ]]; then
    [[ -f $previous && -f $previous.sha256 ]] || fail "No saved executable to restore."
    source_bin=$previous
fi
install -m 0755 -- "$source_bin" "$scratch/app"
cmp -s "$source_bin" "$scratch/app" || fail "Executable copy failed verification."
if [[ $action == --rollback ]]; then
    # A previous executable can predate --version and --check-launch.
    [[ $(sha256sum < "$scratch/app") == "$(< "$previous.sha256")" ]] || fail "Saved executable checksum mismatch."
    check_libraries "$scratch/app"
else
    check_release "$scratch/app"
    stage_for "$icon_dir"
    if command -v convert >/dev/null; then
        convert "$repo/assets/icons/663353.png" -resize 256x256 "$stage/icon.png"
    else
        cp -- "$repo/assets/icons/663353.png" "$stage/icon.png"
    fi
    [[ -s $stage/icon.png ]] || fail "Empty icon"
    replace "$stage/icon.png" "$icon"

    stage_for "$apps"
    write_launcher > "$stage/rust-calendar.desktop"
    chmod 0755 "$stage/rust-calendar.desktop"
    if command -v desktop-file-validate >/dev/null; then
        desktop-file-validate "$stage/rust-calendar.desktop"
    fi
    replace "$stage/rust-calendar.desktop" "$desktop"
fi

# Preserve the previous distinct build. Reinstalling the same version must
# not displace the last working copy. A rollback can itself be reversed.
if [[ -f $binary ]] && ! cmp -s "$binary" "$scratch/app"; then
    [[ ! -L $binary ]] || fail "Refusing to replace a linked executable."
    install -m 0755 -- "$binary" "$scratch/previous"
    cmp -s "$binary" "$scratch/previous" || fail "Could not preserve the previous executable."
    sha256sum < "$scratch/previous" > "$scratch/checksum"
    replace "$scratch/previous" "$previous"
    replace "$scratch/checksum" "$previous.sha256"
fi
replace "$scratch/app" "$binary"
committed=true
refresh_desktop
if [[ $action == --rollback ]]; then
    echo 'Restored the previous executable. Calendar data was left in place.'
else
    echo "Installed $binary. Use --rollback to restore the previous build."
fi
echo 'Any open calendar keeps its current build until you exit and reopen it.'
