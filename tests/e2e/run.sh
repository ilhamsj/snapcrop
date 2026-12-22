#!/bin/sh
# Runs every end-to-end scenario in parallel, each with its own virtual display,
# D-Bus session and home folder, so the real desktop is never touched.
# Usage: run.sh [scenario...]   Set SNAPCROP_BIN to test another binary.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
SNAPCROP_BIN=$(realpath "${SNAPCROP_BIN:-$here/../../target/release/snapcrop}")
export SNAPCROP_BIN GVFS_DISABLE_FUSE=1 NO_AT_BRIDGE=1 GSETTINGS_BACKEND=keyfile
[ $# -gt 0 ] || set -- window fullscreen area image shortcut settings picker feedback click old_notify

work=$(mktemp -d)
trap 'rm -rf --one-file-system "$work"' EXIT

for name in "$@"; do
    home=$work/$name
    mkdir -p "$home/.config/glib-2.0/settings"
    mkdir -m 700 "$home/runtime"
    (
        status=0
        HOME=$home XDG_CONFIG_HOME=$home/.config XDG_RUNTIME_DIR=$home/runtime \
            timeout 90 dbus-run-session -- python3 "$here/e2e.py" "$name" \
            >"$work/$name.out" 2>"$work/$name.err" || status=$?
        echo "$status" >"$work/$name.status"
    ) &
done
wait

failed=0
for name in "$@"; do
    echo "== $name"
    cat "$work/$name.out"
    if [ "$(cat "$work/$name.status")" != 0 ]; then
        failed=1
        cat "$work/$name.err"
        echo "FAILED: $name"
    fi
done
exit "$failed"
