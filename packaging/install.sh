#!/bin/sh
# Installs snapcrop for the current user, or removes it with --uninstall.
# Set PREFIX to install elsewhere (default: ~/.local).
set -eu
cd "$(dirname "$0")"
prefix=${PREFIX:-$HOME/.local}
bin=$prefix/bin/snapcrop
desktop=$prefix/share/applications/snapcrop.desktop
icon=$prefix/share/icons/hicolor/scalable/apps/snapcrop.svg

case ${1:-} in
--uninstall)
    rm -f "$bin" "$desktop" "$icon"
    echo "Removed snapcrop. Your settings and screenshots were kept."
    ;;
"")
    install -Dm755 snapcrop "$bin"
    install -Dm644 snapcrop.svg "$icon"
    install -Dm644 snapcrop.desktop "$desktop"
    # The menu entry must work even if the bin folder is not in PATH.
    sed -i "s|^Exec=snapcrop|Exec=\"$bin\"|" "$desktop"
    echo "Installed. Bind Alt+P to this command: $bin"
    ;;
*)
    echo "Usage: $0 [--uninstall]" >&2
    exit 2
    ;;
esac
