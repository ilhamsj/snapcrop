# snapcrop

Instant screenshots for Linux Mint and other X11 desktops. Press a shortcut and
the active window is captured, the browser's tab and URL bars are cropped off,
the PNG is saved, and its path is on your clipboard. No menus or prompts.

## Install

Requires a 64-bit Intel/AMD PC running X11, with Linux Mint 21 or Ubuntu 22.04
or newer. Wayland sessions are not supported.

Download the `.deb` from the
[latest release](https://github.com/ilhamsj/snapcrop/releases/latest), then:

```sh
sudo apt install ./snapcrop_*_amd64.deb
```

Without root, use the `.tar.gz` instead. This installs to `~/.local`:

```sh
tar xf snapcrop-*-linux-x86_64.tar.gz
./snapcrop-*-linux-x86_64/install.sh
```

To check your download, put `SHA256SUMS` in the same folder and run
`sha256sum -c --ignore-missing SHA256SUMS`.

## Set up Alt+P

- **MATE:** Control Center → Keyboard Shortcuts → Add
- **Cinnamon:** System Settings → Keyboard → Shortcuts → Custom Shortcuts

Use `snapcrop` as the command (or the full path printed by `install.sh`), then
assign `Alt+P`. If something else already uses `Alt+P`, disable that first.

## Settings

Open **snapcrop Settings** from the menu, or run `snapcrop --settings`.

| Setting | Default | Notes |
| --- | --- | --- |
| Capture mode | Active window, browser bars cropped | Or the full window, or an area you select |
| Save folder | `~/Pictures/snapcrop` | Files are named `snap_YYYYMMDD_HHmmss.png` |
| Top crop height | 87 px | Fits Chrome; increase it if you show the bookmarks bar |
| Copy to clipboard | File path | Or the image itself |
| Play a sound | On | |
| Show a notification | On | Click it to open the image |

Good to know:

- Cropping applies to any active window, not only browsers. Fullscreen windows
  are not cropped.
- When selecting an area, press Escape or right-click to cancel.
- Opening the image from the notification needs libnotify 0.8 or newer
  (Linux Mint 22). Older systems still show the notification.
- A small background process keeps the clipboard contents available until you
  copy something else. X11 requires this.

Settings are stored in `~/.config/snapcrop/config.toml`.

## Uninstall

`sudo apt remove snapcrop`, or `install.sh --uninstall` if you used the tarball.

## Development

Needs [Rust](https://rustup.rs) and `libgtk-3-dev`.

```sh
cargo build --release   # binary in target/release/snapcrop
cargo test              # unit tests
tests/e2e/run.sh        # end-to-end tests on virtual displays
packaging/build.sh      # .deb and tarball in dist/
```

The packages the end-to-end tests need are listed in
[ci.yml](.github/workflows/ci.yml). The original brief is in
[docs/SPEC.md](docs/SPEC.md).

To release, set the version in `Cargo.toml`, run `cargo build` to update
`Cargo.lock`, commit, then push a matching tag such as `v0.1.0`. GitHub Actions
tests, builds and publishes it.

## License

[MIT](LICENSE)
