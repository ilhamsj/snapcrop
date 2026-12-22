#!/bin/sh
# Builds dist/: a .deb, a tarball and their checksums (x86-64).
# Build on the oldest supported system: the result needs its glibc or newer.
set -eu
cd "$(dirname "$0")/.."
cargo build --release --locked
binary=${CARGO_TARGET_DIR:-target}/release/snapcrop
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)
glibc=$(objdump -T "$binary" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -n1 | cut -d_ -f2)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p dist

name=snapcrop-$version-linux-x86_64
mkdir "$work/$name"
install -m755 "$binary" packaging/install.sh "$work/$name"
install -m644 packaging/snapcrop.desktop packaging/snapcrop.svg LICENSE README.md "$work/$name"
tar -C "$work" --owner=0 --group=0 -czf "dist/$name.tar.gz" "$name"

root=$work/deb
install -Dm755 "$binary" "$root/usr/bin/snapcrop"
install -Dm644 packaging/snapcrop.desktop "$root/usr/share/applications/snapcrop.desktop"
install -Dm644 packaging/snapcrop.svg "$root/usr/share/icons/hicolor/scalable/apps/snapcrop.svg"
install -Dm644 LICENSE "$root/usr/share/doc/snapcrop/copyright"
size=$(du -sk "$root" | cut -f1)
mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: snapcrop
Version: $version
Architecture: amd64
Maintainer: ilhamsj <ilhamsj@users.noreply.github.com>
Installed-Size: $size
Depends: libc6 (>= $glibc), libgtk-3-0
Recommends: libnotify-bin, pulseaudio-utils, sound-theme-freedesktop, xdg-utils
Section: utils
Priority: optional
Homepage: https://github.com/ilhamsj/snapcrop
Description: Instant X11 screenshots with browser chrome cropping
 Takes a screenshot the moment it is run, using saved settings, then saves it
 and copies its path or image to the clipboard. Bind it to a keyboard shortcut.
CONTROL
chmod -R u=rwX,go=rX "$root"
dpkg-deb --root-owner-group --build "$root" "dist/snapcrop_${version}_amd64.deb"

cd dist
sha256sum "$name.tar.gz" "snapcrop_${version}_amd64.deb" > SHA256SUMS
cat SHA256SUMS
